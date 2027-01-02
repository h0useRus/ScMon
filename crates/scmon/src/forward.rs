//! Forwarding the telemetry to a remote site: JSON batches by HTTP POST, or frames over one
//! WebSocket connection. Messages from the remote side are only logged (no remote control).

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scmon_model::{ForwardMode, ForwardingSettings, LinkStatus, RESOURCES};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::hub::Hub;
use crate::resources::View;

const SCHEMA_VERSION: u32 = 1;

fn update(hub: &Hub, f: impl FnOnce(&mut scmon_model::ForwardingStatus)) {
    f(&mut hub.forwarding.write().unwrap_or_else(|e| e.into_inner()));
}

/// Whether a payload should go out now.
fn should_send(hub: &Hub, cfg: &ForwardingSettings) -> bool {
    !hub.forwarding_paused.load(Ordering::Relaxed)
        && (!cfg.only_when_connected || hub.status.borrow().status == LinkStatus::Green)
}

/// One message: the selected resources and the events since the last one.
pub fn payload(hub: &Hub, cfg: &ForwardingSettings, kind: &str, last_seq: &mut u64) -> Value {
    let view = View::new(hub);
    let wanted: Vec<&str> = if cfg.resources.is_empty() {
        RESOURCES
            .iter()
            .copied()
            .filter(|r| !matches!(*r, "system/forwarding" | "system/screens"))
            .collect()
    } else {
        cfg.resources.iter().map(String::as_str).collect()
    };
    let mut resources = serde_json::Map::new();
    for r in wanted {
        if let Some(v) = view.get(r) {
            resources.insert(r.to_string(), v);
        }
    }
    let events = hub.recent_events(200, Some(*last_seq));
    if let Some(e) = events.last() {
        *last_seq = e.seq;
    }
    json!({
        "type": kind,
        "schema_version": SCHEMA_VERSION,
        "source": {
            "app": "ScMon",
            "version": crate::VERSION,
            "channel": view.client.channel,
            "game_version": view.client.version,
            "game_build": view.client.build,
        },
        "sent_at_unix_ms": crate::now_ms(),
        "status": view.status.status,
        "resources": resources,
        "events": events,
    })
}

pub async fn run(hub: Arc<Hub>) {
    let mut settings = hub.settings.subscribe();
    loop {
        let cfg = settings.borrow_and_update().forwarding.clone();
        let osc = settings.borrow().osc.enabled;
        update(&hub, |s| {
            s.enabled = cfg.enabled;
            s.osc_enabled = osc;
            s.connected = false;
            s.failed = 0;
            s.last_error = None;
        });
        if !cfg.enabled || cfg.url.trim().is_empty() {
            if settings.changed().await.is_err() {
                return;
            }
            continue;
        }
        log::info!("forwarding to {} ({:?})", cfg.url, cfg.mode);
        let work = async {
            match cfg.mode {
                ForwardMode::HttpPost => http(&hub, &cfg).await,
                ForwardMode::WebSocket => websocket(&hub, &cfg).await,
            }
        };
        let mut watch = settings.clone();
        let current = cfg.clone();
        let changed = async move {
            loop {
                if watch.changed().await.is_err() {
                    return;
                }
                if watch.borrow_and_update().forwarding != current {
                    return;
                }
            }
        };
        let gave_up = tokio::select! {
            _ = work => true,
            _ = changed => false,
        };
        if gave_up {
            // The work ended by itself (bad URL...): wait instead of spinning.
            let _ = tokio::time::timeout(Duration::from_secs(5), settings.changed()).await;
        }
    }
}

