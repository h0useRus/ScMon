//! Checks that the ScMon that gave a token answers before the token is sent: on another network,
//! or after a new DHCP lease, its address may be another computer's. ScMon gave a key of this
//! token's own with it; asked with a random number, it answers with an HMAC made with that key
//! over the number and the address it was reached at. A computer in between that passes the
//! question on to the real ScMon gets a proof for the real one's address, not its own.

use std::net::{SocketAddr, ToSocketAddrs};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;

use crate::Error;

/// Whether `proof` answers `nonce` for `address` (constant time).
fn proves(key: &str, nonce: &str, address: &str, proof: &str) -> bool {
    let Ok(proof) = B64.decode(proof) else {
        return false;
    };
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(key.as_bytes()).expect("any key length");
    mac.update(format!("scmon identity\n{nonce}\n{address}").as_bytes());
    mac.verify_slice(&proof).is_ok()
}

/// Where to ask and then send the token. A name is looked up here once and for all: looked up
/// again for the next request, it could lead to another computer than the one that proved itself.
/// With HTTPS the certificate vouches for the name.
fn targets(base: &str) -> Vec<String> {
    let Some(rest) = base.strip_prefix("http://") else {
        return vec![base.to_string()];
    };
    let host = rest.split(['/', '?']).next().unwrap_or("");
    let path = &rest[host.len()..];
    let found = host
        .to_socket_addrs()
        .or_else(|_| format!("{host}:80").to_socket_addrs());
    let mut found: Vec<SocketAddr> = found.map(Iterator::collect).unwrap_or_default();
    // ScMon listens on IPv4.
    found.sort_by_key(SocketAddr::is_ipv6);
    found.iter().map(|a| format!("http://{a}{path}")).collect()
}

/// Whether ScMon, reached at `target`, may name `address` as its own.
fn reached(target: &str, address: &str) -> bool {
    let Some(rest) = target.strip_prefix("http://") else {
        // Behind a proxy with a certificate: ScMon sees the proxy's side.
        return true;
    };
    let host = rest.split('/').next().unwrap_or("");
    // Debug builds in the Android emulator: this address is the computer's 127.0.0.1.
    let emulator = cfg!(debug_assertions)
        && host
            .strip_prefix("10.0.2.2:")
            .is_some_and(|port| address == format!("127.0.0.1:{port}"));
    host == address || emulator
}

