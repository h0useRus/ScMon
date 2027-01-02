//! GET of every resource, plus events, raw sections and single values.

use axum::Json;
use axum::Router;
use axum::extract::{Extension, Path, Query, State};
use axum::http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use scmon_model::*;
use serde::Deserialize;
use utoipa::OpenApi;

use super::Ctx;
use crate::access::Grant;
use crate::error::Fail;
use crate::resources::View;

/// One GET handler (documented) per resource.
macro_rules! reads {
    ($( $name:ident: $path:literal, $tag:literal, $ty:ty, $method:ident, $desc:literal; )*) => {
        $(
            #[utoipa::path(get, path = $path, tag = $tag, description = $desc,
                responses((status = 200, description = "`{data, meta}`", body = Envelope<$ty>)))]
            pub async fn $name(State(c): State<Ctx>) -> Json<Envelope<$ty>> {
                Json(View::new(&c.hub).$method())
            }
        )*

        #[derive(OpenApi)]
        #[openapi(paths($($name,)* events, shards, usage, raw, values, clip, model, picture))]
        pub struct ReadDoc;

        pub fn routes() -> Router<Ctx> {
            Router::new()
                $( .route($path, get($name)) )*
                .route("/events", get(events))
                .route("/session/shards", get(shards))
                .route("/system/usage", get(usage))
                .route("/telemetry/raw", get(raw))
                .route("/values", get(values))
                .route("/vehicle/messages/clips/{clip}", get(clip))
                .route("/vehicle/model", get(model))
                .route("/vehicle/model/images/{id}/{view}", get(picture))
        }
    };
}

