//! The four states of the tray icon, recomputed twice a second.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use scmon_model::{LinkStatus, SystemStatus};

use crate::hub::Hub;

/// Frames must have come within this long for "green".
const FRESH: Duration = Duration::from_secs(5);

pub struct Inputs<'a> {
    pub game_running: bool,
    pub connected: bool,
    pub last_frame_age: Option<Duration>,
    pub link_error: Option<&'a str>,
    pub local_error: Option<&'a str>,
    pub forwarding_error: Option<&'a str>,
}

/// (status, reason).
pub fn classify(i: &Inputs) -> (LinkStatus, Option<String>) {
    if let Some(e) = i.local_error.or(i.link_error).or(i.forwarding_error) {
        return (LinkStatus::Red, Some(e.to_string()));
    }
    let flowing = i.connected && i.last_frame_age.is_some_and(|a| a <= FRESH);
    if flowing {
        (LinkStatus::Green, None)
    } else if i.game_running {
        let why = if i.connected {
            "connected, waiting for telemetry frames (is the character spawned?)"
        } else {
            "game running, no telemetry link"
        };
        (LinkStatus::Blue, Some(why.to_string()))
    } else {
        (LinkStatus::Gray, Some("game not running".to_string()))
    }
}

pub async fn run(hub: Arc<Hub>) {
    let mut last = (Instant::now(), 0u64);
    let mut rate = 0f32;
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let total = hub.frames_total.load(Ordering::Relaxed);
        let dt = last.0.elapsed().as_secs_f32();
        if dt > 0.0 {
            let now_rate = (total - last.1) as f32 / dt;
            rate = if rate == 0.0 {
                now_rate
            } else {
                rate * 0.6 + now_rate * 0.4
            };
        }
        last = (Instant::now(), total);

        let link = hub.link();
        let client = hub.client();
        let settings = hub.settings();
        let local = hub
            .local_error
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let fwd = hub
            .forwarding
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        // Forwarding counts as an error only once it keeps failing.
        let fwd_error = (fwd.enabled && fwd.failed >= 3 && !fwd.connected)
            .then(|| fwd.last_error.clone())
            .flatten()
            .map(|e| format!("forwarding: {e}"));
        let inputs = Inputs {
            // Taken for running only while its switch can be seen, as in detect.rs.
            game_running: client.running
                || settings.game.assume_running && settings.general.developer,
            connected: link.connected,
            last_frame_age: link.last_frame.map(|t| t.elapsed()),
            link_error: link.error.as_deref(),
            local_error: local.as_deref(),
            forwarding_error: fwd_error.as_deref(),
        };
        let (status, reason) = classify(&inputs);
        let flowing = status == LinkStatus::Green;
        let next = SystemStatus {
            status,
            reason,
            // One of another channel than the chosen one runs all the same.
            game_running: inputs.game_running || hub.game_alive.load(Ordering::Relaxed),
            telemetry_connected: link.connected,
            frame_rate_hz: if flowing {
                (rate * 100.0).round() / 100.0
            } else {
                0.0
            },
            frames_total: total,
            uptime_s: hub.started.elapsed().as_secs(),
            version: crate::VERSION.to_string(),
            units: settings.general.units,
        };
        hub.update_link(|l| l.rate_hz = next.frame_rate_hz);
        hub.status.send_if_modified(|cur| {
            let changed = cur.status != next.status
                || cur.reason != next.reason
                || cur.game_running != next.game_running
                || cur.frame_rate_hz != next.frame_rate_hz
                || cur.units != next.units
                || cur.uptime_s != next.uptime_s;
            if cur.status != next.status {
                log::info!("status {:?} ({:?})", next.status, next.reason);
            }
            *cur = next;
            changed
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> Inputs<'static> {
        Inputs {
            game_running: false,
            connected: false,
            last_frame_age: None,
            link_error: None,
            local_error: None,
            forwarding_error: None,
        }
    }

    #[test]
    fn four_states() {
        assert_eq!(classify(&inputs()).0, LinkStatus::Gray);
        let running = Inputs {
            game_running: true,
            ..inputs()
        };
        assert_eq!(classify(&running).0, LinkStatus::Blue);
        let flowing = Inputs {
            game_running: true,
            connected: true,
            last_frame_age: Some(Duration::from_millis(50)),
            ..inputs()
        };
        assert_eq!(classify(&flowing).0, LinkStatus::Green);
        let silent = Inputs {
            last_frame_age: Some(Duration::from_secs(9)),
            ..flowing
        };
        assert_eq!(classify(&silent).0, LinkStatus::Blue);
        let broken = Inputs {
            local_error: Some("port 8740 busy"),
            ..flowing
        };
        assert_eq!(
            classify(&broken),
            (LinkStatus::Red, Some("port 8740 busy".into()))
        );
    }
}
