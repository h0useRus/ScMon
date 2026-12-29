//! Access tokens and the OAuth requests that wait for the player.
//!
//! A token is a JWT signed with HS256. Its key is made from the game's telemetry passphrase
//! and a random salt of this install (PBKDF2), so the passphrase itself never leaves ScMon,
//! is never sent in a token and cannot be found from one; a new passphrase voids every token
//! at once. ScMon keeps only a record of each token (its id, scopes, expiry, the key it was
//! signed with): removing the record revokes it.
//!
//! OAuth 2.0 authorization code with PKCE (RFC 6749, RFC 7636) for programs: the program asks
//! at `/oauth/authorize`, the player approves (and may narrow the scopes) in ScMon's window,
//! the program trades the code at `/oauth/token`.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use hmac::{Hmac, KeyInit, Mac};
use scmon_model::{CONFIG, COPILOT, TokenRecord, copilot_scopes, covers};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hub::Hub;

type HmacSha256 = Hmac<Sha256>;

/// PBKDF2 rounds for the signing key: slow enough that guessing a passphrase from a token
/// costs, fast enough to make once per passphrase.
const ROUNDS: u32 = 200_000;
/// How long a consent request waits for the player.
pub const REQUEST_TTL: Duration = Duration::from_secs(300);
/// How long a code may be traded for a token.
const CODE_TTL: Duration = Duration::from_secs(120);
/// Consent requests waiting at once (a page cannot flood the window).
const MAX_PENDING: usize = 4;
/// How often the key is made again from the current passphrase.
const KEY_RECHECK: Duration = Duration::from_secs(2);
/// How long ScCoPilot's own token lasts (it renews it before then).
const COMPANION_LIFETIME: Duration = Duration::from_secs(90 * 86_400);

/// Whether `exe` is ScCoPilot from this ScMon's own folder (installed or unpacked together):
/// the only program that gets a token without the player approving it.
pub fn is_companion(exe: &std::path::Path) -> bool {
    let named = exe
        .file_stem()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("ScCoPilot"));
    let folder = |p: &std::path::Path| p.parent().and_then(|d| d.canonicalize().ok());
    let mine = std::env::current_exe().ok();
    named && folder(exe).is_some() && folder(exe) == mine.as_deref().and_then(folder)
}

/// What a request may do: the scopes of its token, or of the local access level.
#[derive(Debug, Clone, PartialEq)]
pub struct Grant {
    /// The token's id; `None` without a token.
    pub token: Option<String>,
    pub scopes: Vec<String>,
}

impl Grant {
    pub fn level(level: scmon_model::Level) -> Self {
        Self {
            token: None,
            scopes: level.scopes().into_iter().map(str::to_string).collect(),
        }
    }

    pub fn allows(&self, scope: &str) -> bool {
        self.scopes.iter().any(|g| covers(g, scope))
    }

    pub fn allows_read(&self, resource: &str) -> bool {
        self.allows(scmon_model::read_scope(resource))
    }

    /// Every right: ScMon's settings too.
    pub fn full(&self) -> bool {
        self.allows(CONFIG)
    }
}

/// The signing key, and its public id (in each token and record).
#[derive(Clone)]
struct Key {
    secret: [u8; 32],
    id: String,
}

#[derive(Default)]
struct KeyCache {
    checked: Option<Instant>,
    /// SHA-256 of the passphrase and salt the key was made from.
    source: [u8; 32],
    key: Option<Key>,
}

/// Why a token was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// Not a token of this ScMon, changed, or signed with another key.
    Invalid,
    Expired,
    /// Revoked (no record).
    Revoked,
    /// ScMon does not know the game passphrase (yet), so it cannot check tokens.
    NoKey,
}

impl Refused {
    pub fn message(self) -> &'static str {
        match self {
            Refused::Invalid => "the token is not valid for this SC Monitor",
            Refused::Expired => "the token has expired",
            Refused::Revoked => "the token was revoked",
            Refused::NoKey => {
                "SC Monitor cannot check tokens until it knows the game's telemetry passphrase"
            }
        }
    }
}

/// What the player decided for a consent request.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Approved { code: String },
    Denied,
}