fn headers(cfg: &ForwardingSettings) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if !cfg.token.is_empty() {
        out.push(("Authorization".into(), format!("Bearer {}", cfg.token)));
    }
    for h in &cfg.headers {
        if let Some((k, v)) = h.split_once(':') {
            out.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

fn interval(cfg: &ForwardingSettings) -> Duration {
    Duration::from_millis(cfg.interval_ms.clamp(50, 600_000))
}

async fn http(hub: &Hub, cfg: &ForwardingSettings) {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent(concat!("ScMon/", env!("SCMON_VERSION")))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            update(hub, |s| s.last_error = Some(e.to_string()));
            return;
        }
    };
    let mut last_seq = hub.recent_events(1, None).last().map_or(0, |e| e.seq);
    let mut backoff = Duration::ZERO;
    loop {
        tokio::time::sleep(interval(cfg).max(backoff)).await;
        if !should_send(hub, cfg) {
            continue;
        }
        let body = payload(hub, cfg, "telemetry.batch", &mut last_seq);
        let mut req = client.post(&cfg.url).json(&body);
        for (k, v) in headers(cfg) {
            req = req.header(k, v);
        }
        match req.send().await.and_then(|r| r.error_for_status()) {
            Ok(_) => {
                backoff = Duration::ZERO;
                update(hub, |s| {
                    s.sent += 1;
                    s.failed = 0;
                    s.connected = true;
                    s.last_error = None;
                });
            }
            Err(e) => {
                backoff = (backoff * 2).clamp(Duration::from_secs(1), Duration::from_secs(30));
                log::warn!("forwarding POST failed: {e}");
                update(hub, |s| {
                    s.failed += 1;
                    s.connected = false;
                    s.last_error = Some(e.to_string());
                });
            }
        }
    }
}

async fn websocket(hub: &Hub, cfg: &ForwardingSettings) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let mut request = match cfg.url.as_str().into_client_request() {
            Ok(r) => r,
            Err(e) => {
                update(hub, |s| {
                    s.failed += 1;
                    s.last_error = Some(format!("bad URL: {e}"));
                });
                return;
            }
        };
        for (k, v) in headers(cfg) {
            if let (Ok(k), Ok(v)) = (
                k.parse::<tokio_tungstenite::tungstenite::http::HeaderName>(),
                v.parse(),
            ) {
                request.headers_mut().insert(k, v);
            }
        }
        match tokio_tungstenite::connect_async(request).await {
            Ok((socket, _)) => {
                log::info!("forwarding WebSocket connected");
                backoff = Duration::from_secs(1);
                update(hub, |s| {
                    s.connected = true;
                    s.failed = 0;
                    s.last_error = None;
                });
                let (mut tx, mut rx) = socket.split();
                let mut last_seq = hub.recent_events(1, None).last().map_or(0, |e| e.seq);
                let mut tick = tokio::time::interval(interval(cfg));
                let error = loop {
                    tokio::select! {
                        _ = tick.tick() => {
                            if !should_send(hub, cfg) { continue; }
                            let body = payload(hub, cfg, "telemetry.frame", &mut last_seq);
                            if let Err(e) = tx.send(Message::Text(body.to_string().into())).await {
                                break e.to_string();
                            }
                            update(hub, |s| s.sent += 1);
                        }
                        msg = rx.next() => match msg {
                            Some(Ok(Message::Text(t))) => log::debug!("forwarding peer says: {t}"),
                            Some(Ok(Message::Close(_))) | None => break "closed by the remote side".into(),
                            Some(Err(e)) => break e.to_string(),
                            _ => {}
                        }
                    }
                };
                log::warn!("forwarding WebSocket lost: {error}");
                update(hub, |s| {
                    s.connected = false;
                    s.failed += 1;
                    s.last_error = Some(error);
                });
            }
            Err(e) => {
                log::warn!("forwarding WebSocket connect failed: {e}");
                update(hub, |s| {
                    s.connected = false;
                    s.failed += 1;
                    s.last_error = Some(e.to_string());
                });
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_filters_resources() {
        let hub = Hub::new(Default::default());
        let cfg = ForwardingSettings {
            resources: vec!["wallet".into(), "vehicle/flight".into()],
            ..Default::default()
        };
        let mut seq = 0;
        let p = payload(&hub, &cfg, "telemetry.batch", &mut seq);
        let res = p["resources"].as_object().unwrap();
        assert_eq!(res.len(), 2);
        assert_eq!(p["schema_version"], 1);
        assert_eq!(p["type"], "telemetry.batch");
    }

    #[test]
    fn headers_from_settings() {
        let cfg = ForwardingSettings {
            token: "abc".into(),
            headers: vec!["X-Pilot: me".into(), "broken".into()],
            ..Default::default()
        };
        let h = headers(&cfg);
        assert_eq!(h[0], ("Authorization".into(), "Bearer abc".into()));
        assert_eq!(h[1], ("X-Pilot".into(), "me".into()));
        assert_eq!(h.len(), 2);
    }
}
