//! The local REST API (`/api/v1`), its streams (SSE, WebSocket), the OpenAPI document, the
//! Swagger page and the dashboard. Loopback requests need no token; other addresses are only
//! served with "allow LAN" on and a matching Bearer token.

mod read;
mod stream;
mod web;
mod write;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use tower_http::cors::CorsLayer;
use utoipa::OpenApi;

use crate::error::Fail;
use crate::game::GameLink;
use crate::hub::Hub;

#[derive(Clone)]
pub struct Ctx {
    pub hub: Arc<Hub>,
    pub link: Arc<GameLink>,
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, axum::Json(self.body())).into_response()
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "ScMon API",
        description = "Star Citizen telemetry as resources: the player, the wallet, the \
            vehicle and its systems, weapons, the session.\n\n\
            Every GET answers `{data, meta}`; `meta.available=false` with `data: null` means \
            the game has no such entity right now (not in a ship, no telemetry).\n\n\
            **Streams.** Every resource also streams as Server-Sent Events at \
            `<resource>/stream` (e.g. `/api/v1/vehicle/flight/stream?rate_hz=10&changes_only=true`); \
            `/stream?resources=a,b` multiplexes several; `/ws` is a two-way WebSocket \
            (subscribe, get, patch, invoke).\n\n\
            **Changes:** PATCH/PUT the wanted state; ScMon sends only the game \
            actions that make a difference. With Game Telemetry Actions off, changes answer 501 \
            `actions_unsupported`.",
        version = env!("SCMON_VERSION"),
    ),
    servers((url = "/api/v1")),
    tags(
        (name = "System", description = "ScMon and the detected game client"),
        (name = "Session", description = "Game session, performance, network"),
        (name = "Player", description = "The player's character"),
        (name = "Wallet", description = "aUEC balance"),
        (name = "Contracts", description = "Tracked contract"),
        (name = "Vehicle", description = "The vehicle the player sits in"),
        (name = "Weapons", description = "Weapons and countermeasures"),
        (name = "Navigation", description = "Markers set through the API (heading)"),
        (name = "Events", description = "Game and derived events"),
        (name = "Actions", description = "Raw game actions (5.x)"),
        (name = "Streams", description = "SSE and WebSocket"),
        (name = "Raw", description = "The game's sections as received"),
    )
)]
struct ApiDoc;

pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = ApiDoc::openapi();
    doc.merge(read::ReadDoc::openapi());
    doc.merge(write::WriteDoc::openapi());
    doc.merge(stream::StreamDoc::openapi());
    doc
}

fn router(ctx: Ctx) -> Router {
    let api = Router::new()
        .merge(read::routes())
        .merge(write::routes())
        .merge(stream::routes());
    Router::new()
        .nest("/api/v1", api)
        .merge(web::routes())
        .layer(middleware::from_fn_with_state(ctx.clone(), guard))
        .layer(CorsLayer::permissive())
        .with_state(ctx)
}

/// Requests from this computer pass; others need LAN access on and the token, given as
/// `Authorization: Bearer <token>` or `?token=` (EventSource cannot set headers).
async fn guard(
    State(ctx): State<Ctx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    req: Request,
    next: Next,
) -> Response {
    let api = ctx.hub.settings().api;
    let given = token(&headers, &req);
    let token_ok = !api.token.is_empty() && given.as_deref() == Some(api.token.as_str());
    if addr.ip().is_loopback() {
        // Any web page the user opens can reach 127.0.0.1 (CORS is permissive, WebSockets
        // have no CORS, DNS rebinding changes the Host): changes, the WebSocket and the
        // settings only for this computer's own pages and programs, or with the token.
        if sensitive(&req) && !local_browser(&headers) && !token_ok {
            return Fail::new(
                403,
                "forbidden",
                "changes from other web sites need the Bearer token",
            )
            .into_response();
        }
        return next.run(req).await;
    }
    // The static pages hold no data; their scripts pass `?token=` on to the API.
    if is_page(req.uri().path()) {
        return next.run(req).await;
    }
    if api.allow_lan && token_ok {
        return next.run(req).await;
    }
    Fail::new(
        401,
        "forbidden",
        "a Bearer token is required from other computers",
    )
    .into_response()
}

