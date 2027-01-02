//! The player's screens ([`crate::screens`]).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use scmon_model::*;
use serde::Deserialize;
use utoipa::OpenApi;

use super::Ctx;
use crate::error::Fail;
use crate::screens::Refused;

#[derive(OpenApi)]
#[openapi(paths(list, states, one, put, delete, open, close, for_device))]
pub struct ScreensDoc;

pub fn routes() -> Router<Ctx> {
    Router::new()
        .route("/screens", get(list))
        .route("/screens/{file}", get(one).put(put).delete(delete))
        .route("/screens/{file}/open", post(open))
        .route("/screens/{file}/close", post(close))
        .route("/game-states", get(states))
        .route("/dashboards/{id}/screen", get(for_device))
}

impl From<Refused> for Fail {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Unknown => Fail::not_found("no such screen"),
            Refused::BuiltIn => Fail::new(409, "built_in", "the screen comes with SC Monitor"),
            Refused::Changed => Fail::new(
                409,
                "changed",
                "the screen is there already, or was changed meanwhile",
            ),
            Refused::DeviceTaken(file) => {
                let why = format!("the screen {file:?} is for the same device");
                Fail::new(409, "device_taken", why)
            }
            Refused::Invalid(why) => Fail::bad_request(why),
            Refused::Failed(why) => Fail::new(500, "failed", why),
        }
    }
}

/// The player's screens, and those that come with SC Monitor (`built_in`): for a phone, for a
/// tablet, and one with the telemetry while the player has none for the computer. One that cannot be
/// read has an `error`.
#[utoipa::path(get, path = "/screens", tag = "Screens",
    responses((status = 200, body = [ScreenEntry])))]
pub async fn list(State(c): State<Ctx>) -> Json<Vec<ScreenEntry>> {
    Json(c.hub.screens.list())
}

/// The states of the game a layout can be for (`activate`), by what they are about. Those that hold
/// now are in `/system/screens`. Other names may come with later versions.
#[utoipa::path(get, path = "/game-states", tag = "Screens",
    responses((status = 200, body = [GameStateGroup])))]
pub async fn states() -> Json<Vec<GameStateGroup>> {
    Json(GameStateGroup::all())
}

fn by_hand(c: &Ctx, file: &str, open: bool) -> Result<StatusCode, Fail> {
    let source = c.hub.stage.by_hand(file, open).ok_or(Refused::Unknown)?;
    // Somebody has to show a window.
    let window = open && source != ScreenSource::Tab;
    if window && !cfg!(test) && !c.hub.dashboards.copilot_here(crate::now_ms()) {
        crate::tray::start_copilot(&["--screens"]);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Opens a screen of this computer now, until its `close_at`. SC Co-Pilot is started for one in a
/// window of its own; a tab is there when its main window is.
#[utoipa::path(post, path = "/screens/{file}/open", tag = "Screens",
    params(("file" = String, Path, description = "As in `/screens`")),
    responses((status = 204), (status = 404, body = ApiError)))]
pub async fn open(State(c): State<Ctx>, Path(file): Path<String>) -> Result<StatusCode, Fail> {
    by_hand(&c, &file, true)
}

/// Closes a screen: it stays closed until its next `run_at`.
#[utoipa::path(post, path = "/screens/{file}/close", tag = "Screens",
    params(("file" = String, Path, description = "As in `/screens`")),
    responses((status = 204), (status = 404, body = ApiError)))]
pub async fn close(State(c): State<Ctx>, Path(file): Path<String>) -> Result<StatusCode, Fail> {
    by_hand(&c, &file, false)
}

/// One screen.
#[utoipa::path(get, path = "/screens/{file}", tag = "Screens",
    params(("file" = String, Path, description = "The file's name without `.xml`")),
    responses((status = 200, body = ScreenEntry), (status = 404, body = ApiError)))]
pub async fn one(
    State(c): State<Ctx>,
    Path(file): Path<String>,
) -> Result<Json<ScreenEntry>, Fail> {
    let found = c.hub.screens.get(&file);
    Ok(Json(found.ok_or(Refused::Unknown)?))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PutQuery {
    /// The `revision` the change was made from: refused when the file is another one by now.
    /// `new`: refused when there is one of this name. Without it the file is overwritten.
    revision: Option<String>,
}

/// Saves a screen under this name.
#[utoipa::path(put, path = "/screens/{file}", tag = "Screens", request_body = ScreenProfile,
    params(("file" = String, Path, description = "The file's name without `.xml`"), PutQuery),
    responses((status = 200, body = ScreenEntry), (status = 400, body = ApiError),
        (status = 409, description = "`changed`, `built_in`, `device_taken`", body = ApiError)))]
pub async fn put(
    State(c): State<Ctx>,
    Path(file): Path<String>,
    Query(q): Query<PutQuery>,
    Json(body): Json<ScreenProfile>,
) -> Result<Json<ScreenEntry>, Fail> {
    let saved = c.hub.screens.put(&file, &body, q.revision.as_deref())?;
    Ok(Json(saved))
}

/// Removes a screen's file.
#[utoipa::path(delete, path = "/screens/{file}", tag = "Screens",
    params(("file" = String, Path, description = "The file's name without `.xml`")),
    responses((status = 204), (status = 404, body = ApiError),
        (status = 409, description = "`built_in`", body = ApiError)))]
pub async fn delete(State(c): State<Ctx>, Path(file): Path<String>) -> Result<StatusCode, Fail> {
    c.hub.screens.delete(&file)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The screen a phone or tablet shows: the player's for just this device, else the one that comes
/// with SC Monitor for its kind.
#[utoipa::path(get, path = "/dashboards/{id}/screen", tag = "Dashboards",
    params(("id" = String, Path, description = "The dashboard")),
    responses((status = 200, body = ScreenEntry), (status = 404, body = ApiError)))]
pub async fn for_device(
    State(c): State<Ctx>,
    Path(id): Path<String>,
) -> Result<Json<ScreenEntry>, Fail> {
    let kind = c.hub.dashboards.kind(&id);
    let found = kind.and_then(|k| c.hub.screens.for_device(&id, k));
    found
        .map(Json)
        .ok_or_else(|| Fail::not_found("no such dashboard, or no screen for it"))
}
