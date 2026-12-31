//! The link to the game's local gRPC telemetry service: the frame stream with reconnects,
//! the capability probe (whether the game takes actions), and actions.
//!
//! 5.0+ wants the player's passphrase on every call (`authorization: Bearer <passphrase>`,
//! official SDK docs): a wrong one answers UNAUTHENTICATED, a burst of wrong ones
//! RESOURCE_EXHAUSTED for up to a second. A refused passphrase is not tried again until it
//! changes, so ScMon never feeds the game's throttle.

use std::sync::Arc;
use std::time::{Duration, Instant};

use scmon_model::{ActionOutcome, ActionStatus, EventKind, EventSource, GameAction};
use tonic::Code;
use tonic::metadata::{Ascii, MetadataValue};
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Channel, Endpoint};

use crate::error::Fail;
use crate::hub::Hub;
use crate::pb;
use crate::pb::game_telemetry_service_client::GameTelemetryServiceClient;

pub type Client = GameTelemetryServiceClient<InterceptedService<Channel, Bearer>>;

/// An open stream that stays silent this long is reopened (it may have been opened before
/// the character spawned).
const SILENCE: Duration = Duration::from_secs(10);
/// The action catalog is asked again after this long.
const CATALOG_TTL: Duration = Duration::from_secs(60);
/// At most one action per this interval (the game refuses the same action within 200 ms).
const ACTION_GAP: Duration = Duration::from_millis(100);
/// The longest hold the game takes (it clamps `hold_ms` to 10 s).
const HOLD_MAX_MS: u32 = 10_000;
/// The game throttles every call for up to a second after a burst of wrong passphrases.
const THROTTLE: Duration = Duration::from_millis(1100);
/// A refused passphrase is tried again after this long (the game may have been restarted
/// or given that passphrase in its console); one call this rarely never trips the throttle.
const REFUSED_RETRY: Duration = Duration::from_secs(30);
/// How often an open stream checks whether the passphrase changed.
const PASS_CHECK: Duration = Duration::from_secs(1);
/// The longest passphrase the game takes, in bytes.
pub const PASSPHRASE_MAX: usize = 128;

/// Checks a passphrase as the game takes it: trimmed, printable ASCII, at most 128 bytes.
/// `Ok(None)`: empty, no passphrase.
pub fn parse_passphrase(text: &str) -> Result<Option<String>, &'static str> {
    let p = text.trim();
    if p.is_empty() {
        return Ok(None);
    }
    if !p.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return Err("the passphrase may hold only printable ASCII characters");
    }
    if p.len() > PASSPHRASE_MAX {
        return Err("the passphrase is longer than 128 characters");
    }
    Ok(Some(p.to_string()))
}

/// The passphrase to send: the one in ScMon's settings, else the one in the running channel's
/// user.cfg.
pub(crate) fn passphrase(hub: &Hub) -> Result<Option<String>, &'static str> {
    if let Some(p) = parse_passphrase(&hub.settings().game.passphrase)? {
        return Ok(Some(p));
    }
    let from_cfg = channel_dir(hub).and_then(|d| crate::detect::user_cfg_passphrase(&d));
    parse_passphrase(from_cfg.as_deref().unwrap_or_default())
}

fn channel_dir(hub: &Hub) -> Option<std::path::PathBuf> {
    let exe = hub.client().exe_path?;
    crate::detect::channel_of(std::path::Path::new(&exe)).map(|(_, d)| d)
}

/// Adds `authorization: Bearer <passphrase>` to every call; sends nothing without one.
/// `Debug` never shows the passphrase.
#[derive(Clone, Default)]
pub struct Bearer(Option<MetadataValue<Ascii>>);

impl Bearer {
    pub fn new(passphrase: Option<&str>) -> Self {
        Self(passphrase.and_then(|p| {
            let mut v: MetadataValue<Ascii> = format!("Bearer {p}").parse().ok()?;
            v.set_sensitive(true);
            Some(v)
        }))
    }
}

impl std::fmt::Debug for Bearer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Bearer(..)"
        } else {
            "Bearer(none)"
        })
    }
}

