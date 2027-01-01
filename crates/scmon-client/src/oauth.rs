//! Asking ScMon for an access token (OAuth 2.0 authorization code with PKCE): ScMon shows
//! the request in its window, the player approves or denies, the code is traded for the token.
//! No browser: the program polls the request itself, and its redirect is never opened.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use scmon_model::ApiError;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::Error;

/// How long the player has to decide.
const WAIT: Duration = Duration::from_secs(300);

pub(crate) fn random(n: usize) -> Result<String, Error> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(B64.encode(buf))
}

/// A short random id (six hex digits), to tell apart devices of the same model.
pub fn random_id() -> String {
    let mut buf = [0u8; 3];
    // Without randomness the devices only stay alike.
    let _ = getrandom::fill(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The value of `key` in a URL's query.
fn query_value(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

fn decode(v: &str) -> String {
    let bytes = v.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn denied(message: &str) -> Error {
    Error::Api {
        status: 403,
        error: ApiError {
            error: "access_denied".into(),
            message: message.into(),
        },
    }
}

fn json(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<(u16, Value), Error> {
    let mut r = r.map_err(|e| Error::Unreachable(e.to_string()))?;
    let status = r.status().as_u16();
    let text = r
        .body_mut()
        .read_to_string()
        .map_err(|e| Error::Invalid(e.to_string()))?;
    let v = serde_json::from_str(&text).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok((status, v))
}

/// What ScMon gave: the token, and the key it proves itself with before the token is sent
/// (`None`: a ScMon from before that).
#[derive(Clone, PartialEq)]
pub struct Granted {
    pub token: String,
    pub identity_key: Option<String>,
}

/// Asks the ScMon at `base` for a token with `scopes` for the program `client_id` (shown to
/// the player as `client_name`). Blocks until the player decides (up to five minutes) or
/// `cancel` is set; the access token.
pub fn authorize(
    base: &str,
    client_id: &str,
    client_name: &str,
    scopes: &[&str],
    cancel: &AtomicBool,
) -> Result<Granted, Error> {
    let base = base.trim_end_matches('/');
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let verifier = random(32)?;
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let state = random(12)?;
    // Never opened: the code is read from the request's state.
    let redirect = format!("http://127.0.0.1/{client_id}");
    let url = format!(
        "{base}/oauth/authorize?response_type=code&client_id={}&client_name={}&redirect_uri={}\
         &scope={}&state={}&code_challenge={challenge}&code_challenge_method=S256",
        percent(client_id),
        percent(client_name),
        percent(&redirect),
        percent(&scopes.join(" ")),
        percent(&state),
    );
    let r = agent
        .get(&url)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| Error::Unreachable(e.to_string()))?;
    if r.status().is_redirection() {
        // Refused before the player saw it (bad scope, too many requests).
        let to = r
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let why = query_value(to, "error_description")
            .or_else(|| query_value(to, "error"))
            .unwrap_or_default();
        return Err(denied(&why));
    }
    let (status, v) = json(Ok(r))?;
    if status >= 400 {
        let why = v["error_description"].as_str().unwrap_or("refused");
        return Err(denied(why));
    }
    let poll = v["poll"]
        .as_str()
        .ok_or_else(|| Error::Invalid("no poll address".into()))?;
    let started = Instant::now();
    let code = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(denied("cancelled"));
        }
        if started.elapsed() > WAIT {
            return Err(denied("no answer in SC Monitor"));
        }
        std::thread::sleep(Duration::from_secs(1));
        let (status, v) = match json(agent.get(format!("{base}{poll}")).call()) {
            Ok(x) => x,
            // ScMon restarting: keep asking until the time is up.
            Err(Error::Unreachable(_)) => continue,
            Err(e) => return Err(e),
        };
        if status == 404 {
            return Err(denied("the request is gone (SC Monitor restarted?)"));
        }
        match v["status"].as_str() {
            Some("pending") => continue,
            Some("approved") => {
                let to = v["redirect"].as_str().unwrap_or("");
                if query_value(to, "state").as_deref() != Some(state.as_str()) {
                    return Err(Error::Invalid("state does not match".into()));
                }
                break query_value(to, "code").ok_or_else(|| Error::Invalid("no code".into()))?;
            }
            Some("denied") => return Err(denied("denied in SC Monitor")),
            _ => return Err(denied("the request expired")),
        }
    };
    let (status, v) = json(agent.post(format!("{base}/oauth/token")).send_form([
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("client_id", client_id),
        ("code_verifier", verifier.as_str()),
    ]))?;
    if status >= 400 {
        return Err(denied(v["error"].as_str().unwrap_or("token refused")));
    }
    let text = |k: &str| v[k].as_str().map(str::to_string);
    Ok(Granted {
        token: text("access_token").ok_or_else(|| Error::Invalid("no access_token".into()))?,
        identity_key: text("identity_key"),
    })
}

/// ScCoPilot's own grant at ScMon (`/oauth/token`).
const COMPANION_GRANT: &str = "urn:scmon:params:oauth:grant-type:companion";

/// ScCoPilot's own token, without asking the player: ScMon gives it only to the ScCoPilot
/// from its own folder on this computer. `Error::Api` with status 404: a ScMon from before
/// tokens; with `error` `unauthorized_client` or `access_denied`: not this way (ask the player).
pub fn companion_token(base: &str) -> Result<String, Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{}/oauth/token", base.trim_end_matches('/'));
    let r = agent
        .post(&url)
        .send_form([("grant_type", COMPANION_GRANT), ("client_id", "sccopilot")])
        .map_err(|e| Error::Unreachable(e.to_string()))?;
    let status = r.status().as_u16();
    if status == 404 {
        return Err(Error::Api {
            status,
            error: ApiError {
                error: "not_found".into(),
                message: "this SC Monitor has no access tokens".into(),
            },
        });
    }
    let (_, v) = json(Ok(r))?;
    if status >= 400 {
        return Err(Error::Api {
            status,
            error: ApiError {
                error: v["error"].as_str().unwrap_or("refused").into(),
                message: "SC Monitor gave no token".into(),
            },
        });
    }
    v["access_token"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Error::Invalid("no access_token".into()))
}

/// When a token from ScMon expires (Unix seconds); `None`: never, or not such a token (a
/// fixed one).
pub fn token_expiry(token: &str) -> Option<i64> {
    let body = token.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(&B64.decode(body).ok()?).ok()?;
    claims["exp"].as_i64()
}

/// What a token from ScMon allows; `None`: not such a token (a fixed one, or none).
pub fn token_scopes(token: &str) -> Option<Vec<String>> {
    let body = token.split('.').nth(1)?;
    let claims: Value = serde_json::from_slice(&B64.decode(body).ok()?).ok()?;
    let list = claims["scp"].as_array()?.iter();
    Some(list.filter_map(|s| s.as_str().map(String::from)).collect())
}

/// Whether `url` is ScMon on this computer.
pub fn is_local(url: &str) -> bool {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    let host = rest.split(['/', '?']).next().unwrap_or("");
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.rsplit_once(':').map_or(host, |(h, _)| h),
    };
    name.eq_ignore_ascii_case("localhost") || name == "::1" || name.starts_with("127.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_redirects() {
        let to = "http://127.0.0.1/sccopilot?code=ab%2Fc&state=x+y";
        assert_eq!(query_value(to, "code").as_deref(), Some("ab/c"));
        assert_eq!(query_value(to, "state").as_deref(), Some("x y"));
        assert_eq!(query_value(to, "error"), None);
        assert_eq!(decode("100%"), "100%");
        assert_eq!(random(32).unwrap().len(), 43);
    }

    #[test]
    fn tokens_and_addresses() {
        let body = B64.encode(br#"{"exp":1800000000,"jti":"x"}"#);
        assert_eq!(token_expiry(&format!("h.{body}.s")), Some(1_800_000_000));
        assert_eq!(token_expiry("fixed-lan-token"), None);
        assert!(is_local("http://127.0.0.1:8740"));
        assert!(is_local("http://localhost:8740/"));
        assert!(is_local("http://[::1]:8740"));
        assert!(!is_local("http://192.168.1.5:8740"));
    }
}
