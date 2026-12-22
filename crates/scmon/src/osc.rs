//! OSC bridge (UDP), for hosts without HTTP such as Joystick Gobloon's Lua scripts or Bitfocus
//! Companion.
//!
//! Out: the configured values every `1/rate_hz` s as `/scmon/<resource>/<field> <float>`
//! (scaled to 0..1 when a range is set; bools 0/1).
//! In (game 5.x): `/scmon/action/<name> [hold_ms]`, `/scmon/set/<resource>/<field> <value>`,
//! `/scmon/command/<resource>/<command>`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use rosc::{OscMessage, OscPacket, OscType};
use scmon_model::{OscMapping, OscSettings};
use serde_json::{Value, json};
use tokio::net::UdpSocket;

use crate::commands;
use crate::game::{self, GameLink};
use crate::hub::Hub;
use crate::resources::{View, split_path};

/// A JSON value as the float OSC sends; `None` for text and missing values.
pub fn scaled(value: &Value, m: &OscMapping) -> Option<f32> {
    let raw = match value {
        Value::Bool(b) => return Some(f32::from(u8::from(*b))),
        Value::Number(n) => n.as_f64()? as f32,
        _ => return None,
    };
    if (m.max - m.min).abs() < f32::EPSILON {
        Some(raw)
    } else {
        Some(((raw - m.min) / (m.max - m.min)).clamp(0.0, 1.0))
    }
}

pub fn address(m: &OscMapping) -> String {
    if m.address.trim().is_empty() {
        format!("/scmon/{}", m.path.trim_matches('/').replace('.', "/"))
    } else {
        m.address.trim().to_string()
    }
}

fn count(hub: &Hub, sent: bool) {
    let mut f = hub.forwarding.write().unwrap_or_else(|e| e.into_inner());
    if sent {
        f.osc_sent += 1;
    } else {
        f.osc_received += 1;
    }
}

pub async fn run(hub: Arc<Hub>, link: Arc<GameLink>) {
    let mut settings = hub.settings.subscribe();
    loop {
        let s = settings.borrow_and_update().clone();
        let osc = s.osc.clone();
        if !osc.enabled {
            if settings.changed().await.is_err() {
                return;
            }
            continue;
        }
        let lan = s.api.allow_lan && !s.api.token.is_empty();
        let work = async {
            tokio::join!(send(&hub, &osc), listen(&hub, &link, &osc, lan));
        };
        let mut watch = settings.clone();
        let current = osc.clone();
        let changed = async move {
            loop {
                if watch.changed().await.is_err() {
                    return;
                }
                let next = watch.borrow_and_update().clone();
                if next.osc != current || (next.api.allow_lan && !next.api.token.is_empty()) != lan
                {
                    return;
                }
            }
        };
        let gave_up = tokio::select! {
            _ = work => true,
            _ = changed => false,
        };
        if gave_up {
            // Both sides ended by themselves (port busy, bad target): wait instead of spinning.
            let _ = tokio::time::timeout(Duration::from_secs(5), settings.changed()).await;
        }
    }
}

async fn send(hub: &Hub, osc: &OscSettings) {
    let target: SocketAddr = match tokio::net::lookup_host(osc.target.trim()).await {
        Ok(mut addrs) => match addrs.next() {
            Some(a) => a,
            None => return,
        },
        Err(e) => {
            log::warn!("OSC target {}: {e}", osc.target);
            return;
        }
    };
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0").await else {
        return;
    };
    log::info!("OSC out to {target}");
    let hz = if osc.rate_hz.is_finite() {
        osc.rate_hz
    } else {
        10.0
    };
    let period = Duration::from_secs_f32(1.0 / hz.clamp(0.5, 60.0));
    let mut tick = tokio::time::interval(period);
    loop {
        tick.tick().await;
        let view = View::new(hub);
        for m in &osc.mappings {
            let Some(v) = view.value(&m.path).and_then(|v| scaled(&v, m)) else {
                continue;
            };
            let packet = OscPacket::Message(OscMessage {
                addr: address(m),
                args: vec![OscType::Float(v)],
            });
            if let Ok(buf) = rosc::encoder::encode(&packet)
                && socket.send_to(&buf, target).await.is_ok()
            {
                count(hub, true);
            }
        }
    }
}

