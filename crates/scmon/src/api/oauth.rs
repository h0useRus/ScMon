//! OAuth 2.0 for programs that want an access token (RFC 6749 authorization code, PKCE
//! RFC 7636 with S256, loopback redirects RFC 8252, revocation RFC 7009, metadata RFC 8414).
//!
//! 1. The program sends the player's browser (or asks itself, with `Accept: application/json`)
//!    to `/oauth/authorize?response_type=code&client_id=..&redirect_uri=http://127.0.0.1:<port>/..
//!    &scope=..&state=..&code_challenge=..&code_challenge_method=S256`.
//! 2. ScMon's window shows the request; the player approves (and may turn scopes off) or denies.
//! 3. The browser page (or the program polling `/oauth/authorize/{request}`) goes on to the
//!    redirect with `code` and `state`, or `error=access_denied`.
//! 4. The program posts the code and its verifier to `/oauth/token` and gets the token.
//!
//! Over the network the program first asks `/oauth/identity` whether this is the ScMon that gave
//! its token: another computer may have its address (another network, a new DHCP lease).

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::{Ctx, loopback_host};

pub fn routes() -> Router<Ctx> {
    Router::new()
        .route("/oauth/authorize", get(authorize))
        .route("/oauth/authorize/{id}", get(request_state))
        .route("/oauth/token", post(token))
        .route("/oauth/revoke", post(revoke))
        .route("/oauth/identity", get(identity))
        .route("/.well-known/oauth-authorization-server", get(metadata))
}

#[derive(Debug, Default, Deserialize)]
pub struct AuthorizeQuery {
    response_type: Option<String>,
    client_id: Option<String>,
    /// Shown to the player; the client id when absent.
    client_name: Option<String>,
    redirect_uri: Option<String>,
    scope: Option<String>,
    state: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
}

/// An error shown where the program cannot be told (no valid client or redirect).
fn bad(message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": "invalid_request", "error_description": message})),
    )
        .into_response()
}

/// An error sent back to the program by its redirect.
fn back(uri: &str, error: &str, description: &str, state: Option<&str>) -> Response {
    let mut to = format!(
        "{uri}{}error={error}&error_description={}",
        if uri.contains('?') { '&' } else { '?' },
        crate::access::percent(description)
    );
    if let Some(s) = state {
        to.push_str("&state=");
        to.push_str(&crate::access::percent(s));
    }
    Redirect::to(&to).into_response()
}

/// A program's own name for itself: letters, digits, `.`, `_`, `-`.
fn valid_client(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `http://` to this computer only (127.0.0.1, [::1], localhost), any port and path.
fn loopback_redirect(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.contains('@') && loopback_host(host) && !uri.contains(char::is_whitespace)
}

async fn authorize(
    State(c): State<Ctx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<AuthorizeQuery>,
) -> Response {
    if !addr.ip().is_loopback() && !c.hub.settings().api.allow_lan {
        return bad("LAN access is off");
    }
    let client_id = q.client_id.as_deref().unwrap_or("");
    if !valid_client(client_id) {
        return bad("client_id: 1 to 64 letters, digits, '.', '_' or '-'");
    }
    let Some(redirect) = q.redirect_uri.as_deref().filter(|u| loopback_redirect(u)) else {
        return bad("redirect_uri must be http://127.0.0.1:<port>/... (or [::1], localhost)");
    };
    let state = q.state.as_deref();
    if q.response_type.as_deref() != Some("code") {
        return back(redirect, "unsupported_response_type", "only code", state);
    }
    let challenge = q.code_challenge.as_deref().unwrap_or("");
    if q.code_challenge_method.as_deref() != Some("S256") || !(43..=128).contains(&challenge.len())
    {
        return back(
            redirect,
            "invalid_request",
            "PKCE with S256 is required",
            state,
        );
    }
    let scopes = match scmon_model::parse_scopes(q.scope.as_deref().unwrap_or("")) {
        Ok(s) if !s.is_empty() => s,
        Ok(_) => return back(redirect, "invalid_scope", "no scope asked for", state),
        Err(bad) => {
            return back(
                redirect,
                "invalid_scope",
                &format!("unknown: {}", bad.join(" ")),
                state,
            );
        }
    };
    let name: String = q
        .client_name
        .as_deref()
        .unwrap_or(client_id)
        .chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect();
    let asked = c.hub.access.request(
        client_id,
        name.trim(),
        redirect,
        scopes,
        state.map(str::to_string),
        challenge,
        addr.ip(),
    );
    let id = match asked {
        Ok(id) => id,
        Err(e) => return back(redirect, "temporarily_unavailable", e, state),
    };
    let wants_json = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("application/json"));
    if wants_json {
        let poll = format!("/oauth/authorize/{id}");
        return Json(json!({"request": id, "poll": poll})).into_response();
    }
    Html(waiting_page(&id)).into_response()
}

