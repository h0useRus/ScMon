//! Changes (game 5.x): resource states, commands, raw actions; ScMon's own settings.

use std::net::SocketAddr;

use axum::Json;
use axum::Router;
use axum::extract::{ConnectInfo, Extension, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use scmon_model::*;
use serde_json::Value;
use utoipa::OpenApi;

use super::Ctx;
use crate::access::Grant;
use crate::commands;
use crate::error::Fail;
use crate::game;

type Changed = Result<(StatusCode, Json<CommandResult>), Fail>;

async fn change(c: &Ctx, resource: &str, body: Value) -> Changed {
    let r = commands::patch(&c.hub, &c.link, resource, body).await?;
    Ok((StatusCode::ACCEPTED, Json(r)))
}

/// PATCH (and PUT, same meaning) of one writable resource.
macro_rules! writes {
    ($( $name:ident: $path:literal, $tag:literal, $body:ty, $desc:literal; )*) => {
        $(
            #[utoipa::path(patch, path = $path, tag = $tag, description = $desc,
                request_body = $body,
                responses(
                    (status = 202, description = "Actions sent", body = CommandResult),
                    (status = 400, body = ApiError), (status = 409, description = "`confirm_required`", body = ApiError),
                    (status = 501, description = "`actions_unsupported` (game actions off)", body = ApiError),
                    (status = 503, description = "`game_unavailable`", body = ApiError)))]
            pub async fn $name(State(c): State<Ctx>, Json(body): Json<Value>) -> Changed {
                change(&c, $path, body).await
            }
        )*

        #[derive(OpenApi)]
        #[openapi(paths($($name,)* quantum_engage, radar_ping, flashlight_toggle, eject,
            emergency_exit, actions, vehicle_actions, player_actions, invoke, get_config,
            put_config, patch_forwarding, put_heading_marker, delete_heading_marker))]
        pub struct WriteDoc;

        pub fn routes() -> Router<Ctx> {
            Router::new()
                $( .route($path, patch($name).put($name)) )*
                .route("/vehicle/quantum/engage", post(quantum_engage))
                .route("/vehicle/radar/ping", post(radar_ping))
                .route("/player/flashlight/toggle", post(flashlight_toggle))
                .route("/vehicle/emergency/eject", post(eject))
                .route("/vehicle/emergency/exit", post(emergency_exit))
                .route("/actions", get(actions))
                .route("/vehicle/actions", get(vehicle_actions))
                .route("/player/actions", get(player_actions))
                .route("/actions/{name}/invocations", post(invoke))
                .route("/vehicle/actions/{name}", post(invoke))
                .route("/player/actions/{name}", post(invoke))
                .route("/system/config", get(get_config).put(put_config))
                .route("/system/forwarding", patch(patch_forwarding))
                .route(
                    "/navigation/heading-marker",
                    put(put_heading_marker).delete(delete_heading_marker),
                )
        }
    };
}

writes! {
    patch_lights: "/vehicle/lights", "Vehicle", LightsPatch, "`{\"on\": true}`: lights on (v_lights_on / v_lights_off).";
    patch_landing_gear: "/vehicle/landing-gear", "Vehicle", LandingGearPatch,
        "`{\"gear\": true}` deploys, `false` retracts; `vtol` likewise.";
    patch_assists: "/vehicle/flight/assists", "Vehicle", AssistsPatch,
        "Wanted assist states: coupled, g_safe, proximity_assist (explicit on/off), esp (toggle, only when its state is known).";
    patch_power: "/vehicle/power", "Vehicle", PowerPatch,
        "Power per subsystem. Turning the power plant off needs `\"confirm\": true`.";
    patch_doors: "/vehicle/doors", "Vehicle", DoorsPatch,
        "All doors open/closed, locked/unlocked. Opening or unlocking needs `\"confirm\": true`.";
    patch_master_mode: "/vehicle/master-mode", "Vehicle", MasterModePatch, "`{\"mode\": \"nav\"}` or `\"scm\"`.";
    patch_hud: "/vehicle/hud", "Vehicle", HudPatch, "Night vision; advanced HUD of the current master mode.";
}

