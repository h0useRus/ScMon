//! The local REST API (`/api/v1`), its streams (SSE, WebSocket), the OpenAPI document, the
//! Swagger page and the dashboard, and the OAuth endpoints. Every request is checked against
//! the scopes of its access token, or without one on this computer the local access level;
//! other addresses are only served with "allow LAN" on and a token.

mod dashboards;
mod oauth;
mod read;
mod screens;
mod stream;
mod web;
mod write;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::connect_info::Connected;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::serve::IncomingStream;
use tower_http::cors::CorsLayer;
use utoipa::OpenApi;

use scmon_model::{CONFIG, Level, LocalAccess, is_resource, read_scope, write_scope};

use crate::access::Grant;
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
        title = "SC Monitor API",
        description = "Star Citizen telemetry as resources: the player, the wallet, the \
            vehicle and its systems, weapons, the session.\n\n\
            Every GET answers `{data, meta}`; `meta.available=false` with `data: null` means \
            the game has no such entity right now (not in a ship, no telemetry).\n\n\
            **Streams.** Every resource also streams as Server-Sent Events at \
            `<resource>/stream` (e.g. `/api/v1/vehicle/flight/stream?rate_hz=10&changes_only=true`); \
            `/stream?resources=a,b` multiplexes several; `/ws` is a two-way WebSocket \
            (subscribe, get, patch, invoke).\n\n\
            **Changes:** PATCH/PUT the wanted state; SC Monitor sends only the game \
            actions that make a difference. With Game Telemetry Actions off, changes answer 501 \
            `actions_unsupported`.\n\n\
            **Access:** send `Authorization: Bearer <token>`; without one, this computer gets the \
            level set in SC Monitor (everything, read only or nothing) and other computers nothing. A \
            token lacking a scope answers 403 `insufficient_scope`. Programs get a token by OAuth \
            2.0 (code + PKCE): `/oauth/authorize`, `/oauth/token`, \
            `/.well-known/oauth-authorization-server`.",
        version = env!("SCMON_VERSION"),
    ),
    servers((url = "/api/v1")),
    tags(
        (name = "System", description = "SC Monitor and the detected game client"),
        (name = "Session", description = "Game session, performance, network"),
        (name = "Player", description = "The player's character"),
        (name = "Wallet", description = "aUEC balance"),
        (name = "Contracts", description = "Tracked contract"),
        (name = "Vehicle", description = "The vehicle the player sits in"),
        (name = "Weapons", description = "Weapons and countermeasures"),
        (name = "Navigation", description = "Markers set through the API (heading)"),
        (name = "Events", description = "Game and derived events"),
        (name = "Actions", description = "Raw game actions (5.x)"),
        (name = "Dashboards", description = "Phones, tablets and other programs that show the data"),
        (name = "Screens", description = "The player's screens: files with the layouts they show"),
        (name = "Streams", description = "SSE and WebSocket"),
        (name = "Raw", description = "The game's sections as received"),
    )
)]
struct ApiDoc;

pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = ApiDoc::openapi();
    doc.merge(read::ReadDoc::openapi());
    doc.merge(write::WriteDoc::openapi());
    doc.merge(dashboards::DashboardsDoc::openapi());
    doc.merge(screens::ScreensDoc::openapi());
    doc.merge(stream::StreamDoc::openapi());
    doc
}

fn router(ctx: Ctx) -> Router {
    let api = Router::new()
        .merge(read::routes())
        .merge(write::routes())
        .merge(dashboards::routes())
        .merge(screens::routes())
        .merge(stream::routes());
    Router::new()
        .nest("/api/v1", api)
        .merge(web::routes())
        .merge(oauth::routes())
        .layer(middleware::from_fn_with_state(ctx.clone(), guard))
        .layer(CorsLayer::permissive())
        .with_state(ctx)
}

/// Both ends of a connection.
#[derive(Clone, Copy)]
struct Ends {
    peer: SocketAddr,
    local: Option<SocketAddr>,
}

impl Connected<IncomingStream<'_, tokio::net::TcpListener>> for Ends {
    fn connect_info(s: IncomingStream<'_, tokio::net::TcpListener>) -> Self {
        Self {
            peer: *s.remote_addr(),
            local: s.io().local_addr().ok(),
        }
    }
}

