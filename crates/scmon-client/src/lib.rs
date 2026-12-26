//! Client of the ScMon API for ScCoPilot: blocking requests (ureq), one background thread
//! that follows the multiplexed SSE stream and keeps the latest value of every resource, and
//! the OAuth request for an access token ([`authorize`]).

mod discover;
mod oauth;

pub use discover::{Found, discover};
pub use oauth::{authorize, companion_token, is_local, token_expiry};

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use scmon_model::{ApiError, CommandResult, Envelope, GameAction, GameEvent, ResourceUpdate};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Where ScMon listens by default.
pub const DEFAULT_URL: &str = "http://127.0.0.1:8740";

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// ScMon does not answer (not running, wrong address).
    Unreachable(String),
    /// ScMon answered with an error.
    Api { status: u16, error: ApiError },
    /// The answer did not parse.
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unreachable(e) => write!(f, "ScMon unreachable: {e}"),
            Error::Api { status, error } => {
                write!(f, "{status} {}: {}", error.error, error.message)
            }
            Error::Invalid(e) => write!(f, "invalid answer: {e}"),
        }
    }
}

/// Blocking requests; cheap to clone.
#[derive(Clone)]
pub struct Client {
    base: String,
    token: Option<String>,
    agent: ureq::Agent,
}

impl Client {
    pub fn new(base: &str, token: Option<&str>) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(4)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_string(),
            token: token.filter(|t| !t.is_empty()).map(str::to_string),
            agent,
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v1/{}", self.base, path.trim_start_matches('/'))
    }

    fn auth(&self) -> Option<String> {
        self.token.as_ref().map(|t| format!("Bearer {t}"))
    }

    fn finish<T: DeserializeOwned>(
        r: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<T, Error> {
        let mut r = r.map_err(|e| Error::Unreachable(e.to_string()))?;
        let status = r.status().as_u16();
        let text = r
            .body_mut()
            .read_to_string()
            .map_err(|e| Error::Invalid(e.to_string()))?;
        if status >= 400 {
            let error = serde_json::from_str(&text).unwrap_or(ApiError {
                error: "http".into(),
                message: text,
            });
            return Err(Error::Api { status, error });
        }
        serde_json::from_str(&text).map_err(|e| Error::Invalid(e.to_string()))
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        let mut req = self.agent.get(self.url(path));
        if let Some(a) = self.auth() {
            req = req.header("Authorization", a);
        }
        Self::finish(req.call())
    }

    pub fn resource<T: DeserializeOwned>(&self, name: &str) -> Result<Envelope<T>, Error> {
        self.get(name)
    }

    fn send(&self, method: &str, path: &str, body: &Value) -> Result<Value, Error> {
        let url = self.url(path);
        let req = match method {
            "PATCH" => self.agent.patch(url),
            "PUT" => self.agent.put(url),
            _ => self.agent.post(url),
        };
        let req = match self.auth() {
            Some(a) => req.header("Authorization", a),
            None => req,
        };
        Self::finish(req.send_json(body))
    }

    /// PATCH of a writable resource with the wanted state.
    pub fn patch(&self, resource: &str, body: &Value) -> Result<CommandResult, Error> {
        let v = self.send("PATCH", resource, body)?;
        serde_json::from_value(v).map_err(|e| Error::Invalid(e.to_string()))
    }

    /// POST of a command (`vehicle/quantum/engage`) or an action (`actions/<name>/invocations`).
    pub fn post(&self, path: &str, body: &Value) -> Result<CommandResult, Error> {
        let v = self.send("POST", path, body)?;
        serde_json::from_value(v).map_err(|e| Error::Invalid(e.to_string()))
    }

    pub fn actions(&self, path: &str) -> Result<Vec<GameAction>, Error> {
        self.get(path)
    }

    /// Partial settings change (`PUT /system/config` merges it).
    pub fn put_config(&self, partial: &Value) -> Result<Value, Error> {
        self.send("PUT", "system/config", partial)
    }
}

/// What the stream thread reports.
#[derive(Debug, Clone)]
pub enum Msg {
    Connected,
    Disconnected(String),
    /// ScMon refused the stream: 401 (a token is wanted, or this one is no good) or 403 (the
    /// token lacks a scope).
    Denied(u16),
    Update(ResourceUpdate),
    Event(GameEvent),
}

/// The latest value of every subscribed resource, fed by [`Live::drain`].
pub struct Live {
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
    pub values: HashMap<String, Value>,
    pub events: VecDeque<GameEvent>,
    pub connected: bool,
    pub last_error: Option<String>,
    pub last_update: Option<Instant>,
    /// ScMon refused the stream (401 or 403) on the last try.
    pub denied: Option<u16>,
}

/// Events kept for the journal.
const EVENTS: usize = 100;

