//! The dashboards and the layouts sent to them ([`crate::dashboards`]).

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::routing::{get, put};
use axum::{Json, Router};
use scmon_model::*;
use utoipa::OpenApi;

use super::Ctx;
use crate::dashboards::Refused;
use crate::error::Fail;

#[derive(OpenApi)]
#[openapi(paths(list, events, hello, layout, send, take_back))]
pub struct DashboardsDoc;

pub fn routes() -> Router<Ctx> {
    Router::new()
        .route("/dashboards", get(list))
        .route("/dashboards/events", get(events))
        .route("/dashboards/{id}", put(hello))
        .route(
            "/dashboards/{id}/layout",
            get(layout).put(send).delete(take_back),
        )
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn unknown() -> Fail {
    Fail::new(404, "not_found", "no such dashboard, or no layout for it")
}

impl From<Refused> for Fail {
    fn from(r: Refused) -> Self {
        match r {
            Refused::Unknown => unknown(),
            Refused::OtherApp => Fail::new(
                409,
                "other_app",
                "the dashboard is of another app than the layout",
            ),
            Refused::Invalid(why) => Fail::bad_request(why),
        }
    }
}

/// The dashboards SC Monitor knows (phones, tablets, other programs and pages that said hello), the
/// ones there now first.
#[utoipa::path(get, path = "/dashboards", tag = "Dashboards",
    responses((status = 200, body = [Dashboard])))]
pub async fn list(State(c): State<Ctx>) -> Json<Vec<Dashboard>> {
    Json(c.hub.dashboards.list(now()))
}

/// The events a dashboard can choose its screen by. SC Monitor sends each by its name to every
/// dashboard connected (`/events/stream`, `/stream?events=true`, `/ws`); the dashboard shows what
/// its layout has for that name. Other names may come with later versions.
#[utoipa::path(get, path = "/dashboards/events", tag = "Dashboards",
    responses((status = 200, body = [DashboardEvent])))]
pub async fn events() -> Json<Vec<DashboardEvent>> {
    Json(DashboardEvent::all())
}

/// A dashboard says that it is there, about every 4 seconds. When `revision` in the answer is
/// another one than that of the layout it shows, it gets the new one from `layout` (0: it shows its
/// own). Any program can take part: `app` names the form of its layouts.
#[utoipa::path(put, path = "/dashboards/{id}", tag = "Dashboards", request_body = DashboardHello,
    params(("id" = String, Path, description = "Made once by the dashboard itself: 1 to 64 letters, digits, `-`, `_`")),
    responses((status = 200, body = Dashboard), (status = 400, body = ApiError)))]
pub async fn hello(
    State(c): State<Ctx>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    Path(id): Path<String>,
    Json(body): Json<DashboardHello>,
) -> Result<Json<Dashboard>, Fail> {
    let known = c.hub.dashboards.hello(&id, body, now())?;
    c.hub.dashboards.is_here(&id, from.ip().is_loopback());
    Ok(Json(known))
}

/// The layout sent to a dashboard.
#[utoipa::path(get, path = "/dashboards/{id}/layout", tag = "Dashboards",
    params(("id" = String, Path, description = "The dashboard")),
    responses((status = 200, body = DashboardLayout), (status = 404, body = ApiError)))]
pub async fn layout(
    State(c): State<Ctx>,
    Path(id): Path<String>,
) -> Result<Json<DashboardLayout>, Fail> {
    c.hub.dashboards.layout(&id).map(Json).ok_or_else(unknown)
}

/// Sends a layout to a dashboard, which shows it within a few seconds, or when it is next there.
/// `layout` is any JSON object up to 256 KB in the form of the dashboard's `app`; SC Monitor only
/// keeps it.
#[utoipa::path(put, path = "/dashboards/{id}/layout", tag = "Dashboards", request_body = DashboardLayout,
    params(("id" = String, Path, description = "The dashboard")),
    responses((status = 200, body = Dashboard), (status = 400, body = ApiError),
        (status = 404, body = ApiError),
        (status = 409, description = "`other_app`", body = ApiError)))]
pub async fn send(
    State(c): State<Ctx>,
    Path(id): Path<String>,
    Json(body): Json<DashboardLayout>,
) -> Result<Json<Dashboard>, Fail> {
    Ok(Json(c.hub.dashboards.send(&id, Some(body), now())?))
}

/// The dashboard shows its own layout again.
#[utoipa::path(delete, path = "/dashboards/{id}/layout", tag = "Dashboards",
    params(("id" = String, Path, description = "The dashboard")),
    responses((status = 200, body = Dashboard), (status = 404, body = ApiError)))]
pub async fn take_back(
    State(c): State<Ctx>,
    Path(id): Path<String>,
) -> Result<Json<Dashboard>, Fail> {
    Ok(Json(c.hub.dashboards.send(&id, None, now())?))
}
