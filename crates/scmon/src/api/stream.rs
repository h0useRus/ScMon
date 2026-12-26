//! Streams: SSE per resource (`<resource>/stream`), multiplexed SSE (`/stream`), game events
//! (`/events/stream`) and a two-way WebSocket (`/ws`).

use std::collections::HashMap;
use std::convert::Infallible;
use std::time::Duration;

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, Query, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use scmon_model::*;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_stream::wrappers::ReceiverStream;
use utoipa::OpenApi;

use super::Ctx;
use crate::access::Grant;
use crate::commands;
use crate::error::Fail;
use crate::game;
use crate::resources::{View, change_key};

#[derive(OpenApi)]
#[openapi(paths(stream_many, stream_events, ws))]
pub struct StreamDoc;

pub fn routes() -> Router<Ctx> {
    Router::new()
        .route("/stream", get(stream_many))
        .route("/events/stream", get(stream_events))
        .route("/ws", get(ws))
        // `<resource>/stream` for every resource; static routes win over this one.
        .route("/{*path}", get(stream_one))
}

#[derive(Debug, Clone, Deserialize, utoipa::IntoParams)]
pub struct StreamQuery {
    /// Comma-separated resources (see `/system/...`, `/player/...`); `/stream` only.
    resources: Option<String>,
    /// Updates per second (default 5, up to the configured maximum, 20).
    rate_hz: Option<f32>,
    /// Send a resource only when its data or availability changed.
    #[serde(default)]
    changes_only: bool,
    /// Also send game events (`event: event`); `/stream` only.
    #[serde(default)]
    events: bool,
}

type SseResponse = Response;

fn rate(ctx: &Ctx, asked: Option<f32>) -> Duration {
    let max = ctx.hub.settings().api.max_rate_hz.max(0.5);
    // `?rate_hz=NaN` parses; a NaN period would panic in `Duration::from_secs_f32`.
    let hz = asked
        .filter(|v| v.is_finite())
        .unwrap_or(5.0)
        .clamp(0.2, max);
    Duration::from_secs_f32(1.0 / hz)
}

/// `single`: data is the envelope itself; otherwise a [`ResourceUpdate`].
/// The resources (and events) `grant` may not read, as a 403.
fn check_reads(grant: &Grant, resources: &[String], events: bool) -> Result<(), Fail> {
    if let Some(r) = resources.iter().find(|r| !grant.allows_read(r)) {
        return Err(Fail::insufficient(scmon_model::read_scope(r)));
    }
    if events && !grant.allows("events.read") {
        return Err(Fail::insufficient("events.read"));
    }
    Ok(())
}

/// Ends when the client goes, or its token is revoked or expires.
fn sse(
    ctx: Ctx,
    grant: Grant,
    resources: Vec<String>,
    q: StreamQuery,
    single: bool,
) -> SseResponse {
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let period = rate(&ctx, q.rate_hz);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(period);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut events = ctx.hub.events.subscribe();
        let mut last: HashMap<String, String> = HashMap::new();
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    if !ctx.hub.access.still_valid(&ctx.hub, &grant) {
                        return;
                    }
                    let view = View::new(&ctx.hub);
                    for r in &resources {
                        let Some(value) = view.get(r) else { continue };
                        if q.changes_only {
                            let key = change_key(&value);
                            if last.get(r) == Some(&key) {
                                continue;
                            }
                            last.insert(r.clone(), key);
                        }
                        let event = if single {
                            Event::default().event("update").json_data(&value)
                        } else {
                            Event::default().event("update").json_data(ResourceUpdate {
                                resource: r.clone(),
                                value,
                            })
                        };
                        if let Ok(e) = event
                            && tx.send(Ok(e)).await.is_err()
                        {
                            return;
                        }
                    }
                }
                ev = events.recv(), if q.events => {
                    if let Ok(ev) = ev
                        && let Ok(e) = Event::default().event("event").json_data(&ev)
                        && tx.send(Ok(e)).await.is_err()
                    {
                        return;
                    }
                }
                _ = tx.closed() => return,
            }
        }
    });
    Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// Several resources in one SSE stream: `event: update` with `{resource, value}`, and with
/// `events=true` also `event: event` with game events.
#[utoipa::path(get, path = "/stream", tag = "Streams", params(StreamQuery),
    responses((status = 200, description = "text/event-stream of ResourceUpdate", body = ResourceUpdate,
        content_type = "text/event-stream"), (status = 400, body = ApiError)))]
pub async fn stream_many(
    State(c): State<Ctx>,
    Extension(grant): Extension<Grant>,
    Query(q): Query<StreamQuery>,
) -> Result<SseResponse, Fail> {
    let list = match q.resources.as_deref() {
        Some(list) => parse_resource_list(list)
            .map_err(|bad| Fail::bad_request(format!("unknown resources: {}", bad.join(", "))))?,
        None => vec!["system/status".to_string()],
    };
    check_reads(&grant, &list, q.events)?;
    Ok(sse(c, grant, list, q, false))
}