/// The address the program reached SC Monitor at.
#[derive(Clone, Copy)]
struct LocalAddr(SocketAddr);

/// Hands the handlers the ends of the connection: `ConnectInfo<SocketAddr>` (the program's) and
/// [`LocalAddr`].
async fn ends(ConnectInfo(e): ConnectInfo<Ends>, mut req: Request, next: Next) -> Response {
    req.extensions_mut().insert(ConnectInfo(e.peer));
    if let Some(local) = e.local {
        req.extensions_mut().insert(LocalAddr(local));
    }
    next.run(req).await
}

/// Who is asking, and what it may do: an access token's scopes, the fixed LAN token (every
/// right), or without a token on this computer the local access level. Requests from other
/// computers always need a token. The scope a route needs is checked here when the path
/// names it; streams, `/values`, the WebSocket and game actions check theirs on the way
/// (the [`Grant`] goes along as a request extension).
async fn guard(
    State(ctx): State<Ctx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    mut req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    // The static pages hold no data (their scripts pass `?token=` on to the API); the OAuth
    // endpoints are how a program gets its token.
    if is_page(&path) || path.starts_with("/oauth/") || path.starts_with("/.well-known/") {
        return next.run(req).await;
    }
    let settings = ctx.hub.settings();
    let local = addr.ip().is_loopback();
    if !local && !settings.api.allow_lan {
        return refused(401, "unauthorized", "LAN access is off");
    }
    let given = token(&headers, &req);
    let legacy = &settings.api.token;
    let grant = match &given {
        Some(t) if !legacy.is_empty() && t == legacy => Grant::level(Level::Full),
        Some(t) => match ctx.hub.access.verify(&ctx.hub, t) {
            Ok(g) => g,
            Err(why) => return refused(401, "invalid_token", why.message()),
        },
        None if local => match settings.access.local {
            LocalAccess::Full => Grant::level(Level::Full),
            LocalAccess::Read => Grant::level(Level::Read),
            LocalAccess::None => {
                return refused(401, "unauthorized", "SC Monitor wants an access token");
            }
        },
        None => {
            return refused(
                401,
                "unauthorized",
                "an access token is required from other computers",
            );
        }
    };
    // Any web page the user opens can reach 127.0.0.1 (CORS is permissive, WebSockets have
    // no CORS, DNS rebinding changes the Host): without a token, changes, the WebSocket and
    // the settings only for this computer's own pages and programs.
    if given.is_none() && sensitive(&req) && !local_browser(&headers) {
        return Fail::new(
            403,
            "forbidden",
            "changes from other web sites need an access token",
        )
        .into_response();
    }
    if let Some(scope) = needed(req.method(), &path)
        && !grant.allows(scope)
    {
        return Fail::insufficient(scope).into_response();
    }
    req.extensions_mut().insert(grant);
    next.run(req).await
}

fn refused(status: u16, code: &'static str, message: &str) -> Response {
    let mut r = Fail::new(status, code, message).into_response();
    let challenge = if code == "invalid_token" {
        format!("Bearer error=\"invalid_token\", error_description=\"{message}\"")
    } else {
        "Bearer".to_string()
    };
    if let Ok(v) = challenge.parse() {
        r.headers_mut().insert("www-authenticate", v);
    }
    r
}

/// The recordings of the messages, served to whoever may read those.
const CLIPS: &str = "vehicle/messages/clips/";
/// The dashboards, by their ids.
const DASHBOARDS: &str = "dashboards/";
/// The player's screens, by their files.
const SCREENS: &str = "screens/";
/// The views of the vehicles, served to whoever may read the vehicle.
const PICTURES: &str = "vehicle/model/images/";

