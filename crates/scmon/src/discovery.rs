//! Answers ScCoPilot's search on the local network (see scmon_model::discovery), only while
//! "allow access from the local network" is on.

use std::net::{IpAddr, Ipv4Addr, UdpSocket as StdSocket};
use std::sync::Arc;
use std::time::Duration;

use scmon_model::{DISCOVERY_ASK, DISCOVERY_PORT, Hello};
use tokio::net::UdpSocket;

use crate::hub::Hub;

/// Only the own network gets an answer: private, link-local and loopback addresses.
fn near(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

/// Where "local network" listens: every interface. A debug build with `SCMON_LAN_LOOPBACK` set
/// stays on this computer, for tests with the Android emulator (which reaches it at 10.0.2.2)
/// without the Windows firewall asking.
pub fn lan_bind() -> Ipv4Addr {
    if cfg!(debug_assertions) && std::env::var_os("SCMON_LAN_LOOPBACK").is_some() {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    }
}

pub async fn run(hub: Arc<Hub>) {
    let mut settings = hub.settings.subscribe();
    let name = sysinfo::System::host_name().unwrap_or_else(|| "ScMon".into());
    loop {
        let api = settings.borrow_and_update().api.clone();
        if !api.allow_lan {
            if settings.changed().await.is_err() {
                return;
            }
            continue;
        }
        let socket = match UdpSocket::bind((lan_bind(), DISCOVERY_PORT)).await {
            Ok(s) => s,
            Err(e) => {
                // Only the search is lost: the address can still be typed.
                log::warn!("discovery port {DISCOVERY_PORT} unavailable: {e}");
                let _ = tokio::time::timeout(Duration::from_secs(30), settings.changed()).await;
                continue;
            }
        };
        let hello = Hello::new(name.clone(), api.port, crate::VERSION);
        let answer = serde_json::to_vec(&hello).unwrap_or_default();
        let mut buf = [0u8; 64];
        loop {
            tokio::select! {
                got = socket.recv_from(&mut buf) => match got {
                    Ok((n, from)) if &buf[..n] == DISCOVERY_ASK && near(from.ip()) => {
                        let _ = socket.send_to(&answer, from).await;
                    }
                    Ok(_) => {}
                    // Windows reports an earlier answer nobody took, or a datagram too long.
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                },
                changed = settings.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if settings.borrow_and_update().api != api {
                        break;
                    }
                }
            }
        }
    }
}

/// This computer's address on the local network, for typing it in on a phone. Nothing is sent:
/// connecting a UDP socket only picks the network it would use.
pub fn lan_address() -> Option<IpAddr> {
    let s = StdSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_only_the_own_network() {
        for ip in ["192.168.1.5", "10.0.0.2", "172.16.4.4", "127.0.0.1"] {
            assert!(near(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "2001:db8::1"] {
            assert!(!near(ip.parse().unwrap()), "{ip}");
        }
    }
}