/// A program's request for access, waiting for the player.
#[derive(Debug, Clone)]
pub struct Pending {
    pub id: String,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub state: Option<String>,
    pub from: IpAddr,
    challenge: String,
    pub created: Instant,
    pub outcome: Option<Outcome>,
}

/// What the player granted on the consent screen.
#[derive(Debug, Clone)]
pub struct Approval {
    pub name: String,
    pub scopes: Vec<String>,
    pub lifetime: Option<Duration>,
}

struct Code {
    code: String,
    client_id: String,
    redirect_uri: String,
    challenge: String,
    approval: Approval,
    created: Instant,
}

/// A request's state for the program polling it (and the page in its browser).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RequestState {
    /// `pending`, `approved`, `denied` or `expired`.
    pub status: &'static str,
    /// Where to go now: the redirect with `code` or `error`.
    pub redirect: Option<String>,
}

/// A token as issued.
#[derive(Debug, Clone, Serialize)]
pub struct Issued {
    pub access_token: String,
    pub token_type: &'static str,
    /// Seconds; absent when it never expires.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u64>,
    pub scope: String,
    /// With it the program checks that it talks to this ScMon before it sends the token
    /// (`/oauth/identity`).
    pub identity_key: String,
}

#[derive(Serialize, Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    aud: String,
    scp: Vec<String>,
    iat: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    exp: Option<i64>,
    jti: String,
}

#[derive(Default)]
pub struct Access {
    key: Mutex<KeyCache>,
    pending: Mutex<Vec<Pending>>,
    codes: Mutex<Vec<Code>>,
    /// Token id -> when it was last used (unix seconds); not saved.
    used: Mutex<HashMap<String, i64>>,
    /// Shows ScMon's window (set by the window once it exists).
    pub wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now_unix() -> i64 {
    crate::now_ms() / 1000
}

/// `n` random bytes as hex.
pub fn random_hex(n: usize) -> String {
    let mut buf = vec![0u8; n];
    if getrandom::fill(&mut buf).is_err() {
        // No system randomness: never seen, but tokens must not become guessable.
        panic!("no system random source");
    }
    hex(&buf)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The key from a passphrase and salt.
fn make_key(passphrase: &str, salt: &str, rounds: u32) -> Key {
    let mut secret = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), salt.as_bytes(), rounds, &mut secret);
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&secret).expect("any key length");
    mac.update(b"ScMon key id");
    let id = hex(&mac.finalize().into_bytes()[..6]);
    Key { secret, id }
}

fn sign(key: &Key, data: &str) -> String {
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&key.secret).expect("any key length");
    mac.update(data.as_bytes());
    B64.encode(mac.finalize().into_bytes())
}

fn encode(key: &Key, claims: &Claims) -> String {
    let header = B64.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let body = B64.encode(serde_json::to_vec(claims).unwrap_or_default());
    let data = format!("{header}.{body}");
    let sig = sign(key, &data);
    format!("{data}.{sig}")
}

/// The key with which ScMon proves itself to the holder of token `id`.
fn identity_key(key: &Key, id: &str) -> String {
    sign(key, &format!("scmon identity key\n{id}"))
}

/// The proof for a program's question `nonce`, tied to the address it reached ScMon at: passed
/// on by another computer, it names the wrong one. The same in scmon-client (identity.rs).
fn identity_proof(identity_key: &str, nonce: &str, address: &str) -> String {
    let mut mac =
        <HmacSha256 as KeyInit>::new_from_slice(identity_key.as_bytes()).expect("any key length");
    mac.update(format!("scmon identity\n{nonce}\n{address}").as_bytes());
    B64.encode(mac.finalize().into_bytes())
}

/// The claims of a token signed with `key`.
fn decode(key: &Key, token: &str) -> Option<Claims> {
    let mut parts = token.split('.');
    let (h, b, s) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let header: serde_json::Value = serde_json::from_slice(&B64.decode(h).ok()?).ok()?;
    if header.get("alg").and_then(|v| v.as_str()) != Some("HS256") {
        return None;
    }
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&key.secret).expect("any key length");
    mac.update(format!("{h}.{b}").as_bytes());
    // Constant time.
    mac.verify_slice(&B64.decode(s).ok()?).ok()?;
    serde_json::from_slice(&B64.decode(b).ok()?).ok()
}

/// S256 of a PKCE verifier.
pub fn challenge_of(verifier: &str) -> String {
    B64.encode(Sha256::digest(verifier.as_bytes()))
}