impl Interceptor for Bearer {
    fn call(&mut self, mut req: tonic::Request<()>) -> Result<tonic::Request<()>, tonic::Status> {
        if let Some(v) = &self.0 {
            req.metadata_mut().insert("authorization", v.clone());
        }
        Ok(req)
    }
}

/// How a stream attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// Frames came, then the stream ended or broke.
    Streamed,
    /// No frames (no service, refused, silent).
    Nothing,
    /// The game refused the passphrase.
    Rejected,
    /// The game throttles after wrong passphrases: wait before the next call.
    Throttled,
    /// The passphrase changed while streaming: reconnect with the new one.
    NewPassphrase,
}

/// The connected client (for actions) and the action rate gate.
pub struct GameLink {
    client: tokio::sync::Mutex<Option<Client>>,
    last_action: tokio::sync::Mutex<Option<Instant>>,
}

impl GameLink {
    pub fn new() -> Self {
        Self {
            client: tokio::sync::Mutex::new(None),
            last_action: tokio::sync::Mutex::new(None),
        }
    }
}

impl Default for GameLink {
    fn default() -> Self {
        Self::new()
    }
}

async fn connect(port: u16, passphrase: Option<&str>) -> Result<Client, tonic::transport::Error> {
    let channel = Endpoint::from_shared(format!("http://127.0.0.1:{port}"))?
        .connect_timeout(Duration::from_secs(2))
        .tcp_nodelay(true)
        .connect()
        .await?;
    Ok(
        GameTelemetryServiceClient::with_interceptor(channel, Bearer::new(passphrase))
            .max_decoding_message_size(4 * 1024 * 1024),
    )
}

