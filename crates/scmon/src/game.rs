//! The link to the game's local gRPC telemetry service: the frame stream with reconnects,
//! the capability probe (4.10 answers UNIMPLEMENTED to the action RPCs), and actions (5.x).

use std::sync::Arc;
use std::time::{Duration, Instant};

use scmon_model::{ActionOutcome, ActionStatus, EventKind, EventSource, GameAction};
use tonic::Code;
use tonic::transport::{Channel, Endpoint};

use crate::error::Fail;
use crate::hub::Hub;
use crate::pb;
use crate::pb::game_telemetry_service_client::GameTelemetryServiceClient;

pub type Client = GameTelemetryServiceClient<Channel>;

/// An open stream that stays silent this long is reopened (it may have been opened before
/// the character spawned).
const SILENCE: Duration = Duration::from_secs(10);
/// The action catalog is asked again after this long.
const CATALOG_TTL: Duration = Duration::from_secs(60);
/// At most one action per this interval.
const ACTION_GAP: Duration = Duration::from_millis(100);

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

async fn connect(port: u16) -> Result<Client, tonic::transport::Error> {
    let channel = Endpoint::from_shared(format!("http://127.0.0.1:{port}"))?
        .connect_timeout(Duration::from_secs(2))
        .tcp_nodelay(true)
        .connect()
        .await?;
    Ok(GameTelemetryServiceClient::new(channel).max_decoding_message_size(4 * 1024 * 1024))
}

/// Ports to try: the one from Game.log first, then the configured ones.
fn ports(hub: &Hub) -> Vec<u16> {
    let s = hub.settings();
    let mut out = Vec::new();
    if s.game.port_from_log
        && let Some(p) = hub.client().grpc_port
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
    loop {
        if !game_present(&hub) {
            if was_present {
                log::info!("game closed");
                *link.client.lock().await = None;
                hub.update_link(|l| {
                    l.connected = false;
                    l.error = None;
                });
                hub.clear_snapshot();
                hub.update_client(|c| c.capabilities = Default::default());
                was_present = false;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        }
        was_present = true;
        let mut streamed = false;
        for port in ports(&hub) {
            let Ok(client) = connect(port).await else {
                continue;
            };
            log::debug!("connected to 127.0.0.1:{port}");
            if stream(&hub, &link, client, port).await {
                streamed = true;
                backoff = Duration::from_secs(1);
                break;
            }
        }
        if !streamed {
            hub.update_link(|l| l.connected = false);
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(5));
    }
}

/// Reads frames until the stream ends; `true` when frames came.
async fn stream(hub: &Arc<Hub>, link: &Arc<GameLink>, mut client: Client, port: u16) -> bool {
    let response = match client.telemetry_stream(pb::TelemetryStreamRequest {}).await {
        Ok(r) => r,
        Err(status) => {
            fail(hub, port, &status);
            return false;
        }
    };
    let mut frames = response.into_inner();
    *link.client.lock().await = Some(client.clone());
    hub.update_link(|l| {
        l.connected = true;
        l.error = None;
    });
    hub.update_client(|c| {
        c.grpc_port = Some(port);
        c.capabilities.telemetry = true;
    });
    log::info!("telemetry stream open on port {port}");
    hub.emit(EventKind::TelemetryConnected, EventSource::Derived, None);
    tokio::spawn(probe(hub.clone(), client));

    let mut got = false;
    loop {
        let next = tokio::time::timeout(SILENCE, frames.message()).await;
        match next {
            Ok(Ok(Some(frame))) => {
                got = true;
                hub.push_frame(frame);
            }
            Ok(Ok(None)) => {
                log::info!("telemetry stream ended");
                break;
            }
            Ok(Err(status)) => {
                fail(hub, port, &status);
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
    }
    *link.client.lock().await = None;
    hub.update_link(|l| l.connected = false);
    if got {
        hub.emit(EventKind::TelemetryLost, EventSource::Derived, None);
    }
    got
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
                log::info!("game client is read-only (actions unimplemented)");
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
        && !(1..=5000).contains(&h)
    {
        return Err(Fail::bad_request("hold_ms must be 1..5000"));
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
    fn action_names() {
        assert!(valid_name("v_lights_on"));
        assert!(!valid_name("v lights"));
        assert!(!valid_name(""));
        assert!(!valid_name(&"a".repeat(129)));
    }
}