/// The address of the ScMon at `base` that gave `token` and its identity key `key`, to be used
/// for the request with the token. [`Error::Unproven`]: it is another one, or no longer knows
/// the token.
pub fn prove(agent: &ureq::Agent, base: &str, token: &str, key: &str) -> Result<String, Error> {
    let mut last = Error::Unreachable("no such computer".into());
    for target in targets(base) {
        match check(agent, &target, token, key) {
            Ok(()) => return Ok(target),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The id (`jti`) of a token from ScMon.
fn token_id(token: &str) -> Option<String> {
    let body = B64.decode(token.split('.').nth(1)?).ok()?;
    let claims: Value = serde_json::from_slice(&body).ok()?;
    claims["jti"].as_str().map(str::to_string)
}

fn check(agent: &ureq::Agent, base: &str, token: &str, key: &str) -> Result<(), Error> {
    let id = token_id(token).ok_or(Error::Unproven)?;
    let nonce = crate::oauth::random(24)?;
    let mut r = agent
        .get(format!("{base}/oauth/identity"))
        .query("token_id", &id)
        .query("nonce", &nonce)
        .config()
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .call()
        .map_err(|e| Error::Unreachable(e.to_string()))?;
    match r.status().as_u16() {
        200 => {}
        // ScMon does not know the game's passphrase yet and cannot check tokens: later.
        503 => return Err(Error::Unreachable("SC Monitor is not ready".into())),
        _ => return Err(Error::Unproven),
    }
    let v: Value = r.body_mut().read_json().map_err(|_| Error::Unproven)?;
    let (address, proof) = (
        v["address"].as_str().unwrap_or(""),
        v["proof"].as_str().unwrap_or(""),
    );
    if reached(base, address) && proves(key, &nonce, address, proof) {
        Ok(())
    } else {
        Err(Error::Unproven)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn proof(key: &str, nonce: &str, address: &str) -> String {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key.as_bytes()).unwrap();
        mac.update(format!("scmon identity\n{nonce}\n{address}").as_bytes());
        B64.encode(mac.finalize().into_bytes())
    }

    /// The same numbers as in ScMon's access.rs.
    #[test]
    fn known_proof() {
        let p = "j-EUA5O0uYHPICkZepY1BbNFEEqifRsaDlPkaYiHwH4";
        assert_eq!(proof("key", "0123456789abcdef", "192.168.1.20:8740"), p);
        assert!(proves("key", "0123456789abcdef", "192.168.1.20:8740", p));
        assert!(!proves("key", "0123456789abcdef", "192.168.1.66:8740", p));
        assert!(!proves("other", "0123456789abcdef", "192.168.1.20:8740", p));
        assert!(!proves("key", "0123456789abcdeg", "192.168.1.20:8740", p));
    }

    #[test]
    fn names_are_looked_up_once() {
        let one = |s: &str| vec![s.to_string()];
        assert_eq!(
            targets("http://192.168.1.20:8740"),
            one("http://192.168.1.20:8740")
        );
        assert_eq!(
            targets("http://192.168.1.20/x"),
            one("http://192.168.1.20:80/x")
        );
        assert_eq!(
            targets("https://scmon.example/x"),
            one("https://scmon.example/x")
        );
        assert!(targets("http://localhost:9").contains(&"http://127.0.0.1:9".to_string()));
        assert!(reached("http://192.168.1.20:8740", "192.168.1.20:8740"));
        assert!(!reached("http://192.168.1.66:8740", "192.168.1.20:8740"));
        assert!(reached("https://scmon.example", "127.0.0.1:8740"));
    }

    /// A server that answers one request with `answer(nonce, its own address)` and says what
    /// it was sent.
    fn serve(
        answer: impl FnOnce(&str, &str) -> (u16, String) + Send + 'static,
    ) -> (String, std::thread::JoinHandle<String>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap().to_string();
        let base = format!("http://{address}");
        let t = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let mut sent = String::new();
            let mut lines = BufReader::new(s.try_clone().unwrap());
            while lines.read_line(&mut sent).unwrap() > 2 {}
            let nonce = sent.split("nonce=").nth(1).unwrap();
            let nonce = nonce.split([' ', '&']).next().unwrap();
            let (status, body) = answer(nonce, &address);
            let n = body.len();
            let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {n}\r\n\r\n");
            s.write_all((head + &body).as_bytes()).unwrap();
            sent
        });
        (base, t)
    }

    fn ask(answer: impl FnOnce(&str, &str) -> (u16, String) + Send + 'static) -> Result<(), Error> {
        let token = format!("h.{}.secret", B64.encode(br#"{"jti":"abc"}"#));
        let (base, t) = serve(answer);
        let r = prove(&ureq::Agent::new_with_defaults(), &base, &token, "key");
        if let Ok(target) = &r {
            assert_eq!(target, &base);
        }
        let sent = t.join().unwrap();
        assert!(sent.contains("token_id=abc"));
        // Not the token, nor a header with it.
        assert!(!sent.contains("secret") && !sent.to_lowercase().contains("authorization"));
        r.map(|_| ())
    }

    fn json(address: &str, proof: &str) -> (u16, String) {
        let v = serde_json::json!({ "address": address, "proof": proof });
        (200, v.to_string())
    }

    #[test]
    fn only_the_scmon_that_gave_the_token_passes() {
        assert_eq!(ask(|n, a| json(a, &proof("key", n, a))), Ok(()));
        // Another computer: a wrong key, no answer to the question, not even a ScMon.
        assert_eq!(
            ask(|n, a| json(a, &proof("guess", n, a))),
            Err(Error::Unproven)
        );
        assert_eq!(ask(|_, a| json(a, "")), Err(Error::Unproven));
        assert_eq!(ask(|_, _| (404, "{}".into())), Err(Error::Unproven));
        assert_eq!(ask(|_, _| (200, "hello".into())), Err(Error::Unproven));
        // Passed on to the real one: its proof is for its own address.
        let real = "192.168.1.20:8740";
        assert_eq!(
            ask(move |n, _| json(real, &proof("key", n, real))),
            Err(Error::Unproven)
        );
        assert_eq!(
            ask(move |n, a| json(a, &proof("key", n, real))),
            Err(Error::Unproven)
        );
        // The real one, not ready.
        assert!(matches!(
            ask(|_, _| (503, "{}".into())),
            Err(Error::Unreachable(_))
        ));
    }
}