/// Adds `?key=value` pairs to a redirect URI.
fn with_query(uri: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = uri.to_string();
    for (i, (k, v)) in pairs.iter().enumerate() {
        let sep = if i == 0 && !uri.contains('?') {
            '?'
        } else {
            '&'
        };
        out.push(sep);
        out.push_str(k);
        out.push('=');
        out.push_str(&percent(v));
    }
    out
}

pub fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl Access {
    /// The current key, made again when the passphrase or salt changed. The last one is kept
    /// while no passphrase is known (the game closed with the passphrase only in user.cfg).
    fn current_key(&self, hub: &Hub) -> Option<Key> {
        let mut cache = lock(&self.key);
        if cache.checked.is_some_and(|t| t.elapsed() < KEY_RECHECK) {
            return cache.key.clone();
        }
        cache.checked = Some(Instant::now());
        let salt = hub.settings().access.salt;
        let Some(pass) = crate::game::passphrase(hub).ok().flatten() else {
            return cache.key.clone();
        };
        if salt.is_empty() {
            cache.key = None;
            return None;
        }
        let mut h = Sha256::new();
        h.update(pass.as_bytes());
        h.update([0]);
        h.update(salt.as_bytes());
        let source: [u8; 32] = h.finalize().into();
        if cache.key.is_none() || cache.source != source {
            cache.source = source;
            cache.key = Some(make_key(&pass, &salt, ROUNDS));
        }
        cache.key.clone()
    }

    /// Whether tokens can be made and checked now (a passphrase is known).
    pub fn ready(&self, hub: &Hub) -> bool {
        crate::game::passphrase(hub).ok().flatten().is_some() || lock(&self.key).key.is_some()
    }

    /// The id of the current key; records with another one are void.
    pub fn key_id(&self, hub: &Hub) -> Option<String> {
        self.current_key(hub).map(|k| k.id)
    }

    /// Checks a token: signed with the current key, not expired, not revoked.
    pub fn verify(&self, hub: &Hub, token: &str) -> Result<Grant, Refused> {
        let key = self.current_key(hub).ok_or(Refused::NoKey)?;
        let claims = decode(&key, token).ok_or(Refused::Invalid)?;
        let record = hub
            .settings()
            .access
            .tokens
            .into_iter()
            .find(|r| r.id == claims.jti)
            .ok_or(Refused::Revoked)?;
        if record.key_id != key.id {
            return Err(Refused::Invalid);
        }
        if record.expires_unix.is_some_and(|e| e <= now_unix()) {
            return Err(Refused::Expired);
        }
        lock(&self.used).insert(record.id.clone(), now_unix());
        Ok(Grant {
            token: Some(record.id),
            scopes: record.scopes,
        })
    }

    /// Proves to the holder of token `id` that this is the ScMon that gave it, before it sends
    /// the token. `Revoked`: no such token (any more).
    pub fn prove(
        &self,
        hub: &Hub,
        id: &str,
        nonce: &str,
        address: &str,
    ) -> Result<String, Refused> {
        let key = self.current_key(hub).ok_or(Refused::NoKey)?;
        let access = hub.settings().access;
        if !access
            .tokens
            .iter()
            .any(|r| r.id == id && r.key_id == key.id)
        {
            return Err(Refused::Revoked);
        }
        Ok(identity_proof(&identity_key(&key, id), nonce, address))
    }

    /// Whether a token checked before is still good (streams ask this as they run).
    pub fn still_valid(&self, hub: &Hub, grant: &Grant) -> bool {
        let Some(id) = &grant.token else {
            return true;
        };
        let key = self.current_key(hub).map(|k| k.id);
        hub.settings().access.tokens.iter().any(|r| {
            &r.id == id
                && Some(&r.key_id) == key.as_ref()
                && r.expires_unix.is_none_or(|e| e > now_unix())
        })
    }

    pub fn last_used(&self, id: &str) -> Option<i64> {
        lock(&self.used).get(id).copied()
    }

    /// Makes a token and keeps its record.
    pub fn issue(
        &self,
        hub: &Hub,
        client: &str,
        approval: &Approval,
    ) -> Result<(Issued, TokenRecord), String> {
        if hub.settings().access.salt.is_empty() {
            crate::update_access(hub, |a| {
                if a.salt.is_empty() {
                    a.salt = random_hex(32);
                }
            })?;
            lock(&self.key).checked = None;
        }
        let key = self
            .current_key(hub)
            .ok_or_else(|| Refused::NoKey.message().to_string())?;
        let now = now_unix();
        let expires = approval
            .lifetime
            .map(|d| now + d.as_secs().min(i64::MAX as u64 / 2) as i64);
        let handle = crate::resources::View::new(hub)
            .player()
            .data
            .and_then(|p| p.name);
        let record = TokenRecord {
            id: random_hex(16),
            name: approval.name.trim().to_string(),
            client: client.to_string(),
            scopes: approval.scopes.clone(),
            created_unix: now,
            expires_unix: expires,
            key_id: key.id.clone(),
            companion: false,
        };
        let claims = Claims {
            iss: format!("scmon:{}", key.id),
            sub: match &handle {
                Some(h) => format!("sc:handle:{h}"),
                None => "sc:player".into(),
            },
            name: handle,
            aud: client.to_string(),
            scp: record.scopes.clone(),
            iat: now,
            exp: expires,
            jti: record.id.clone(),
        };
        let token = encode(&key, &claims);
        let saved = record.clone();
        crate::update_access(hub, move |a| a.tokens.push(saved))?;
        Ok((
            Issued {
                access_token: token,
                token_type: "Bearer",
                expires_in: expires.map(|e| (e - now).max(0) as u64),
                scope: record.scopes.join(" "),
                identity_key: identity_key(&key, &record.id),
            },
            record,
        ))
    }

    /// Revokes a token. Revoking ScCoPilot's own token also stops it taking a new one by
    /// itself: it then asks the player like any program.
    pub fn revoke(&self, hub: &Hub, id: &str) -> Result<(), String> {
        lock(&self.used).remove(id);
        crate::update_access(hub, |a| {
            if a.tokens.iter().any(|r| r.id == id && r.companion) {
                a.companion_off = true;
            }
            a.tokens.retain(|r| r.id != id);
        })
    }

    /// ScCoPilot's own token, without asking the player (the caller checked it is ScCoPilot
    /// next to this ScMon): replaces the one it took before, and ScCoPilot's expired or void
    /// ones. The error is an OAuth error code.
    pub fn companion(&self, hub: &Hub) -> Result<Issued, &'static str> {
        if hub.settings().access.companion_off {
            return Err("access_denied");
        }
        if !self.ready(hub) {
            // No passphrase known yet: ScCoPilot tries again later.
            return Err("temporarily_unavailable");
        }
        let approval = Approval {
            name: "SC Co-Pilot".into(),
            scopes: copilot_scopes().into_iter().map(str::to_string).collect(),
            lifetime: Some(COMPANION_LIFETIME),
        };
        let (issued, record) = self.issue(hub, COPILOT, &approval).map_err(|e| {
            log::warn!("ScCoPilot's token: {e}");
            "server_error"
        })?;
        let (now, key) = (now_unix(), record.key_id.clone());
        let new = record.id.clone();
        let marked = crate::update_access(hub, |a| {
            a.tokens.retain(|r| {
                let stale = r.client == COPILOT
                    && (r.companion || r.key_id != key || r.expires_unix.is_some_and(|e| e <= now));
                r.id == new || !stale
            });
            if let Some(r) = a.tokens.iter_mut().find(|r| r.id == new) {
                r.companion = true;
            }
        });
        if let Err(e) = marked {
            log::warn!("ScCoPilot's token: {e}");
        }
        Ok(issued)
    }

    /// Revokes the token itself (RFC 7009: whoever holds it may); unknown ones are ignored.
    pub fn revoke_token(&self, hub: &Hub, token: &str) {
        if let Some(key) = self.current_key(hub)
            && let Some(claims) = decode(&key, token)
            && let Err(e) = self.revoke(hub, &claims.jti)
        {
            log::warn!("revoking a token: {e}");
        }
    }

    // ------------------------------------------------------------ OAuth requests

    /// Queues a consent request and shows ScMon's window; the request's id.
    #[allow(clippy::too_many_arguments)]
    pub fn request(
        &self,
        client_id: &str,
        client_name: &str,
        redirect_uri: &str,
        scopes: Vec<String>,
        state: Option<String>,
        challenge: &str,
        from: IpAddr,
    ) -> Result<String, &'static str> {
        let mut pending = lock(&self.pending);
        pending.retain(|p| p.created.elapsed() < REQUEST_TTL);
        // A program asking again replaces its open request.
        pending.retain(|p| p.outcome.is_some() || p.client_id != client_id);
        if pending.iter().filter(|p| p.outcome.is_none()).count() >= MAX_PENDING {
            return Err("too many access requests are waiting");
        }
        let id = random_hex(16);
        pending.push(Pending {
            id: id.clone(),
            client_id: client_id.to_string(),
            client_name: client_name.to_string(),
            redirect_uri: redirect_uri.to_string(),
            scopes,
            state,
            from,
            challenge: challenge.to_string(),
            created: Instant::now(),
            outcome: None,
        });
        drop(pending);
        if let Some(wake) = self.wake.get() {
            wake();
        }
        Ok(id)
    }

    /// The oldest request still waiting for the player.
    pub fn waiting(&self) -> Option<Pending> {
        lock(&self.pending)
            .iter()
            .find(|p| p.outcome.is_none() && p.created.elapsed() < REQUEST_TTL)
            .cloned()
    }

    /// The player's answer: `Some` approves with these scopes, `None` denies.
    pub fn decide(&self, id: &str, approval: Option<Approval>) {
        let mut pending = lock(&self.pending);
        let Some(p) = pending
            .iter_mut()
            .find(|p| p.id == id && p.outcome.is_none())
        else {
            return;
        };
        p.outcome = Some(match approval {
            Some(approval) => {
                let code = random_hex(24);
                let mut codes = lock(&self.codes);
                codes.retain(|c| c.created.elapsed() < CODE_TTL);
                codes.push(Code {
                    code: code.clone(),
                    client_id: p.client_id.clone(),
                    redirect_uri: p.redirect_uri.clone(),
                    challenge: p.challenge.clone(),
                    approval,
                    created: Instant::now(),
                });
                Outcome::Approved { code }
            }
            None => Outcome::Denied,
        });
    }

    /// Where a request stands.
    pub fn state(&self, id: &str) -> Option<RequestState> {
        let pending = lock(&self.pending);
        let p = pending.iter().find(|p| p.id == id)?;
        let state: Vec<(&str, &str)> = p.state.iter().map(|s| ("state", s.as_str())).collect();
        Some(match &p.outcome {
            _ if p.outcome.is_none() && p.created.elapsed() >= REQUEST_TTL => RequestState {
                status: "expired",
                redirect: Some(with_query(
                    &p.redirect_uri,
                    &[&[("error", "access_denied")][..], &state].concat(),
                )),
            },
            None => RequestState {
                status: "pending",
                redirect: None,
            },
            Some(Outcome::Approved { code }) => RequestState {
                status: "approved",
                redirect: Some(with_query(
                    &p.redirect_uri,
                    &[&[("code", code.as_str())][..], &state].concat(),
                )),
            },
            Some(Outcome::Denied) => RequestState {
                status: "denied",
                redirect: Some(with_query(
                    &p.redirect_uri,
                    &[&[("error", "access_denied")][..], &state].concat(),
                )),
            },
        })
    }

    /// Trades a code for a token (once). The error is an OAuth error code.
    pub fn exchange(
        &self,
        hub: &Hub,
        code: &str,
        client_id: &str,
        redirect_uri: &str,
        verifier: &str,
    ) -> Result<Issued, &'static str> {
        let found = {
            let mut codes = lock(&self.codes);
            codes.retain(|c| c.created.elapsed() < CODE_TTL);
            let i = codes
                .iter()
                .position(|c| c.code == code)
                .ok_or("invalid_grant")?;
            // Single use, also when the rest does not match.
            codes.remove(i)
        };
        if found.client_id != client_id
            || found.redirect_uri != redirect_uri
            || challenge_of(verifier) != found.challenge
        {
            return Err("invalid_grant");
        }
        let (issued, _) = self.issue(hub, client_id, &found.approval).map_err(|e| {
            log::warn!("issuing a token: {e}");
            "server_error"
        })?;
        Ok(issued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_sign_and_check() {
        let key = make_key("words of the game", "salt", 2);
        let claims = Claims {
            iss: "scmon:x".into(),
            sub: "sc:handle:VoidHarrier".into(),
            name: Some("VoidHarrier".into()),
            aud: "sccopilot".into(),
            scp: vec!["wallet.read".into()],
            iat: 1,
            exp: None,
            jti: "abc".into(),
        };
        let token = encode(&key, &claims);
        assert_eq!(decode(&key, &token).unwrap().jti, "abc");
        // Neither the passphrase nor the key is in the token.
        let text = String::from_utf8_lossy(
            &token
                .split('.')
                .take(2)
                .flat_map(|p| B64.decode(p).unwrap())
                .collect::<Vec<_>>(),
        )
        .to_string();
        assert!(!text.contains("words"));
        // Another passphrase or salt: another key.
        assert!(decode(&make_key("other words", "salt", 2), &token).is_none());
        assert!(decode(&make_key("words of the game", "pepper", 2), &token).is_none());
        // Changed claims.
        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        let mut forged: serde_json::Value =
            serde_json::from_slice(&B64.decode(&parts[1]).unwrap()).unwrap();
        forged["scp"] = serde_json::json!(["system.config.write"]);
        parts[1] = B64.encode(serde_json::to_vec(&forged).unwrap());
        assert!(decode(&key, &parts.join(".")).is_none());
        // No algorithm swap.
        parts[0] = B64.encode(br#"{"alg":"none"}"#);
        assert!(decode(&key, &format!("{}.{}.", parts[0], parts[1])).is_none());
    }

    /// The same numbers as in scmon-client's identity.rs.
    #[test]
    fn identity_proofs() {
        assert_eq!(
            identity_proof("key", "0123456789abcdef", "192.168.1.20:8740"),
            "j-EUA5O0uYHPICkZepY1BbNFEEqifRsaDlPkaYiHwH4"
        );
        let (a, b) = (make_key("words", "salt", 2), make_key("others", "salt", 2));
        assert_ne!(identity_key(&a, "x"), identity_key(&a, "y"));
        assert_ne!(identity_key(&a, "x"), identity_key(&b, "x"));
    }

    #[test]
    fn grants() {
        let read = Grant::level(scmon_model::Level::Read);
        assert!(read.allows_read("player/vitals"));
        assert!(!read.allows("vehicle.power.write") && !read.full());
        let one = Grant {
            token: Some("t".into()),
            scopes: vec!["vehicle.read".into()],
        };
        assert!(one.allows_read("vehicle/shields") && !one.allows_read("wallet"));
    }

    #[test]
    fn pkce_and_redirects() {
        // RFC 7636 appendix B.
        assert_eq!(
            challenge_of("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(
            with_query("http://127.0.0.1:5/cb", &[("code", "a b"), ("state", "x")]),
            "http://127.0.0.1:5/cb?code=a%20b&state=x"
        );
        assert_eq!(
            with_query("http://h/cb?x=1", &[("code", "c")]),
            "http://h/cb?x=1&code=c"
        );
    }

    #[test]
    fn requests_wait_and_codes_trade_once() {
        let access = Access::default();
        let ip: IpAddr = [127, 0, 0, 1].into();
        let verifier = "v".repeat(43);
        let id = access
            .request(
                "tool",
                "Tool",
                "http://127.0.0.1:9/cb",
                vec!["wallet.read".into()],
                Some("s1".into()),
                &challenge_of(&verifier),
                ip,
            )
            .unwrap();
        assert_eq!(access.state(&id).unwrap().status, "pending");
        assert_eq!(access.waiting().unwrap().id, id);
        access.decide(&id, None);
        let state = access.state(&id).unwrap();
        assert_eq!(state.status, "denied");
        assert_eq!(
            state.redirect.as_deref(),
            Some("http://127.0.0.1:9/cb?error=access_denied&state=s1")
        );
        assert!(access.waiting().is_none());
        for _ in 0..MAX_PENDING {
            let n = random_hex(4);
            access
                .request(&n, "", "http://127.0.0.1/cb", vec![], None, "c", ip)
                .unwrap();
        }
        assert!(
            access
                .request("one more", "", "http://127.0.0.1/cb", vec![], None, "c", ip)
                .is_err()
        );
    }
}