/// Game and derived events as they happen (`event: event`).
#[utoipa::path(get, path = "/events/stream", tag = "Events",
    responses((status = 200, description = "text/event-stream of GameEvent", body = GameEvent,
        content_type = "text/event-stream")))]
pub async fn stream_events(
    State(c): State<Ctx>,
    Extension(grant): Extension<Grant>,
) -> SseResponse {
    let q = StreamQuery {
        resources: None,
        rate_hz: Some(0.2),
        changes_only: true,
        events: true,
    };
    sse(c, grant, Vec::new(), q, false)
}

/// `GET /<resource>/stream`: one resource, each update's data is its envelope.
async fn stream_one(
    State(c): State<Ctx>,
    Extension(grant): Extension<Grant>,
    Path(path): Path<String>,
    Query(q): Query<StreamQuery>,
) -> Response {
    match path.strip_suffix("/stream") {
        // The guard checked the resource's scope.
        Some(r) if is_resource(r) => sse(c, grant, vec![r.to_string()], q, true),
        _ => Fail::not_found(format!("no resource /{path}")).into_response(),
    }
}

/// Two-way WebSocket. Send JSON messages:
///
/// - `{"op":"subscribe","resources":["vehicle/flight","wallet"],"rate_hz":10,"changes_only":true,"events":true}`
/// - `{"op":"unsubscribe"}`
/// - `{"op":"get","resource":"wallet","id":1}`
/// - `{"op":"patch","resource":"vehicle/lights","body":{"on":true},"id":2}`
/// - `{"op":"invoke","action":"v_lights","hold_ms":null,"confirm":false,"id":3}` or
///   `{"op":"invoke","command":"vehicle/quantum/engage","id":4}`
///
/// Received: `{"type":"update","resource":..,"value":{data,meta}}`, `{"type":"event","event":..}`,
/// `{"type":"result","id":..,"ok":true,"body":..}` or `{"type":"result","id":..,"ok":false,"error":{..}}`.
#[utoipa::path(get, path = "/ws", tag = "Streams",
    responses((status = 101, description = "WebSocket upgrade")))]
pub async fn ws(
    State(c): State<Ctx>,
    Extension(grant): Extension<Grant>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade.on_upgrade(move |socket| session(c, grant, socket))
}

#[derive(Debug, Clone, Default)]
struct Subscription {
    resources: Vec<String>,
    period: Option<Duration>,
    changes_only: bool,
    events: bool,
}

/// Closes when the client goes, or its token is revoked or expires.
async fn session(ctx: Ctx, grant: Grant, socket: WebSocket) {
    let (mut sink, mut incoming) = socket.split();
    let (out, mut out_rx) = mpsc::channel::<Value>(128);
    let (sub_tx, sub_rx) = watch::channel(Subscription::default());

    let writer = tokio::spawn(async move {
        while let Some(v) = out_rx.recv().await {
            if sink
                .send(Message::Text(v.to_string().into()))
                .await
                .is_err()
            {
                break;
            }
        }
    });
    let mut pusher = tokio::spawn(push(ctx.clone(), grant.clone(), sub_rx, out.clone()));

    loop {
        let msg = tokio::select! {
            m = incoming.next() => m,
            // Ends only when the token is no longer good, or the socket is gone.
            _ = &mut pusher => break,
        };
        let Some(Ok(msg)) = msg else { break };
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        let reply = match serde_json::from_str::<Value>(&text) {
            Ok(req) => handle(&ctx, &grant, &req, &sub_tx).await,
            Err(e) => Some(json!({"type": "error", "message": e.to_string()})),
        };
        if let Some(r) = reply
            && out.send(r).await.is_err()
        {
            break;
        }
    }
    pusher.abort();
    writer.abort();
}

fn result(id: &Value, r: Result<Value, Fail>) -> Value {
    match r {
        Ok(body) => json!({"type": "result", "id": id, "ok": true, "body": body}),
        Err(f) => json!({"type": "result", "id": id, "ok": false, "error": f.body()}),
    }
}