/// The scope a request needs by its method and path; `None`: the handler checks (streams of
/// several resources, `/values`, the WebSocket, game actions by name) or not an API path.
fn needed(method: &axum::http::Method, path: &str) -> Option<&'static str> {
    use axum::http::Method;
    let p = path.strip_prefix("/api/v1/")?.trim_end_matches('/');
    if *method == Method::GET || *method == Method::HEAD {
        return Some(match p {
            "events" | "events/stream" => "events.read",
            "session/shards" => "session.read",
            "system/usage" => "system.read",
            "telemetry/raw" => "telemetry.raw.read",
            "actions" | "vehicle/actions" | "player/actions" => "system.read",
            "system/config" => CONFIG,
            r if r == "dashboards" || r.starts_with(DASHBOARDS) => "system.read",
            "game-states" => "system.read",
            r if r == "screens" || r.starts_with(SCREENS) => "system.read",
            "stream" | "values" | "ws" => return None,
            r if r.starts_with(CLIPS) => read_scope("vehicle/messages"),
            r if r == "vehicle/model" || r.starts_with(PICTURES) => read_scope("vehicle"),
            r if is_resource(r) => read_scope(r),
            r => match r.strip_suffix("/stream") {
                Some(one) if is_resource(one) => read_scope(one),
                _ => CONFIG,
            },
        });
    }
    // A dashboard that says it is there changes nothing; its layout is a setting.
    if *method == Method::PUT
        && p.strip_prefix(DASHBOARDS)
            .is_some_and(|id| !id.contains('/'))
    {
        return Some("system.read");
    }
    let by_name = ["actions/", "vehicle/actions/", "player/actions/"];
    if *method == Method::POST && by_name.iter().any(|b| p.starts_with(b)) {
        return None;
    }
    Some(write_scope(p).unwrap_or(CONFIG))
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
        let ip = if api.allow_lan {
            IpAddr::V4(crate::discovery::lan_bind())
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
                    router(ctx.clone())
                        .layer(middleware::from_fn(ends))
                        .into_make_service_with_connect_info::<Ends>(),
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
            "/vehicle/messages/clips/{clip}",
            "/vehicle/model",
            "/vehicle/model/images/{id}/{view}",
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
    fn route_scopes() {
        use axum::http::Method;
        let n = |m: Method, p: &str| needed(&m, p);
        assert_eq!(
            n(Method::GET, "/api/v1/player/vitals"),
            Some("player.vitals.read")
        );
        assert_eq!(
            n(Method::GET, "/api/v1/vehicle/power/stream"),
            Some("vehicle.power.read")
        );
        assert_eq!(n(Method::GET, "/api/v1/system/config"), Some(CONFIG));
        assert_eq!(n(Method::GET, "/api/v1/stream"), None);
        assert_eq!(
            n(Method::GET, "/api/v1/vehicle/messages/clips/hit"),
            Some("vehicle.status.read")
        );
        for p in ["model", "model/images/drak_corsair/top"] {
            assert_eq!(
                n(Method::GET, &format!("/api/v1/vehicle/{p}")),
                Some("vehicle.status.read")
            );
        }
        for (m, p, scope) in [
            (Method::GET, "dashboards", "system.read"),
            (Method::GET, "dashboards/x/layout", "system.read"),
            (Method::PUT, "dashboards/x", "system.read"),
            (Method::PUT, "dashboards/x/layout", CONFIG),
            (Method::DELETE, "dashboards/x/layout", CONFIG),
            (Method::GET, "dashboards/x/screen", "system.read"),
            (Method::GET, "screens", "system.read"),
            (Method::GET, "screens/Desk%202", "system.read"),
            (Method::GET, "game-states", "system.read"),
            (Method::GET, "system/screens", "system.read"),
            (Method::POST, "screens/Desk/open", CONFIG),
            (Method::PUT, "screens/Desk", CONFIG),
            (Method::DELETE, "screens/Desk", CONFIG),
        ] {
            assert_eq!(n(m, &format!("/api/v1/{p}")), Some(scope), "{p}");
        }
        assert_eq!(n(Method::GET, "/api/v1/nonsense"), Some(CONFIG));
        assert_eq!(
            n(Method::PATCH, "/api/v1/vehicle/lights"),
            Some("vehicle.systems.write")
        );
        assert_eq!(n(Method::PUT, "/api/v1/system/config"), Some(CONFIG));
        assert_eq!(
            n(Method::POST, "/api/v1/vehicle/emergency/eject"),
            Some(scmon_model::EMERGENCY)
        );
        assert_eq!(
            n(Method::POST, "/api/v1/actions/v_lights/invocations"),
            None
        );
        assert_eq!(
            n(Method::DELETE, "/api/v1/navigation/heading-marker"),
            Some("navigation.write")
        );
        assert_eq!(n(Method::GET, "/docs"), None);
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