/// The browser's page while the player decides in ScMon's window.
fn waiting_page(id: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>SC Monitor access request</title>
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
body {{ background:#0b1219; color:#c8d6e0; font:16px system-ui,sans-serif; display:grid;
  place-items:center; min-height:90vh; margin:0 }}
main {{ max-width:30rem; padding:2rem; border:1px solid #1d3346; border-radius:6px;
  background:#101b25; text-align:center }}
h1 {{ color:#3ec7f0; font-size:1.2rem; letter-spacing:.15em; text-transform:uppercase }}
p {{ color:#8aa3b5 }}
</style></head>
<body><main><h1>SC Monitor access request</h1>
<p id="text">Approve or deny the request in the SC Monitor window.</p></main>
<script>
const poll = async () => {{
  try {{
    const r = await fetch("/oauth/authorize/{id}");
    if (r.ok) {{
      const s = await r.json();
      if (s.redirect) {{ location.replace(s.redirect); return; }}
    }} else {{
      document.getElementById("text").textContent = "This request is no longer open.";
      return;
    }}
  }} catch (e) {{}}
  setTimeout(poll, 1000);
}};
poll();
</script></body></html>"#
    )
}

/// Where a request stands: `{status, redirect}`.
async fn request_state(State(c): State<Ctx>, Path(id): Path<String>) -> Response {
    match c.hub.access.state(&id) {
        Some(s) => Json(s).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "not_found", "error_description": "no such request"})),
        )
            .into_response(),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct TokenForm {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    client_id: Option<String>,
    code_verifier: Option<String>,
}

fn oauth_error(error: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"error": error})),
    )
        .into_response()
}

/// ScCoPilot's own grant: no player, but only for ScCoPilot from ScMon's folder, found by
/// the connection it calls from.
pub const COMPANION_GRANT: &str = "urn:scmon:params:oauth:grant-type:companion";

async fn token(
    State(c): State<Ctx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Form(f): Form<TokenForm>,
) -> Response {
    if f.grant_type.as_deref() == Some(COMPANION_GRANT) {
        return companion(&c, addr, f.client_id.as_deref()).await;
    }
    if f.grant_type.as_deref() != Some("authorization_code") {
        return oauth_error("unsupported_grant_type");
    }
    let (Some(code), Some(client), Some(redirect), Some(verifier)) = (
        f.code.as_deref(),
        f.client_id.as_deref(),
        f.redirect_uri.as_deref(),
        f.code_verifier.as_deref(),
    ) else {
        return oauth_error("invalid_request");
    };
    if !(43..=128).contains(&verifier.len()) {
        return oauth_error("invalid_request");
    }
    match c
        .hub
        .access
        .exchange(&c.hub, code, client, redirect, verifier)
    {
        Ok(issued) => (
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::PRAGMA, "no-cache"),
            ],
            Json(issued),
        )
            .into_response(),
        Err(e) => oauth_error(e),
    }
}