async fn handle(
    ctx: &Ctx,
    grant: &Grant,
    req: &Value,
    sub: &watch::Sender<Subscription>,
) -> Option<Value> {
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let s = |k: &str| req.get(k).and_then(|v| v.as_str()).map(str::to_string);
    match s("op").as_deref() {
        Some("subscribe") => {
            let names: Vec<String> = req
                .get("resources")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let list = match parse_resource_list(&names.join(",")) {
                Ok(l) => l,
                Err(bad) => {
                    return Some(result(
                        &id,
                        Err(Fail::bad_request(format!(
                            "unknown resources: {}",
                            bad.join(", ")
                        ))),
                    ));
                }
            };
            let events = req.get("events").and_then(|v| v.as_bool()).unwrap_or(false);
            if let Err(f) = check_reads(grant, &list, events) {
                return Some(result(&id, Err(f)));
            }
            let asked = req
                .get("rate_hz")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32);
            sub.send_replace(Subscription {
                resources: list.clone(),
                period: Some(rate(ctx, asked)),
                changes_only: req
                    .get("changes_only")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                events,
            });
            Some(result(&id, Ok(json!({"resources": list}))))
        }
        Some("unsubscribe") => {
            sub.send_replace(Subscription::default());
            Some(result(&id, Ok(Value::Null)))
        }
        Some("get") => {
            let r = s("resource").unwrap_or_default();
            let v = super::read::allowed_path(grant, &r).and_then(|()| {
                View::new(&ctx.hub)
                    .value(&r)
                    .ok_or_else(|| Fail::not_found(format!("no resource {r}")))
            });
            Some(result(&id, v))
        }
        Some("patch") => {
            let r = s("resource").unwrap_or_default();
            let body = req.get("body").cloned().unwrap_or(Value::Null);
            let scope = scmon_model::write_scope(&r).unwrap_or(scmon_model::CONFIG);
            let out = if grant.allows(scope) {
                commands::patch(&ctx.hub, &ctx.link, &r, body)
                    .await
                    .map(|x| serde_json::to_value(x).unwrap_or_default())
            } else {
                Err(Fail::insufficient(scope))
            };
            Some(result(&id, out))
        }
        Some("invoke") => {
            let hold = req
                .get("hold_ms")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            let confirm = req
                .get("confirm")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let out = if let Some(cmd) = s("command") {
                let scope = scmon_model::write_scope(&cmd).unwrap_or(scmon_model::CONFIG);
                match commands::command(&cmd) {
                    Some(_) if !grant.allows(scope) => Err(Fail::insufficient(scope)),
                    Some(step) => commands::run(
                        &ctx.hub,
                        &ctx.link,
                        json!({"command": cmd}),
                        vec![step],
                        confirm,
                        hold,
                    )
                    .await
                    .map(|x| serde_json::to_value(x).unwrap_or_default()),
                    None => Err(Fail::not_found(format!("no command {cmd}"))),
                }
            } else if let Some(action) = s("action") {
                if !ctx.hub.writable() {
                    Err(Fail::unsupported())
                } else if let Err(f) = super::write::check_action(ctx, grant, &action).await {
                    Err(f)
                } else {
                    game::trigger(&ctx.hub, &ctx.link, &action, hold, confirm)
                        .await
                        .map(|x| serde_json::to_value(x).unwrap_or_default())
                }
            } else {
                Err(Fail::bad_request("invoke needs \"action\" or \"command\""))
            };
            Some(result(&id, out))
        }
        _ => Some(result(&id, Err(Fail::bad_request("unknown op")))),
    }
}

/// Sends the subscribed resources (and events) until the socket closes or the token is no
/// longer good.
async fn push(
    ctx: Ctx,
    grant: Grant,
    mut sub: watch::Receiver<Subscription>,
    out: mpsc::Sender<Value>,
) {
    let mut events = ctx.hub.events.subscribe();
    let mut last: HashMap<String, String> = HashMap::new();
    loop {
        let current = sub.borrow_and_update().clone();
        let Some(period) = current.period else {
            tokio::select! {
                changed = sub.changed() => if changed.is_err() { return; },
                _ = tokio::time::sleep(Duration::from_secs(1)) => {
                    if !ctx.hub.access.still_valid(&ctx.hub, &grant) { return; }
                }
            }
            continue;
        };
        let mut tick = tokio::time::interval(period);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        last.clear();
        loop {
            tokio::select! {
                changed = sub.changed() => {
                    if changed.is_err() { return; }
                    break;
                }
                _ = tick.tick() => {
                    if !ctx.hub.access.still_valid(&ctx.hub, &grant) {
                        return;
                    }
                    let view = View::new(&ctx.hub);
                    for r in &current.resources {
                        let Some(value) = view.get(r) else { continue };
                        if current.changes_only {
                            let key = change_key(&value);
                            if last.get(r) == Some(&key) { continue; }
                            last.insert(r.clone(), key);
                        }
                        if out.send(json!({"type": "update", "resource": r, "value": value})).await.is_err() {
                            return;
                        }
                    }
                }
                ev = events.recv(), if current.events => {
                    if let Ok(ev) = ev
                        && out.send(json!({"type": "event", "event": ev})).await.is_err()
                    {
                        return;
                    }
                }
            }
        }
    }
}