async fn listen(hub: &Hub, link: &GameLink, osc: &OscSettings, lan: bool) {
    let ip = if lan { "0.0.0.0" } else { "127.0.0.1" };
    let socket = match UdpSocket::bind((ip, osc.listen_port)).await {
        Ok(s) => s,
        Err(e) => {
            log::warn!("OSC in on port {}: {e}", osc.listen_port);
            return;
        }
    };
    log::info!("OSC in on {ip}:{}", osc.listen_port);
    let mut buf = vec![0u8; rosc::decoder::MTU];
    loop {
        let Ok((n, _from)) = socket.recv_from(&mut buf).await else {
            continue;
        };
        let Ok((_, packet)) = rosc::decoder::decode_udp(&buf[..n]) else {
            continue;
        };
        let mut messages = Vec::new();
        flatten(packet, &mut messages);
        for msg in messages {
            count(hub, false);
            if let Err(e) = handle(hub, link, &msg).await {
                log::info!("OSC {}: {e}", msg.addr);
            }
        }
    }
}

fn flatten(p: OscPacket, out: &mut Vec<OscMessage>) {
    match p {
        OscPacket::Message(m) => out.push(m),
        OscPacket::Bundle(b) => b.content.into_iter().for_each(|p| flatten(p, out)),
    }
}

fn arg_f32(msg: &OscMessage) -> Option<f32> {
    match msg.args.first()? {
        OscType::Float(f) => Some(*f),
        OscType::Double(d) => Some(*d as f32),
        OscType::Int(i) => Some(*i as f32),
        OscType::Long(l) => Some(*l as f32),
        OscType::Bool(b) => Some(f32::from(u8::from(*b))),
        _ => None,
    }
}

/// The JSON body an OSC `set` stands for.
pub fn set_body(field: &str, msg: &OscMessage) -> Option<Value> {
    if field == "mode" {
        let mode = match msg.args.first()? {
            OscType::String(s) => s.to_lowercase(),
            _ => match arg_f32(msg)? as i32 {
                1 => "nav".into(),
                2 => "scm".into(),
                _ => return None,
            },
        };
        return Some(json!({ "mode": mode }));
    }
    // A press without arguments means "on".
    let on = arg_f32(msg).is_none_or(|v| v >= 0.5);
    Some(json!({ field: on }))
}

/// OSC sends no token: its commands count as a program on this computer without one, and run
/// only while those may do everything (ScMon's Access page).
async fn handle(hub: &Hub, link: &GameLink, msg: &OscMessage) -> Result<(), String> {
    if hub.settings().access.local != scmon_model::LocalAccess::Full {
        return Err("commands without a token are off (Access page)".into());
    }
    let addr = msg.addr.trim_end_matches('/');
    if let Some(name) = addr.strip_prefix("/scmon/action/") {
        if !hub.writable() {
            return Err("actions unsupported by this game client".into());
        }
        let hold = arg_f32(msg).filter(|h| *h >= 1.0).map(|h| h as u32);
        let r = game::trigger(hub, link, name, hold, false)
            .await
            .map_err(|e| e.to_string())?;
        log::debug!("OSC action {name}: {:?}", r.status);
        return Ok(());
    }
    if let Some(path) = addr.strip_prefix("/scmon/set/") {
        let (resource, field) = split_path(path).ok_or("unknown resource")?;
        let body = set_body(field, msg).ok_or("bad value")?;
        commands::patch(hub, link, resource, body)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    if let Some(cmd) = addr.strip_prefix("/scmon/command/") {
        let step = commands::command(cmd).ok_or("unknown command")?;
        commands::run(
            hub,
            link,
            json!({ "command": cmd }),
            vec![step],
            false,
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
        return Ok(());
    }
    Err("unknown address".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling() {
        let m = OscMapping {
            path: "vehicle/flight/speed_mps".into(),
            address: String::new(),
            min: 0.0,
            max: 1000.0,
        };
        assert_eq!(scaled(&json!(250.0), &m), Some(0.25));
        assert_eq!(scaled(&json!(5000), &m), Some(1.0));
        assert_eq!(scaled(&json!(true), &m), Some(1.0));
        assert_eq!(scaled(&json!("nav"), &m), None);
        assert_eq!(address(&m), "/scmon/vehicle/flight/speed_mps");
    }

    #[test]
    fn set_bodies() {
        let msg = |args| OscMessage {
            addr: String::new(),
            args,
        };
        assert_eq!(
            set_body("on", &msg(vec![OscType::Int(0)])),
            Some(json!({"on": false}))
        );
        assert_eq!(set_body("on", &msg(vec![])), Some(json!({"on": true})));
        assert_eq!(
            set_body("mode", &msg(vec![OscType::String("SCM".into())])),
            Some(json!({"mode": "scm"}))
        );
    }
}