async fn run_command(c: &Ctx, path: &str, req: Option<InvokeRequest>) -> Changed {
    let req = req.unwrap_or_default();
    let step = commands::command(path).ok_or_else(|| Fail::not_found(path.to_string()))?;
    let requested = serde_json::json!({ "command": path, "hold_ms": req.hold_ms });
    let r = commands::run(
        &c.hub,
        &c.link,
        requested,
        vec![step],
        req.confirm,
        req.hold_ms,
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(r)))
}

macro_rules! commands {
    ($( $name:ident: $path:literal, $tag:literal, $desc:literal; )*) => {
        $(
            #[utoipa::path(post, path = $path, tag = $tag, description = $desc,
                request_body(content = Option<InvokeRequest>),
                responses((status = 202, body = CommandResult), (status = 409, body = ApiError),
                    (status = 501, body = ApiError)))]
            pub async fn $name(State(c): State<Ctx>, body: Option<Json<InvokeRequest>>) -> Changed {
                run_command(&c, $path, body.map(|b| b.0)).await
            }
        )*
    };
}

commands! {
    quantum_engage: "/vehicle/quantum/engage", "Vehicle", "Engage / disengage the quantum drive (v_toggle_qdrive_engagement).";
    radar_ping: "/vehicle/radar/ping", "Vehicle", "Radar ping; `hold_ms` holds it (v_invoke_ping).";
    flashlight_toggle: "/player/flashlight/toggle", "Player", "Toggle the flashlight (the game reports no flashlight state).";
    eject: "/vehicle/emergency/eject", "Vehicle", "Eject. Needs `\"confirm\": true`.";
    emergency_exit: "/vehicle/emergency/exit", "Vehicle", "Emergency exit from the seat. Needs `\"confirm\": true`.";
}

/// Every action the game can trigger (5.x; cached for a minute).
#[utoipa::path(get, path = "/actions", tag = "Actions",
    responses((status = 200, body = [GameAction]), (status = 501, body = ApiError), (status = 503, body = ApiError)))]
pub async fn actions(State(c): State<Ctx>) -> Result<Json<Vec<GameAction>>, Fail> {
    Ok(Json(game::catalog(&c.hub, &c.link).await?))
}

async fn filtered(c: &Ctx, keep: fn(&str) -> bool) -> Result<Json<Vec<GameAction>>, Fail> {
    let all = game::catalog(&c.hub, &c.link).await?;
    Ok(Json(
        all.into_iter().filter(|a| keep(&a.category)).collect(),
    ))
}

/// Ship actions from the catalog (spaceship_*, seat_general, lights_controller).
#[utoipa::path(get, path = "/vehicle/actions", tag = "Vehicle",
    responses((status = 200, body = [GameAction]), (status = 501, body = ApiError)))]
pub async fn vehicle_actions(State(c): State<Ctx>) -> Result<Json<Vec<GameAction>>, Fail> {
    filtered(&c, |cat| {
        cat.starts_with("spaceship") || cat == "seat_general" || cat == "lights_controller"
    })
    .await
}

/// Character actions and emotes from the catalog (player, player_emotes).
#[utoipa::path(get, path = "/player/actions", tag = "Player",
    responses((status = 200, body = [GameAction]), (status = 501, body = ApiError)))]
pub async fn player_actions(State(c): State<Ctx>) -> Result<Json<Vec<GameAction>>, Fail> {
    filtered(&c, |cat| cat.starts_with("player")).await
}

/// Triggers one game action, as if its key were pressed. Also served at
/// `/vehicle/actions/{name}` and `/player/actions/{name}`.
#[utoipa::path(post, path = "/actions/{name}/invocations", tag = "Actions",
    params(("name" = String, Path, description = "Action name, e.g. v_lights")),
    request_body(content = Option<InvokeRequest>),
    responses((status = 202, body = CommandResult), (status = 400, body = ApiError),
        (status = 409, body = ApiError), (status = 501, body = ApiError)))]