reads! {
    system_status: "/system/status", "System", SystemStatus, system_status,
        "Tray state (gray: game not running, blue: no telemetry, green: telemetry flows, red: error), frame rate, uptime.";
    system_client: "/system/client", "System", ClientInfo, system_client,
        "The detected game client: channel, version, build, gRPC port, capabilities. `hint` when telemetry does not flow: `enable_user_cfg` (Game Telemetry in the game's options, or server.game.telemetry.enabled=1 in user.cfg), `enter_passphrase` (5.0+: the game refused the passphrase; copy it from Options > Comms, FOIP, VR & Head Tracking into SC Monitor's Game settings), `spawn_character`, `enable_actions`, `other_channel` (a game runs in `other_channel`, but SC Monitor is set to follow another one, `follows`).";
    system_forwarding: "/system/forwarding", "System", ForwardingStatus, system_forwarding,
        "Forwarding to a remote site and OSC: counters and the last error.";
    system_screens: "/system/screens", "Screens", ScreensNow, system_screens,
        "The player's screens that are open on this computer, the layout each shows, and the states of the game that hold now.";
    session: "/session", "Session", Session, session, "Game state, menu, game mode, shard.";
    session_performance: "/session/performance", "Session", Performance, session_performance,
        "Client frame times and VRAM (only when the game sends debug info).";
    session_network: "/session/network", "Session", Network, session_network,
        "Ping, packet loss, bandwidth, server performance (only when the game sends debug info).";
    player: "/player", "Player", Player, player,
        "Name, locomotion (on_foot / eva / seated), crew role, seat, operator mode, CrimeStat.";
    player_vitals: "/player/vitals", "Player", Vitals, player_vitals,
        "Health, oxygen, hunger, thirst, body temperature (`{current, max, ratio}`), heart rate, gravity (g), pressure (atm), intoxication, injuries by body part (from the game's log).";
    player_environment: "/player/environment", "Player", Environment, player_environment,
        "Outside temperature, radiation, breathable atmosphere.";
    player_location: "/player/location", "Player", Location, player_location,
        "Location hierarchy, jurisdiction, armistice zone (5.x), monitored space (from the game's log).";
    wallet: "/wallet", "Wallet", Wallet, wallet, "aUEC balance.";
    contract: "/contracts/tracked", "Contracts", Contract, contract,
        "The tracked contract: title, giver, current objective, progress, deadline (5.x).";
    vehicle: "/vehicle", "Vehicle", Vehicle, vehicle,
        "The vehicle the player sits in: name, class, manufacturer, kind, hull health, landed.";
    ship: "/ship", "Vehicle", Vehicle, ship,
        "Same as `/vehicle`, available only while the vehicle is a spaceship.";
    flight: "/vehicle/flight", "Vehicle", Flight, flight,
        "Speed, altitude (null far from a surface), radar altitude, vertical speed, heading, G load, and how far the pilot's stick is pushed (`controls`, read by SC Monitor).";
    assists: "/vehicle/flight/assists", "Vehicle", Assists, assists,
        "IFCS assists, each `{enabled, active}`: coupled, ESP, G-safe, cruise, speed limiter, proximity...";
    boost: "/vehicle/flight/boost", "Vehicle", Boost, boost, "Afterburner: engaged, output, reserves.";
    fuel: "/vehicle/fuel", "Vehicle", Fuel, fuel, "Hydrogen and quantum fuel, 0..1.";
    landing_gear: "/vehicle/landing-gear", "Vehicle", LandingGear, landing_gear,
        "Landing gear, VTOL, transformation; absent: the vehicle has none.";
    lights: "/vehicle/lights", "Vehicle", Lights, lights, "Exterior lights.";
    power: "/vehicle/power", "Vehicle", Power, power, "Power per subsystem.";
    shields: "/vehicle/shields", "Vehicle", Shields, shields, "Shield level and faces, 0..1.";
    doors: "/vehicle/doors", "Vehicle", Doors, doors, "Doors open and locked.";
    master_mode: "/vehicle/master-mode", "Vehicle", MasterMode, master_mode,
        "Master mode (nav / scm / stealth).";
    quantum: "/vehicle/quantum", "Vehicle", Quantum, quantum,
        "Quantum drive: state, spool, calibration, destination, ETA, distance.";
    warnings: "/vehicle/warnings", "Vehicle", Warnings, warnings,
        "Cockpit annunciators: nominal, off, minor, major (and flashing).";
    messages: "/vehicle/messages", "Vehicle", Messages, messages,
        "What SC Monitor warns of, the most urgent first: missile, proximity, terrain, hull and shields. Only what the player switched on; the thresholds are in the settings.";
    hud: "/vehicle/hud", "Vehicle", Hud, hud, "Advanced HUD, labels, course prediction, night vision.";
    weapons: "/vehicle/weapons", "Weapons", Weapons, weapons,
        "Weapon preset, weapons (powered, ready, in preset), weapon settings.";
    countermeasures: "/vehicle/countermeasures", "Weapons", Countermeasures, countermeasures,
        "Decoys and noise left.";
    turret: "/vehicle/turret", "Vehicle", Turret, turret, "Turret night vision.";
    haptics: "/vehicle/haptics", "Vehicle", Haptics, haptics,
        "Force feedback the game asks for: resistance and damping per axis, gunfire, stick shaker.";
    heading_marker: "/navigation/heading-marker", "Navigation", HeadingMarker, heading_marker,
        "A heading to fly (degrees on the game's compass) with an optional label, set with PUT; dashboards show it on their heading scale. Not available until set.";
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct EventsQuery {
    /// At most this many, newest last (default 50, up to 200).
    limit: Option<usize>,
    /// Only events after this `seq`.
    since: Option<u64>,
}

/// Recent game and derived events.
#[utoipa::path(get, path = "/events", tag = "Events", params(EventsQuery),
    responses((status = 200, body = [GameEvent])))]