impl Live {
    /// Starts the stream thread; `wake` is called after each message (request a repaint).
    pub fn start(
        client: &Client,
        resources: &[&str],
        rate_hz: f32,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let url = format!(
            "{}/api/v1/stream?resources={}&rate_hz={rate_hz}&changes_only=true&events=true",
            client.base,
            resources.join(",")
        );
        let auth = client.auth();
        let stop2 = stop.clone();
        let _ = std::thread::Builder::new()
            .name("scmon-stream".into())
            .spawn(move || follow(url, auth, tx, stop2, wake));
        Self {
            rx,
            stop,
            values: HashMap::new(),
            events: VecDeque::new(),
            connected: false,
            last_error: None,
            last_update: None,
            denied: None,
        }
    }

    /// Takes in everything the thread sent since the last call.
    pub fn drain(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Connected => {
                    self.connected = true;
                    self.last_error = None;
                    self.denied = None;
                }
                Msg::Denied(status) => {
                    self.connected = false;
                    self.denied = Some(status);
                    self.last_error = Some(format!("HTTP {status}"));
                    self.values.clear();
                }
                Msg::Disconnected(e) => {
                    self.connected = false;
                    self.last_error = Some(e);
                    self.values.clear();
                }
                Msg::Update(u) => {
                    self.last_update = Some(Instant::now());
                    self.values.insert(u.resource, u.value);
                }
                Msg::Event(e) => {
                    // Sent again on reconnect; seq starts over when ScMon restarts.
                    if self
                        .events
                        .iter()
                        .any(|x| x.seq == e.seq && x.at_unix_ms == e.at_unix_ms)
                    {
                        continue;
                    }
                    if self.events.len() == EVENTS {
                        self.events.pop_back();
                    }
                    self.events.push_front(e);
                }
            }
        }
    }

    /// The resource as its model type; `data: None` when unavailable or not received.
    pub fn get<T: DeserializeOwned>(&self, name: &str) -> Envelope<T> {
        self.values
            .get(name)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    /// Only the data, when available.
    pub fn data<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        self.get::<T>(name).data
    }

    pub fn writable(&self) -> bool {
        self.values
            .values()
            .any(|v| v.pointer("/meta/writable").and_then(Value::as_bool) == Some(true))
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Reads the SSE stream, reconnecting with a growing pause.
fn follow(
    url: String,
    auth: Option<String>,
    tx: Sender<Msg>,
    stop: Arc<AtomicBool>,
    wake: impl Fn(),
) {
    // No overall timeout: the stream is meant to last.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(3)))
        .build()
        .into();
    let mut pause = Duration::from_millis(500);
    while !stop.load(Ordering::Relaxed) {
        let mut req = agent.get(&url).header("Accept", "text/event-stream");
        if let Some(a) = &auth {
            req = req.header("Authorization", a);
        }
        match req.call() {
            Ok(resp) => {
                pause = Duration::from_millis(500);
                let _ = tx.send(Msg::Connected);
                wake();
                let reason = read_events(resp.into_body().into_reader(), &tx, &stop, &wake);
                if tx.send(Msg::Disconnected(reason)).is_err() {
                    return;
                }
                wake();
            }
            Err(ureq::Error::StatusCode(status @ (401 | 403))) => {
                if tx.send(Msg::Denied(status)).is_err() {
                    return;
                }
                wake();
            }
            Err(e) => {
                if tx.send(Msg::Disconnected(e.to_string())).is_err() {
                    return;
                }
                wake();
            }
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_secs(5));
    }
}

fn read_events(
    reader: impl std::io::Read,
    tx: &Sender<Msg>,
    stop: &AtomicBool,
    wake: &impl Fn(),
) -> String {
    let mut event = String::new();
    let mut data = String::new();
    for line in BufReader::new(reader).lines() {
        if stop.load(Ordering::Relaxed) {
            return "stopped".into();
        }
        let line = match line {
            Ok(l) => l,
            Err(e) => return e.to_string(),
        };
        if line.is_empty() {
            if let Some(msg) = parse(&event, &data)
                && tx.send(msg).is_err()
            {
                return "closed".into();
            }
            wake();
            event.clear();
            data.clear();
        } else if let Some(v) = line.strip_prefix("event:") {
            event = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(v.trim_start());
        }
    }
    "stream ended".into()
}

pub fn parse(event: &str, data: &str) -> Option<Msg> {
    match event {
        "update" => serde_json::from_str(data).ok().map(Msg::Update),
        "event" => serde_json::from_str(data).ok().map(Msg::Event),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sse_messages() {
        let tx_rx = mpsc::channel();
        let text = "event: update\ndata: {\"resource\":\"wallet\",\"value\":{\"data\":{\"balance_auec\":5},\"meta\":{\"available\":true,\"stale\":false,\"age_ms\":1,\"updated_at_ms\":1,\"writable\":false}}}\n\n: keep-alive\n\n";
        let stop = AtomicBool::new(false);
        read_events(text.as_bytes(), &tx_rx.0, &stop, &|| {});
        match tx_rx.1.try_recv().unwrap() {
            Msg::Update(u) => {
                assert_eq!(u.resource, "wallet");
                let env: Envelope<scmon_model::Wallet> = serde_json::from_value(u.value).unwrap();
                assert_eq!(env.data.unwrap().balance_auec, 5);
            }
            other => panic!("{other:?}"),
        }
    }
}
