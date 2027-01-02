//! Client of the ScMon API for ScCoPilot: blocking requests (ureq), one background thread
//! that follows the multiplexed SSE stream and keeps the latest value of every resource, and
//! the OAuth request for an access token ([`authorize`]).

mod discover;
mod identity;
mod oauth;
mod quiet;

pub use discover::{Found, discover};
pub use oauth::{
    Granted, authorize, companion_token, is_local, random_id, token_expiry, token_scopes,
};

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use scmon_model::{
    ApiError, CommandResult, Dashboard, DashboardHello, Envelope, GameAction, GameEvent,
    GameStateGroup, ResourceUpdate, ScreenEntry, ScreenProfile,
};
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
    /// Another computer answers at ScMon's address, or ScMon no longer knows the token, which
    /// was not sent.
    Unproven,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unreachable(e) => write!(f, "SC Monitor unreachable: {e}"),
            Error::Api { status, error } => {
                write!(f, "{status} {}: {}", error.error, error.message)
            }
            Error::Invalid(e) => write!(f, "invalid answer: {e}"),
            Error::Unproven => write!(f, "not the SC Monitor that gave access"),
        }
    }
}

/// A name as a part of an address.
fn segment(name: &str) -> String {
    let mut out = String::new();
    for b in name.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Blocking requests; cheap to clone.
#[derive(Clone)]
pub struct Client {
    base: String,
    token: Option<String>,
    identity_key: Option<String>,
    agent: ureq::Agent,
}

impl Client {
    /// With `identity_key` (given with the token) the ScMon at `base` must prove itself before
    /// each request; without, the token is simply sent.
    pub fn new(base: &str, token: Option<&str>, identity_key: Option<&str>) -> Self {
        let given = |s: Option<&str>| s.filter(|s| !s.is_empty()).map(str::to_string);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(4)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_string(),
            token: given(token),
            identity_key: given(identity_key),
            agent,
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The address for `path`, and the header with the token once ScMon has proved itself. On
    /// this computer nobody else has its address.
    fn request(&self, path: &str) -> Result<(String, Option<String>), Error> {
        let mut base = self.base.clone();
        if let (Some(token), Some(key)) = (&self.token, &self.identity_key)
            && !is_local(&base)
        {
            base = identity::prove(&self.agent, &base, token, key)?;
        }
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        Ok((
            format!("{base}/api/v1/{}", path.trim_start_matches('/')),
            auth,
        ))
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

    /// An answer without a body.
    fn done(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<(), Error> {
        match r {
            Ok(r) if r.status().as_u16() < 400 => Ok(()),
            r => Self::finish::<Value>(r).map(|_| ()),
        }
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        let (url, auth) = self.request(path)?;
        let mut req = self.agent.get(url);
        if let Some(a) = auth {
            req = req.header("Authorization", a);
        }
        Self::finish(req.call())
    }

    /// A file ScMon serves, not larger than `limit`; `None` when it is still the one with the tag
    /// `have`.
    pub fn file(
        &self,
        path: &str,
        have: Option<&str>,
        limit: u64,
    ) -> Result<Option<Vec<u8>>, Error> {
        let (url, auth) = self.request(path)?;
        let mut req = self.agent.get(url);
        if let Some(a) = auth {
            req = req.header("Authorization", a);
        }
        if let Some(tag) = have {
            req = req.header("If-None-Match", format!("\"{tag}\""));
        }
        let mut r = req.call().map_err(|e| Error::Unreachable(e.to_string()))?;
        match r.status().as_u16() {
            200 => r
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map(Some)
                .map_err(|e| Error::Invalid(e.to_string())),
            304 => Ok(None),
            _ => Self::finish::<Value>(Ok(r)).and(Err(Error::Invalid("no file".into()))),
        }
    }

    pub fn resource<T: DeserializeOwned>(&self, name: &str) -> Result<Envelope<T>, Error> {
        self.get(name)
    }

    fn send(&self, method: &str, path: &str, body: &Value) -> Result<Value, Error> {
        let (url, auth) = self.request(path)?;
        let req = match method {
            "PATCH" => self.agent.patch(url),
            "PUT" => self.agent.put(url),
            _ => self.agent.post(url),
        };
        let req = match auth {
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

    /// A dashboard says that it is there; the answer has the revision of its layout.
    pub fn hello(&self, id: &str, hello: &DashboardHello) -> Result<Dashboard, Error> {
        let body = serde_json::to_value(hello).map_err(|e| Error::Invalid(e.to_string()))?;
        let v = self.send("PUT", &format!("dashboards/{id}"), &body)?;
        serde_json::from_value(v).map_err(|e| Error::Invalid(e.to_string()))
    }

    /// The player's screens.
    pub fn screens(&self) -> Result<Vec<ScreenEntry>, Error> {
        self.get("screens")
    }

    /// The states a layout of a screen can be for.
    pub fn game_states(&self) -> Result<Vec<GameStateGroup>, Error> {
        self.get("game-states")
    }

    /// The screen of this phone or tablet.
    pub fn device_screen(&self, id: &str) -> Result<ScreenEntry, Error> {
        self.get(&format!("dashboards/{}/screen", segment(id)))
    }

    /// Saves a screen. `revision`: the one the change was made from, `new` for one that must not
    /// be there yet.
    pub fn put_screen(
        &self,
        file: &str,
        revision: &str,
        screen: &ScreenProfile,
    ) -> Result<ScreenEntry, Error> {
        let path = format!("screens/{}?revision={}", segment(file), segment(revision));
        let body = serde_json::to_value(screen).map_err(|e| Error::Invalid(e.to_string()))?;
        let v = self.send("PUT", &path, &body)?;
        serde_json::from_value(v).map_err(|e| Error::Invalid(e.to_string()))
    }

    pub fn delete_screen(&self, file: &str) -> Result<(), Error> {
        let (url, auth) = self.request(&format!("screens/{}", segment(file)))?;
        let mut req = self.agent.delete(url);
        if let Some(a) = auth {
            req = req.header("Authorization", a);
        }
        Self::done(req.call())
    }

    /// Opens or closes a screen by hand.
    pub fn open_screen(&self, file: &str, open: bool) -> Result<(), Error> {
        let what = if open { "open" } else { "close" };
        let (url, auth) = self.request(&format!("screens/{}/{what}", segment(file)))?;
        let mut req = self.agent.post(url);
        if let Some(a) = auth {
            req = req.header("Authorization", a);
        }
        Self::done(req.send_empty())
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
    /// ScMon answered the stream with another error status: 400, it does not know a resource.
    Refused(u16),
    /// ScMon refused the stream: 401 (a token is wanted, or this one is no good) or 403 (the
    /// token lacks a scope).
    Denied(u16),
    /// Not the ScMon that gave the token ([`Error::Unproven`]).
    Unproven,
    Update(ResourceUpdate),
    Event(GameEvent),
}

/// What the stream thread sent and the app has not taken in yet. Bounded: an app in the
/// background (Android) may not look for hours.
#[derive(Default)]
struct Inbox(Mutex<VecDeque<Msg>>);

impl Inbox {
    fn push(&self, msg: Msg) {
        let mut q = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match &msg {
            // Only the latest value of a resource counts.
            Msg::Update(u) => {
                let old = q
                    .iter_mut()
                    .find(|m| matches!(m, Msg::Update(o) if o.resource == u.resource));
                if let Some(old) = old {
                    *old = msg;
                    return;
                }
            }
            Msg::Event(_) => {
                let is_event = |m: &Msg| matches!(m, Msg::Event(_));
                if q.iter().filter(|m| is_event(m)).count() >= EVENTS
                    && let Some(oldest) = q.iter().position(is_event)
                {
                    q.remove(oldest);
                }
            }
            // The values before it are void.
            Msg::Disconnected(_) | Msg::Refused(_) | Msg::Denied(_) | Msg::Unproven => {
                q.retain(|m| matches!(m, Msg::Event(_)))
            }
            Msg::Connected => {}
        }
        q.push_back(msg);
    }

    fn take(&self) -> VecDeque<Msg> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The latest value of every subscribed resource, fed by [`Live::drain`].
pub struct Live {
    inbox: Arc<Inbox>,
    stop: Arc<AtomicBool>,
    pub values: HashMap<String, Value>,
    pub events: VecDeque<GameEvent>,
    pub connected: bool,
    pub last_error: Option<String>,
    pub last_update: Option<Instant>,
    /// ScMon refused the stream (401 or 403) on the last try.
    pub denied: Option<u16>,
    /// ScMon answered the last try with this other error (400: an older one, that does not know
    /// a resource asked for).
    pub refused: Option<u16>,
    /// The last try found another computer than the ScMon that gave the token.
    pub unproven: bool,
}

/// Events kept for the journal.
const EVENTS: usize = 100;

/// ScMon sends a keep-alive after 15 s without news. Nothing for longer: the computer is gone
/// without a goodbye (asleep, no power, Wi-Fi lost), and what is shown is no longer live.
const QUIET: Duration = Duration::from_secs(20);

impl Live {
    /// Starts the stream thread; `wake` is called after each message (request a repaint).
    pub fn start(
        client: &Client,
        resources: &[&str],
        rate_hz: f32,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let inbox = Arc::new(Inbox::default());
        let stop = Arc::new(AtomicBool::new(false));
        let path = format!(
            "stream?resources={}&rate_hz={rate_hz}&changes_only=true&events=true",
            resources.join(",")
        );
        let client = client.clone();
        let (inbox2, stop2) = (inbox.clone(), stop.clone());
        let _ = std::thread::Builder::new()
            .name("scmon-stream".into())
            .spawn(move || follow(path, client, &inbox2, &stop2, wake));
        Self {
            inbox,
            stop,
            values: HashMap::new(),
            events: VecDeque::new(),
            connected: false,
            last_error: None,
            last_update: None,
            denied: None,
            refused: None,
            unproven: false,
        }
    }

    /// Takes in everything the thread sent since the last call.
    pub fn drain(&mut self) {
        for msg in self.inbox.take() {
            if !matches!(msg, Msg::Update(_) | Msg::Event(_)) {
                self.unproven = matches!(msg, Msg::Unproven);
                self.refused = match msg {
                    Msg::Refused(status) => Some(status),
                    _ => None,
                };
            }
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
                Msg::Unproven => {
                    self.connected = false;
                    self.denied = None;
                    self.last_error = Some(Error::Unproven.to_string());
                    self.values.clear();
                }
                Msg::Refused(status) => {
                    self.connected = false;
                    self.denied = None;
                    self.last_error = Some(format!("HTTP {status}"));
                    self.values.clear();
                }
                Msg::Disconnected(e) => {
                    self.connected = false;
                    self.denied = None;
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
fn follow(path: String, client: Client, inbox: &Inbox, stop: &AtomicBool, wake: impl Fn()) {
    // No overall timeout: the stream is meant to last. A silent one is dead, though.
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(3)))
        .build();
    let agent = quiet::agent(config, QUIET);
    let mut pause = Duration::from_millis(500);
    while !stop.load(Ordering::Relaxed) {
        // Checked on every connection: the network may be another one now.
        let (url, auth) = match client.request(&path) {
            Ok(r) => r,
            Err(e) => {
                inbox.push(match e {
                    Error::Unproven => Msg::Unproven,
                    e => Msg::Disconnected(e.to_string()),
                });
                wake();
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_secs(5));
                continue;
            }
        };
        let mut req = agent.get(&url).header("Accept", "text/event-stream");
        if let Some(a) = auth {
            req = req.header("Authorization", a);
        }
        match req.call() {
            Ok(resp) => {
                pause = Duration::from_millis(500);
                inbox.push(Msg::Connected);
                wake();
                let reason = read_events(resp.into_body().into_reader(), inbox, stop, &wake);
                inbox.push(Msg::Disconnected(reason));
                wake();
            }
            Err(ureq::Error::StatusCode(status @ (401 | 403))) => {
                inbox.push(Msg::Denied(status));
                wake();
            }
            Err(ureq::Error::StatusCode(status)) => {
                inbox.push(Msg::Refused(status));
                wake();
            }
            Err(e) => {
                inbox.push(Msg::Disconnected(e.to_string()));
                wake();
            }
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_secs(5));
    }
}

fn read_events(
    reader: impl std::io::Read,
    inbox: &Inbox,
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
            if let Some(msg) = parse(&event, &data) {
                inbox.push(msg);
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
        let inbox = Inbox::default();
        let text = "event: update\ndata: {\"resource\":\"wallet\",\"value\":{\"data\":{\"balance_auec\":5},\"meta\":{\"available\":true,\"stale\":false,\"age_ms\":1,\"updated_at_ms\":1,\"writable\":false}}}\n\n: keep-alive\n\n";
        let stop = AtomicBool::new(false);
        read_events(text.as_bytes(), &inbox, &stop, &|| {});
        match inbox.take().pop_front().unwrap() {
            Msg::Update(u) => {
                assert_eq!(u.resource, "wallet");
                let env: Envelope<scmon_model::Wallet> = serde_json::from_value(u.value).unwrap();
                assert_eq!(env.data.unwrap().balance_auec, 5);
            }
            other => panic!("{other:?}"),
        }
    }

    /// Refused, then gone: no longer a matter of access.
    #[test]
    fn an_offline_scmon_does_not_refuse() {
        let mut live = Live {
            inbox: Arc::default(),
            stop: Arc::default(),
            values: HashMap::new(),
            events: VecDeque::new(),
            connected: false,
            last_error: None,
            last_update: None,
            denied: None,
            refused: None,
            unproven: false,
        };
        live.inbox.push(Msg::Unproven);
        live.drain();
        assert!(live.unproven);
        live.inbox.push(Msg::Denied(401));
        live.drain();
        assert_eq!((live.denied, live.unproven), (Some(401), false));
        live.inbox.push(Msg::Connected);
        live.inbox.push(Msg::Disconnected("lost".into()));
        live.drain();
        assert_eq!((live.denied, live.connected), (None, false));
    }

    #[test]
    fn a_name_fits_into_an_address() {
        assert_eq!(segment("On Foot + Ship"), "On%20Foot%20%2B%20Ship");
        assert_eq!(segment("Щит/1?"), "%D0%A9%D0%B8%D1%82%2F1%3F");
    }

    fn update(resource: &str, n: i64) -> Msg {
        let data = serde_json::json!({ "resource": resource, "value": n }).to_string();
        parse("update", &data).unwrap()
    }

    #[test]
    fn unread_messages_do_not_pile_up() {
        let inbox = Inbox::default();
        inbox.push(Msg::Connected);
        for n in 0..1000 {
            inbox.push(update("flight", n));
            inbox.push(update("wallet", n));
        }
        let got = inbox.take();
        assert_eq!(got.len(), 3);
        assert!(matches!(&got[1], Msg::Update(u) if u.value == 999));

        // Values from before a lost link are not taken for live ones.
        for n in 0..100 {
            inbox.push(Msg::Connected);
            inbox.push(update("flight", n));
            inbox.push(Msg::Disconnected("lost".into()));
        }
        let got = inbox.take();
        assert_eq!(got.len(), 1);
        assert!(matches!(&got[0], Msg::Disconnected(_)));
    }

    /// A computer that goes silent without closing the connection.
    #[test]
    fn a_silent_stream_ends() {
        use std::io::Write;
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let held = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
            s.write_all(format!("{head}: hello\n\n").as_bytes())
                .unwrap();
            let _ = wait.recv();
        });
        let config = ureq::Agent::config_builder().build();
        let agent = quiet::agent(config, Duration::from_millis(200));
        let resp = agent.get(&url).call().unwrap();
        let started = Instant::now();
        let (inbox, stop) = (Inbox::default(), AtomicBool::new(false));
        read_events(resp.into_body().into_reader(), &inbox, &stop, &|| {});
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(done);
        held.join().unwrap();
    }
}