pub async fn events(State(c): State<Ctx>, Query(q): Query<EventsQuery>) -> Json<Vec<GameEvent>> {
    Json(c.hub.recent_events(q.limit.unwrap_or(50).min(200), q.since))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ShardsQuery {
    /// At most this many (default 100, up to 1000).
    limit: Option<usize>,
}

/// The shards the player was on, the newest first, with the server's frame rate, the ping, the
/// packet loss and the traffic of each visit (lowest, average, highest). The one the player is on
/// has no `left_unix_ms`. Visits from before SC Monitor, found in the game's logs, have no statistics.
#[utoipa::path(get, path = "/session/shards", tag = "Session", params(ShardsQuery),
    responses((status = 200, body = [ShardVisit])))]
pub async fn shards(State(c): State<Ctx>, Query(q): Query<ShardsQuery>) -> Json<Vec<ShardVisit>> {
    Json(c.hub.shards.visits(q.limit.unwrap_or(100).min(1000)))
}

/// What the computer and the game use: processor, memory, graphics card; what the system or the
/// driver does not tell is `null`. Read every 2 seconds, and only while somebody asks: the first
/// answer after a pause is empty. Not among the streamed resources.
#[utoipa::path(get, path = "/system/usage", tag = "System",
    responses((status = 200, body = SystemUsage)))]
pub async fn usage(State(c): State<Ctx>) -> Json<SystemUsage> {
    Json(c.hub.pc.usage())
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ClipQuery {
    /// `female` (default) or `male`.
    #[serde(default)]
    #[param(inline)]
    voice: Voice,
    /// As the computer of an alien ship says it.
    #[serde(default)]
    alien: bool,
}

/// The recording SC Monitor says a message with (`speech.clip`), a 16-bit mono wav file: the player's
/// own, else the built-in one. With its `ETag` in `If-None-Match` it answers 304 while it is the
/// same. `speaking.clips` of `/vehicle/messages` changes when one of them may have.
#[utoipa::path(get, path = "/vehicle/messages/clips/{clip}", tag = "Vehicle",
    params(("clip" = String, Path, description = "Its name, e.g. `pull_up`"), ClipQuery),
    responses((status = 200, content_type = "audio/wav"), (status = 304),
        (status = 404, body = ApiError)))]
pub async fn clip(
    Path(clip): Path<String>,
    Query(q): Query<ClipQuery>,
    headers: HeaderMap,
) -> Result<Response, Fail> {
    let made = tokio::task::spawn_blocking(move || {
        let dirs = crate::settings::sound_dirs();
        let wav = sc_voice::offered(&dirs, &clip, q.voice, q.alien)?;
        Some((format!("\"{}\"", sc_voice::tag(&wav)), wav))
    });
    let (tag, wav) = made
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Fail::not_found("no such clip"))?;
    if headers.get(IF_NONE_MATCH).is_some_and(|h| *h == *tag) {
        return Ok((StatusCode::NOT_MODIFIED, [(ETAG, tag)]).into_response());
    }
    let kind = (CONTENT_TYPE, "audio/wav".to_string());
    Ok(([kind, (ETAG, tag)], wav).into_response())
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ModelQuery {
    /// Class name, e.g. `DRAK_Cutlass_Black`.
    class: Option<String>,
    /// Display name, for a class that is not known.
    name: Option<String>,
}

/// What SC Monitor knows of a vehicle's model: role, career, size, crew, dimensions and its views.
/// Of the vehicle the player sits in, or of the one asked for.
#[utoipa::path(get, path = "/vehicle/model", tag = "Vehicle", params(ModelQuery),
    responses((status = 200, body = VehicleModel), (status = 404, body = ApiError)))]
pub async fn model(
    State(c): State<Ctx>,
    Query(q): Query<ModelQuery>,
) -> Result<Json<VehicleModel>, Fail> {
    let (class, name) = if q.class.is_none() && q.name.is_none() {
        let v = View::new(&c.hub).vehicle().data;
        v.map(|v| (v.class_name, v.name)).unwrap_or_default()
    } else {
        (q.class.unwrap_or_default(), q.name.unwrap_or_default())
    };
    crate::ships::model(&class, &name)
        .map(Json)
        .ok_or_else(|| Fail::not_found("no such model"))
}