/// Ports to try: the one from Game.log first, then `grpc.client.server.port` from user.cfg,
/// then the configured ones.
fn ports(hub: &Hub) -> Vec<u16> {
    let s = hub.settings();
    let mut out = Vec::new();
    if s.game.port_from_log
        && let Some(p) = hub.client().grpc_port
    {
        out.push(p);
    }
    if let Some(p) = channel_dir(hub).and_then(|d| crate::detect::user_cfg_port(&d))
        && !out.contains(&p)
    {
        out.push(p);
    }
    for p in s.game.ports {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn game_present(hub: &Hub) -> bool {
    hub.client().running || hub.settings().game.assume_running
}

/// Runs for the life of the app.
pub async fn run(hub: Arc<Hub>, link: Arc<GameLink>) {
    let mut backoff = Duration::from_secs(1);
    let mut was_present = false;
    // The passphrase the game refused, and when: not sent again until it changes (or
    // REFUSED_RETRY later).
    let mut refused: Option<(Option<String>, Instant)> = None;
    loop {
        if !game_present(&hub) {
            if was_present {
                log::info!("game closed");
                *link.client.lock().await = None;
                refused = None;
                hub.update_link(|l| {
                    l.connected = false;
                    l.error = None;
                    l.auth_rejected = false;
                });
                hub.clear_snapshot();
                hub.update_client(|c| c.capabilities = Default::default());
                was_present = false;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        }
        was_present = true;
        let pass = match passphrase(&hub) {
            Ok(p) => p,
            Err(e) => {
                hub.update_link(|l| l.error = Some(e.to_string()));
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        if let Some((p, at)) = &refused {
            if *p == pass && at.elapsed() < REFUSED_RETRY {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            if *p != pass {
                log::info!("telemetry passphrase changed, trying again");
                hub.update_link(|l| {
                    l.auth_rejected = false;
                    l.error = None;
                });
            }
            refused = None;
        }
        let mut streamed = false;
        for port in ports(&hub) {
            let Ok(client) = connect(port, pass.as_deref()).await else {
                continue;
            };
            log::debug!("connected to 127.0.0.1:{port}");
            match stream(&hub, &link, client, port, &pass).await {
                Ended::Streamed | Ended::NewPassphrase => {
                    streamed = true;
                    backoff = Duration::from_secs(1);
                    break;
                }
                Ended::Rejected => {
                    refused = Some((pass.clone(), Instant::now()));
                    break;
                }
                Ended::Throttled => {
                    tokio::time::sleep(THROTTLE).await;
                    break;
                }
                Ended::Nothing => {}
            }
        }
        if !streamed {
            hub.update_link(|l| l.connected = false);
        }
        if refused.is_some() {
            continue;
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(5));
    }
}

/// What a refused call means for the stream loop.
fn ended_by(status: &tonic::Status) -> Ended {
    match status.code() {
        Code::Unauthenticated => Ended::Rejected,
        Code::ResourceExhausted => Ended::Throttled,
        _ => Ended::Nothing,
    }
}

/// Reads frames until the stream ends.
async fn stream(
    hub: &Arc<Hub>,
    link: &Arc<GameLink>,
    mut client: Client,
    port: u16,
    pass: &Option<String>,
) -> Ended {
    let response = match client.telemetry_stream(pb::TelemetryStreamRequest {}).await {
        Ok(r) => r,
        Err(status) => {
            fail(hub, port, &status);
            return ended_by(&status);
        }
    };
    let mut frames = response.into_inner();
    *link.client.lock().await = Some(client.clone());
    crate::tray::copilot_with_game(hub, hub.link().ended);
    hub.update_link(|l| {
        l.connected = true;
        l.error = None;
        l.auth_rejected = false;
    });
    hub.update_client(|c| {
        c.grpc_port = Some(port);
        c.capabilities.telemetry = true;
    });
    log::info!("telemetry stream open on port {port}");
    hub.emit(EventKind::TelemetryConnected, EventSource::Derived, None);
    tokio::spawn(probe(hub.clone(), client));

    let mut got = false;
    let mut sticks = crate::sticks::Sticks::default();
    let mut ended = Ended::Nothing;
    let mut pass_checked = Instant::now();
    let mut pass_differs = false;
    loop {
        let next = tokio::time::timeout(SILENCE, frames.message()).await;
        match next {
            Ok(Ok(Some(frame))) => {
                got = true;
                let wanted = hub.settings().game.joystick;
                // A partial frame without the vehicle leaves the stick as it was, like the
                // vehicle's own section (they are served together).
                if !wanted || frame.vehicle.is_some() {
                    let controls = wanted.then(|| {
                        let dir = hub
                            .client()
                            .exe_path
                            .and_then(|e| crate::detect::channel_of(std::path::Path::new(&e)));
                        sticks.read(dir.as_ref().map(|(_, dir)| dir.as_path()))
                    });
                    *hub.controls.write().unwrap_or_else(|e| e.into_inner()) = controls.flatten();
                }
                hub.push_frame(frame);
            }
            Ok(Ok(None)) => {
                log::info!("telemetry stream ended");
                break;
            }
            Ok(Err(status)) => {
                // Regenerating the passphrase in the game closes open streams with
                // UNAUTHENTICATED.
                fail(hub, port, &status);
                ended = ended_by(&status);
                break;
            }
            Err(_) => {
                log::info!("telemetry stream silent for {SILENCE:?}, reopening");
                break;
            }
        }
        if !game_present(hub) {
            break;
        }
        // At most once a second (it may read user.cfg), and only a change seen twice in a row
        // counts: a user.cfg the game is writing just then does not drop the stream.
        if got && pass_checked.elapsed() >= PASS_CHECK {
            pass_checked = Instant::now();
            if passphrase(hub).ok().as_ref() != Some(pass) {
                if pass_differs {
                    log::info!("telemetry passphrase changed, reconnecting");
                    ended = Ended::NewPassphrase;
                    break;
                }
                pass_differs = true;
            } else {
                pass_differs = false;
            }
        }
    }
    *link.client.lock().await = None;
    hub.update_link(|l| {
        l.connected = false;
        l.ended = Some(Instant::now());
    });
    if got {
        hub.emit(EventKind::TelemetryLost, EventSource::Derived, None);
    }
    match ended {
        Ended::Nothing if got => Ended::Streamed,
        e => e,
    }
}

/// Logs a gRPC error; protocol errors (not plain disconnects) turn the status red.
fn fail(hub: &Hub, port: u16, status: &tonic::Status) {
    // A game that quits or crashes breaks the connection (Unavailable, Unknown "h2 protocol
    // error"...): that is a disconnect, not an error. Red is for a service that answers
    // but does not speak this protocol.
    let decode = status.message().contains("decode");
    let ordinary = !decode
        && !matches!(
            status.code(),
            Code::Unimplemented
                | Code::Internal
                | Code::DataLoss
                | Code::InvalidArgument
                | Code::FailedPrecondition
                | Code::PermissionDenied
                | Code::Unauthenticated
                | Code::ResourceExhausted
        );
    if ordinary {
        log::debug!("port {port}: {status}");
        return;
    }
    let message = match status.code() {
        Code::Unauthenticated => {
            hub.update_link(|l| l.auth_rejected = true);
            "the game refused the telemetry passphrase: copy it from Options > Comms, FOIP, VR & \
             Head Tracking > Game Telemetry Passphrase into SC Monitor's Game settings"
                .to_string()
        }
        Code::ResourceExhausted => {
            "the game throttles calls after wrong passphrases; retrying in a second".to_string()
        }
        Code::Unimplemented => {
            "the game's gRPC service does not offer TelemetryStream (different protocol?)"
                .to_string()
        }
        Code::Internal if status.message().contains("decode") => {
            format!(
                "telemetry frames do not decode (protocol changed?): {}",
                status.message()
            )
        }
        _ => format!("gRPC error {:?}: {}", status.code(), status.message()),
    };
    log::warn!("port {port}: {message}");
    hub.update_link(|l| l.error = Some(message));
}

/// Finds out whether this build takes actions and caches the catalog.
/// A failed probe (timeout while the game loads...) is retried a few times; if it never
/// answers, the capability stays unknown (not writable) until a later catalog request or a
/// reconnect gets an answer.
async fn probe(hub: Arc<Hub>, mut client: Client) {
    const ATTEMPTS: u32 = 6;
    for attempt in 1..=ATTEMPTS {
        let mut req = tonic::Request::new(pb::ListTriggerableActionsRequest {});
        req.set_timeout(Duration::from_secs(3));
        match client.list_triggerable_actions(req).await {
            Ok(r) => {
                let list = r.into_inner().actions;
                log::info!("game client takes actions ({} listed)", list.len());
                hub.update_client(|c| c.capabilities.actions = Some(true));
                if !list.is_empty() {
                    store_catalog(&hub, list);
                }
                return;
            }
            Err(s) if s.code() == Code::Unimplemented => {
                log::info!("game client takes no actions (unimplemented)");
                hub.update_client(|c| c.capabilities.actions = Some(false));
                return;
            }
            Err(s) => {
                log::info!("action probe failed ({attempt}/{ATTEMPTS}): {s}");
                if !hub.link().connected || hub.client().capabilities.actions.is_some() {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

fn store_catalog(hub: &Hub, list: Vec<pb::TriggerableAction>) {
    let actions = list
        .into_iter()
        .map(|a| GameAction {
            name: a.action_name,
            category: a.category,
            holdable: a.holdable,
        })
        .collect();
    *hub.catalog.write().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), actions));
}

async fn client(link: &GameLink) -> Result<Client, Fail> {
    link.client
        .lock()
        .await
        .clone()
        .ok_or_else(|| Fail::unavailable("no telemetry link to the game"))
}

/// The game's triggerable actions (cached for a minute; an empty list before spawn is not
/// cached).
pub async fn catalog(hub: &Hub, link: &GameLink) -> Result<Vec<GameAction>, Fail> {
    if hub.client().capabilities.actions == Some(false) {
        return Err(Fail::unsupported());
    }
    if let Some((at, list)) = hub
        .catalog
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        && at.elapsed() < CATALOG_TTL
    {
        return Ok(list.clone());
    }
    let mut c = client(link).await?;
    let mut req = tonic::Request::new(pb::ListTriggerableActionsRequest {});
    req.set_timeout(Duration::from_millis(1500));
    match c.list_triggerable_actions(req).await {
        Ok(r) => {
            let list = r.into_inner().actions;
            hub.update_client(|c| c.capabilities.actions = Some(true));
            if !list.is_empty() {
                store_catalog(hub, list);
            }
            Ok(hub
                .catalog
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|(_, l)| l.clone())
                .unwrap_or_default())
        }
        Err(s) if s.code() == Code::Unimplemented => {
            hub.update_client(|c| c.capabilities.actions = Some(false));
            Err(Fail::unsupported())
        }
        Err(s) => Err(Fail::unavailable(format!("listing actions: {s}"))),
    }
}

/// Actions that need `confirm: true`.
pub const DANGEROUS: &[&str] = &[
    "v_self_destruct",
    "v_eject",
    "v_emergency_exit",
    "v_power_set_off",
    "v_power_toggle",
    "v_open_all_doors",
    "v_toggle_all_doors",
    "v_unlock_all_doors",
    "v_unlock_all_ports",
    "v_toggle_all_doorlocks",
    "v_toggle_all_portlocks",
];

pub fn valid_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Triggers one action, as if its key were pressed.
pub async fn trigger(
    hub: &Hub,
    link: &GameLink,
    name: &str,
    hold_ms: Option<u32>,
    confirm: bool,
) -> Result<ActionOutcome, Fail> {
    if !valid_name(name) {
        return Err(Fail::bad_request("action names are [A-Za-z0-9_-]{1,128}"));
    }
    if let Some(h) = hold_ms
        && !(1..=HOLD_MAX_MS).contains(&h)
    {
        return Err(Fail::bad_request("hold_ms must be 1..10000"));
    }
    if DANGEROUS.contains(&name) && !confirm {
        return Err(Fail::new(
            409,
            "confirm_required",
            format!("{name} is dangerous: send \"confirm\": true"),
        ));
    }
    if hub.client().capabilities.actions == Some(false) {
        return Err(Fail::unsupported());
    }
    let mut c = client(link).await?;
    {
        let mut last = link.last_action.lock().await;
        if let Some(t) = *last {
            let wait = ACTION_GAP.saturating_sub(t.elapsed());
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
        }
        *last = Some(Instant::now());
    }
    let mut req = tonic::Request::new(pb::TriggerGameActionRequest {
        action_name: name.to_string(),
        hold_ms,
    });
    req.set_timeout(Duration::from_secs(2));
    match c.trigger_game_action(req).await {
        Ok(r) => {
            let r = r.into_inner();
            let status = crate::map::action_status(r.status);
            log::info!("action {name}: {status:?} {}", r.message);
            Ok(ActionOutcome {
                action: name.to_string(),
                status,
                message: r.message,
            })
        }
        Err(s) if s.code() == Code::Unimplemented => {
            hub.update_client(|c| c.capabilities.actions = Some(false));
            Err(Fail::unsupported())
        }
        Err(s) => Ok(ActionOutcome {
            action: name.to_string(),
            status: ActionStatus::Failed,
            message: s.message().to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passphrases() {
        assert_eq!(
            parse_passphrase("  pilot-vanguard-missile\n"),
            Ok(Some("pilot-vanguard-missile".into()))
        );
        assert_eq!(parse_passphrase(" \t "), Ok(None));
        assert!(parse_passphrase("pilot-vänguard").is_err());
        assert!(parse_passphrase(&"a".repeat(PASSPHRASE_MAX)).is_ok());
        assert!(parse_passphrase(&"a".repeat(PASSPHRASE_MAX + 1)).is_err());
    }

    #[test]
    fn bearer_header() {
        let req = Bearer::new(Some("a b"))
            .call(tonic::Request::new(()))
            .unwrap();
        assert_eq!(
            req.metadata()
                .get("authorization")
                .unwrap()
                .to_str()
                .unwrap(),
            "Bearer a b"
        );
        assert!(!format!("{:?}", Bearer::new(Some("secret"))).contains("secret"));
        let req = Bearer::new(None).call(tonic::Request::new(())).unwrap();
        assert!(req.metadata().get("authorization").is_none());
    }

    #[test]
    fn action_names() {
        assert!(valid_name("v_lights_on"));
        assert!(!valid_name("v lights"));
        assert!(!valid_name(""));
        assert!(!valid_name(&"a".repeat(129)));
    }
}