async fn companion(c: &Ctx, addr: SocketAddr, client: Option<&str>) -> Response {
    if client != Some(scmon_model::COPILOT) || !addr.ip().is_loopback() {
        return oauth_error("unauthorized_client");
    }
    let port = c.hub.settings().api.port;
    let exe = tokio::task::spawn_blocking(move || crate::platform::peer_exe(addr, port))
        .await
        .ok()
        .flatten();
    if !exe.as_deref().is_some_and(crate::access::is_companion) {
        log::info!("own token refused to {exe:?}: not ScCoPilot from ScMon's folder");
        return oauth_error("unauthorized_client");
    }
    match c.hub.access.companion(&c.hub) {
        Ok(issued) => (
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::PRAGMA, "no-cache"),
            ],
            Json(issued),
        )
            .into_response(),
        Err(e) => oauth_error(e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RevokeForm {
    token: Option<String>,
}

/// Revokes the token sent; answers 200 also for unknown ones (RFC 7009).
async fn revoke(State(c): State<Ctx>, Form(f): Form<RevokeForm>) -> StatusCode {
    if let Some(t) = f.token.as_deref() {
        c.hub.access.revoke_token(&c.hub, t);
    }
    StatusCode::OK
}

#[derive(Debug, Default, Deserialize)]
pub struct IdentityQuery {
    /// The token's id (`jti`), never the token.
    token_id: Option<String>,
    /// Random, made for this question.
    nonce: Option<String>,
}

/// `{address, proof}`: proof = HMAC-SHA256(identity_key, "scmon identity\n" nonce "\n" address).
async fn identity(
    State(c): State<Ctx>,
    Extension(super::LocalAddr(address)): Extension<super::LocalAddr>,
    Query(q): Query<IdentityQuery>,
) -> Response {
    let (Some(id), Some(nonce)) = (q.token_id.as_deref(), q.nonce.as_deref()) else {
        return bad("token_id and nonce are required");
    };
    if !(16..=64).contains(&nonce.len()) || !valid_client(nonce) {
        return bad("nonce: 16 to 64 letters, digits, '.', '_' or '-'");
    }
    let address = address.to_string();
    let (status, body) = match c.hub.access.prove(&c.hub, id, nonce, &address) {
        Ok(proof) => (StatusCode::OK, json!({"address": address, "proof": proof})),
        Err(e @ crate::access::Refused::NoKey) => (
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "temporarily_unavailable", "error_description": e.message()}),
        ),
        Err(e) => (
            StatusCode::NOT_FOUND,
            json!({"error": "not_found", "error_description": e.message()}),
        ),
    };
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

async fn metadata(State(c): State<Ctx>, headers: HeaderMap) -> Json<serde_json::Value> {
    let port = c.hub.settings().api.port;
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map_or_else(|| format!("127.0.0.1:{port}"), str::to_string);
    let base = format!("http://{host}");
    let scopes: Vec<&str> = scmon_model::SCOPES.iter().map(|s| s.id).collect();
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "revocation_endpoint": format!("{base}/oauth/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", COMPANION_GRANT],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": scopes,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_stay_on_this_computer() {
        assert!(loopback_redirect("http://127.0.0.1:51234/cb"));
        assert!(loopback_redirect("http://localhost/cb?x=1"));
        assert!(loopback_redirect("http://[::1]:9/"));
        assert!(!loopback_redirect("https://evil.example/cb"));
        assert!(!loopback_redirect("http://127.0.0.1.evil.example/cb"));
        assert!(!loopback_redirect("http://evil.example@127.0.0.1/cb"));
        assert!(!loopback_redirect("http://127.0.0.1@evil.example/cb"));
        assert!(!loopback_redirect("javascript:alert(1)"));
    }

    #[test]
    fn client_ids() {
        assert!(valid_client("sccopilot"));
        assert!(valid_client("org.example-tool_2"));
        assert!(!valid_client(""));
        assert!(!valid_client("a b"));
        assert!(!valid_client(&"x".repeat(65)));
    }
}
