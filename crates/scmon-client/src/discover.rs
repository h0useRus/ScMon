//! Finds the ScMon computers on the local network (scmon_model::discovery).

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use scmon_model::{DISCOVERY_ASK, DISCOVERY_PORT, Hello};

/// A ScMon that answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The computer's name.
    pub name: String,
    /// The API's address, ready for [`crate::Client`].
    pub url: String,
    pub version: String,
}

/// This device's addresses on its local networks. Not the one of the default route: with a VPN
/// on, that is the tunnel's. Tunnels and mobile data cannot broadcast, Wi-Fi and Ethernet can.
#[cfg(target_os = "android")]
fn own_addresses() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs makes the list, read only until freeifaddrs; an address of family
    // AF_INET is a sockaddr_in.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut next = list;
        while let Some(i) = next.as_ref() {
            next = i.ifa_next;
            let flags = i.ifa_flags as libc::c_int;
            let usable = flags & libc::IFF_UP != 0
                && flags & libc::IFF_BROADCAST != 0
                && flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) == 0;
            if !usable || i.ifa_addr.is_null() {
                continue;
            }
            if libc::c_int::from((*i.ifa_addr).sa_family) == libc::AF_INET {
                let a = i.ifa_addr.cast::<libc::sockaddr_in>().read_unaligned();
                let ip = Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr));
                if (ip.is_private() || ip.is_link_local()) && !out.contains(&ip) {
                    out.push(ip);
                }
            }
        }
        libc::freeifaddrs(list);
    }
    out
}

/// Only phones and tablets search; elsewhere the default route's address does. Nothing is
/// sent: connecting a UDP socket only picks the network it would use.
#[cfg(not(target_os = "android"))]
fn own_addresses() -> Vec<Ipv4Addr> {
    let route = || {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
        match s.local_addr().ok()?.ip() {
            std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Some(ip),
            _ => None,
        }
    };
    route().into_iter().collect()
}

/// Asks everyone for `wait`. By broadcast, and each address of the own /24 on its own: many
/// Wi-Fi access points do not pass broadcasts on to the wired computers.
pub fn discover(wait: Duration) -> std::io::Result<Vec<Found>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
    let ask = |ip: Ipv4Addr| {
        let _ = socket.send_to(DISCOVERY_ASK, (ip, DISCOVERY_PORT));
    };
    ask(Ipv4Addr::BROADCAST);
    for own in own_addresses() {
        let [a, b, c, _] = own.octets();
        for d in 1..=255 {
            ask(Ipv4Addr::new(a, b, c, d));
            // A few at a time: a burst of 255 overruns the queue of unresolved addresses.
            if d % 16 == 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    let started = Instant::now();
    let mut again = true;
    let mut found: Vec<Found> = Vec::new();
    let mut buf = [0u8; 1024];
    while started.elapsed() < wait {
        if again && started.elapsed() > wait / 2 {
            again = false;
            ask(Ipv4Addr::BROADCAST);
        }
        if let Ok((n, from)) = socket.recv_from(&mut buf)
            && let Some(f) = answer(&buf[..n], from)
            && !found.contains(&f)
        {
            found.push(f);
        }
    }
    found.sort_by(|a, b| (&a.name, &a.url).cmp(&(&b.name, &b.url)));
    Ok(found)
}

fn answer(data: &[u8], from: SocketAddr) -> Option<Found> {
    let hello = Hello::parse(data)?;
    // Shown as it is: no control characters, not endless.
    let clean = |s: &str, n| s.chars().filter(|c| !c.is_control()).take(n).collect();
    Some(Found {
        name: clean(&hello.name, 40),
        url: format!("http://{}", SocketAddr::new(from.ip(), hello.port)),
        version: clean(&hello.version, 24),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_answers() {
        let from: SocketAddr = "192.168.1.20:8740".parse().unwrap();
        let hello = Hello::new("GAMING-PC\n".into(), 9000, "0.3.0");
        let f = answer(&serde_json::to_vec(&hello).unwrap(), from).unwrap();
        assert_eq!(f.name, "GAMING-PC");
        assert_eq!(f.url, "http://192.168.1.20:9000");
        assert_eq!(answer(b"{\"app\":\"other\"}", from), None);
        assert_eq!(answer(DISCOVERY_ASK, from), None);
    }
}