/// A view of a model: a grey WebP image on black, its brightness meant as opacity, to be drawn in
/// any color. With its `ETag` (the tag in `images` of `/vehicle/model`) in `If-None-Match` it
/// answers 304 while it is the same.
#[utoipa::path(get, path = "/vehicle/model/images/{id}/{view}", tag = "Vehicle",
    params(("id" = String, Path, description = "`id` of `/vehicle/model`"),
        ("view" = String, Path, description = "`top`, `side` or `front`")),
    responses((status = 200, content_type = "image/webp"), (status = 304),
        (status = 404, body = ApiError)))]
pub async fn picture(
    Path((id, view)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, Fail> {
    let file = crate::ships::picture(&id, &view).ok_or_else(|| Fail::not_found("no such image"))?;
    let tag = format!("\"{}\"", crate::ships::tag(file));
    if headers.get(IF_NONE_MATCH).is_some_and(|h| *h == *tag) {
        return Ok((StatusCode::NOT_MODIFIED, [(ETAG, tag)]).into_response());
    }
    let kind = (CONTENT_TYPE, "image/webp".to_string());
    Ok(([kind, (ETAG, tag)], file).into_response())
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct RawQuery {
    /// Dotted path into the sections, e.g. `vehicle.value.state.name`.
    path: Option<String>,
}

/// The game's sections as received (proto field names, enums as numbers), with their age.
#[utoipa::path(get, path = "/telemetry/raw", tag = "Raw", params(RawQuery),
    responses((status = 200, body = Object), (status = 404, body = ApiError)))]
pub async fn raw(
    State(c): State<Ctx>,
    Query(q): Query<RawQuery>,
) -> Result<Json<serde_json::Value>, Fail> {
    let all = c.hub.snapshot().raw_json();
    let Some(path) = q.path.filter(|p| !p.is_empty()) else {
        return Ok(Json(all));
    };
    let mut v = &all;
    for part in path.split('.') {
        v = match v {
            serde_json::Value::Array(a) => part.parse::<usize>().ok().and_then(|i| a.get(i)),
            other => other.get(part),
        }
        .ok_or_else(|| Fail::not_found(format!("nothing at {path}")))?;
    }
    Ok(Json(v.clone()))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ValuesQuery {
    /// Comma-separated `resource/field` paths, e.g.
    /// `vehicle/shields/level_ratio,player/vitals/health/ratio,wallet/balance_auec`.
    paths: String,
}

/// Several single values at once, as a flat `{path: value}` map (`null` when unavailable):
/// the simplest form for scripts (Lua, Stream Deck plugins).
#[utoipa::path(get, path = "/values", tag = "Streams", params(ValuesQuery),
    responses((status = 200, body = Object), (status = 403, body = ApiError)))]
pub async fn values(
    State(c): State<Ctx>,
    Extension(grant): Extension<Grant>,
    Query(q): Query<ValuesQuery>,
) -> Result<Json<serde_json::Map<String, serde_json::Value>>, Fail> {
    let paths: Vec<&str> = q
        .paths
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    for p in &paths {
        allowed_path(&grant, p)?;
    }
    let view = View::new(&c.hub);
    Ok(Json(
        paths
            .into_iter()
            .map(|p| {
                (
                    p.to_string(),
                    view.value(p).unwrap_or(serde_json::Value::Null),
                )
            })
            .collect(),
    ))
}

/// Whether `grant` may read `path`: a resource or a field in one (`vehicle/shields/level_ratio`).
pub(super) fn allowed_path(grant: &Grant, path: &str) -> Result<(), Fail> {
    let path = path.trim_matches('/');
    let resource = RESOURCES
        .iter()
        .filter(|r| path == **r || path.starts_with(&format!("{r}/")))
        .max_by_key(|r| r.len());
    match resource {
        Some(r) if !grant.allows_read(r) => Err(Fail::insufficient(read_scope(r))),
        _ => Ok(()),
    }
}