/// `Authorization: Bearer <token>` or `?token=`.
fn token(headers: &HeaderMap, req: &Request) -> Option<String> {
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::to_string);
    // Decoded, so a token with reserved characters works when the page URL-encodes it.
    let query =
        axum::extract::Query::<std::collections::HashMap<String, String>>::try_from_uri(req.uri())
            .ok()
            .and_then(|q| q.0.get("token").cloned());
    bearer.or(query)
}

/// Requests that change something or reveal the settings (and the token).
fn sensitive(req: &Request) -> bool {
    let path = req.uri().path();
    !matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
    ) || path.ends_with("/ws")
        || path.ends_with("/system/config")
}

fn loopback_host(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    name.eq_ignore_ascii_case("localhost") || name == "127.0.0.1" || name == "::1"
}

/// No browser origin, or this computer's own pages, reached by a loopback name.
fn local_browser(headers: &HeaderMap) -> bool {
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    let origin_ok = header("origin").is_none_or(|o| {
        o.strip_prefix("http://")
            .or_else(|| o.strip_prefix("https://"))
            .is_some_and(loopback_host)
    });
    let host_ok = header("host").is_none_or(loopback_host);
    origin_ok && host_ok
}

fn is_page(path: &str) -> bool {
    matches!(path, "/" | "/docs" | "/docs/" | "/openapi.json")
        || path.starts_with("/assets/")
        || path.starts_with("/swagger-ui")
}

/// Serves for the life of the app; restarts when the API settings change.
pub async fn run(ctx: Ctx) {
    let mut settings = ctx.hub.settings.subscribe();
    loop {
        let api = settings.borrow_and_update().api.clone();
        let ip = if api.allow_lan && !api.token.is_empty() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        };
        let addr = SocketAddr::new(ip, api.port);
        match tokio::net::TcpListener::bind(addr).await {
            Ok(listener) => {
                log::info!("API on http://{addr}");
                *ctx.hub
                    .local_error
                    .write()
                    .unwrap_or_else(|e| e.into_inner()) = None;
                let mut watch = settings.clone();
                let stop = async move {
                    loop {
                        if watch.changed().await.is_err() {
                            return;
                        }
                        if watch.borrow_and_update().api != api {
                            return;
                        }
                    }
                };
                let served = axum::serve(
                    listener,
                    router(ctx.clone()).into_make_service_with_connect_info::<SocketAddr>(),
                )
                .with_graceful_shutdown(stop)
                .await;
                if let Err(e) = served {
                    log::error!("API server: {e}");
                }
                log::info!("API settings changed, restarting the server");
            }
            Err(e) => {
                let msg = format!("API port {} unavailable: {e}", api.port);
                log::error!("{msg}");
                *ctx.hub
                    .local_error
                    .write()
                    .unwrap_or_else(|e| e.into_inner()) = Some(msg);
                // Retry, or sooner when the settings change.
                let _ = tokio::time::timeout(Duration::from_secs(5), settings.changed()).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openapi_lists_resources() {
        let doc = openapi();
        let json = serde_json::to_value(&doc).unwrap();
        let paths = json["paths"].as_object().unwrap();
        for p in [
            "/player/vitals",
            "/vehicle/lights",
            "/wallet",
            "/stream",
            "/ws",
            "/actions",
        ] {
            assert!(paths.contains_key(p), "missing {p}");
        }
        assert!(json["components"]["schemas"].as_object().unwrap().len() > 20);
    }

    #[test]
    fn browser_origins() {
        let h = |pairs: &[(&'static str, &'static str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in pairs {
                m.insert(*k, v.parse().unwrap());
            }
            m
        };
        assert!(local_browser(&h(&[])));
        assert!(local_browser(&h(&[
            ("host", "127.0.0.1:8740"),
            ("origin", "http://127.0.0.1:8740")
        ])));
        assert!(local_browser(&h(&[("host", "localhost:8740")])));
        assert!(local_browser(&h(&[("host", "[::1]:8740")])));
        assert!(!local_browser(&h(&[
            ("host", "127.0.0.1:8740"),
            ("origin", "https://evil.example")
        ])));
        assert!(!local_browser(&h(&[("host", "evil.example:8740")])));
    }
}