pub async fn invoke(
    State(c): State<Ctx>,
    Extension(grant): Extension<Grant>,
    Path(name): Path<String>,
    body: Option<Json<InvokeRequest>>,
) -> Changed {
    if !c.hub.writable() {
        return Err(Fail::unsupported());
    }
    check_action(&c, &grant, &name).await?;
    let req = body.map(|b| b.0).unwrap_or_default();
    let outcome = game::trigger(&c.hub, &c.link, &name, req.hold_ms, req.confirm).await?;
    let ok = outcome.status == ActionStatus::Ok;
    Ok((
        StatusCode::ACCEPTED,
        Json(CommandResult {
            requested: serde_json::json!({ "action": name, "hold_ms": req.hold_ms }),
            sent: vec![outcome],
            ok,
        }),
    ))
}

/// Whether `grant` may trigger the game action `name`: its scope follows its catalog
/// category; one the catalog does not list needs every right.
pub(super) async fn check_action(c: &Ctx, grant: &Grant, name: &str) -> Result<(), Fail> {
    let category = game::catalog(&c.hub, &c.link)
        .await
        .ok()
        .and_then(|all| all.into_iter().find(|a| a.name == name))
        .map(|a| a.category);
    let scope = action_scope(name, category.as_deref());
    if grant.allows(scope) {
        Ok(())
    } else {
        Err(Fail::insufficient(scope))
    }
}

/// Shown instead of a secret by `GET /system/config`; sent back, it keeps the secret as is.
pub const HIDDEN: &str = "********";

/// The settings without their secrets: the game passphrase, the tokens SC Monitor sends or takes,
/// the salt of the token key.
fn redacted(mut s: Settings) -> Settings {
    for secret in [
        &mut s.game.passphrase,
        &mut s.api.token,
        &mut s.forwarding.token,
        &mut s.access.salt,
    ] {
        if !secret.is_empty() {
            *secret = HIDDEN.to_string();
        }
    }
    s
}

/// Puts the secrets back where a document sent [`HIDDEN`].
fn unredacted(mut next: Settings, current: &Settings) -> Settings {
    let keep = |v: &mut String, old: &str| {
        if v == HIDDEN {
            *v = old.to_string();
        }
    };
    keep(&mut next.game.passphrase, &current.game.passphrase);
    keep(&mut next.api.token, &current.api.token);
    keep(&mut next.forwarding.token, &current.forwarding.token);
    keep(&mut next.access.salt, &current.access.salt);
    next
}

fn local_only(addr: &SocketAddr) -> Result<(), Fail> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(Fail::new(
            403,
            "forbidden",
            "settings are only available from this computer",
        ))
    }
}

/// SC Monitor's settings (only from this computer), the secrets shown as `********`.
#[utoipa::path(get, path = "/system/config", tag = "System",
    responses((status = 200, body = Settings), (status = 403, body = ApiError)))]
pub async fn get_config(
    State(c): State<Ctx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Result<Json<Settings>, Fail> {
    local_only(&addr)?;
    Ok(Json(redacted(c.hub.settings())))
}

/// Replaces SC Monitor's settings (only from this computer); missing fields take defaults. Also
/// takes a partial document like `{"game": {"channel": "ptu"}}`, merged into the current one.
/// A secret sent as `********` stays as it is; tokens and access are changed only in SC Monitor's
/// window.
#[utoipa::path(put, path = "/system/config", tag = "System", request_body = Settings,
    responses((status = 200, body = Settings), (status = 400, body = ApiError), (status = 403, body = ApiError)))]
pub async fn put_config(
    State(c): State<Ctx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<Value>,
) -> Result<Json<Settings>, Fail> {
    local_only(&addr)?;
    let saved = c.hub.settings();
    let mut current = serde_json::to_value(&saved).unwrap_or_default();
    merge(&mut current, body);
    let next: Settings =
        serde_json::from_value(current).map_err(|e| Fail::bad_request(e.to_string()))?;
    let next = unredacted(next, &saved);
    crate::apply_settings(&c.hub, next).map_err(Fail::bad_request)?;
    Ok(Json(redacted(c.hub.settings())))
}

/// JSON merge patch (RFC 7386).
fn merge(target: &mut Value, patch: Value) {
    match patch {
        Value::Object(p) => {
            if !target.is_object() {
                *target = Value::Object(Default::default());
            }
            let t = target.as_object_mut().expect("object");
            for (k, v) in p {
                if v.is_null() {
                    t.remove(&k);
                } else {
                    merge(t.entry(k).or_insert(Value::Null), v);
                }
            }
        }
        other => *target = other,
    }
}

/// Turns forwarding or OSC on and off.
#[utoipa::path(patch, path = "/system/forwarding", tag = "System", request_body = ForwardingPatch,
    responses((status = 200, body = Settings), (status = 403, body = ApiError)))]
pub async fn patch_forwarding(
    State(c): State<Ctx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(p): Json<ForwardingPatch>,
) -> Result<Json<Settings>, Fail> {
    local_only(&addr)?;
    let mut s = c.hub.settings();
    if let Some(on) = p.enabled {
        s.forwarding.enabled = on;
    }
    if let Some(on) = p.osc_enabled {
        s.osc.enabled = on;
    }
    crate::apply_settings(&c.hub, s).map_err(Fail::bad_request)?;
    Ok(Json(redacted(c.hub.settings())))
}

/// Sets the heading marker; streams send it to every dashboard.
#[utoipa::path(put, path = "/navigation/heading-marker", tag = "Navigation",
    description = "`{\"heading_deg\": 245, \"label\": \"Outpost\"}`: show a marker at this heading (degrees on the game's compass, modulo 360; label at most 40 characters). Replaces the one set before.",
    request_body = HeadingMarker,
    responses((status = 200, body = Envelope<HeadingMarker>), (status = 400, body = ApiError)))]
pub async fn put_heading_marker(
    State(c): State<Ctx>,
    Json(m): Json<HeadingMarker>,
) -> Result<Json<Envelope<HeadingMarker>>, Fail> {
    let m = m
        .normalized()
        .ok_or_else(|| Fail::bad_request("heading_deg must be a number".to_string()))?;
    *c.hub
        .heading_marker
        .write()
        .unwrap_or_else(|e| e.into_inner()) = Some((m, crate::now_ms()));
    Ok(Json(crate::resources::View::new(&c.hub).heading_marker()))
}

/// Clears the heading marker.
#[utoipa::path(delete, path = "/navigation/heading-marker", tag = "Navigation",
    responses((status = 204, description = "Cleared (also when none was set)")))]
pub async fn delete_heading_marker(State(c): State<Ctx>) -> StatusCode {
    *c.hub
        .heading_marker
        .write()
        .unwrap_or_else(|e| e.into_inner()) = None;
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_stay_home() {
        let mut s = Settings::default();
        s.game.passphrase = "words of the game".into();
        s.forwarding.token = "site-secret".into();
        s.access.salt = "salt-secret".into();
        let shown = redacted(s.clone());
        let text = serde_json::to_string(&shown).unwrap();
        assert!(
            !text.contains("words")
                && !text.contains("site-secret")
                && !text.contains("salt-secret")
        );
        assert_eq!(shown.api.token, "");
        assert_eq!(unredacted(shown, &s), s);
    }

    #[test]
    fn merge_patch() {
        let mut a =
            serde_json::json!({"game": {"channel": "auto", "ports": [1]}, "api": {"port": 1}});
        merge(&mut a, serde_json::json!({"game": {"channel": "ptu"}}));
        assert_eq!(a["game"]["channel"], "ptu");
        assert_eq!(a["game"]["ports"][0], 1);
        assert_eq!(a["api"]["port"], 1);
    }
}
