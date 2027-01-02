#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! ScMon: Star Citizen telemetry gateway. Sits in the tray, connects to the game's local
//! telemetry service and serves it as a REST/SSE/WebSocket API with an OpenAPI document,
//! forwards it to a remote site and bridges it to OSC.

mod access;
mod api;
mod app;
mod commands;
mod dashboards;
mod derive;
mod detect;
mod discovery;
mod error;
mod forward;
mod game;
mod gamelog;
mod hub;
mod icon_art;
mod logfile;
mod map;
mod messages;
mod osc;
mod overlay;
mod pc;
mod platform;
mod resources;
mod scan;
mod screens;
mod settings;
mod shards;
mod ships;
mod stage;
mod status;
mod sticks;
mod tray;
mod update;
mod usage;

use std::sync::Arc;

use crate::game::GameLink;
use crate::hub::Hub;

pub mod pb {
    #![allow(clippy::all, clippy::pedantic)]
    tonic::include_proto!("sc.game.telemetry.v1");
}

pub const APP_NAME: &str = "SC Monitor";
pub const VERSION: &str = env!("SCMON_VERSION");

/// The built-in UI languages.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", include_str!("../../../lang/scmon/en.ftl")),
    ("ru", include_str!("../../../lang/scmon/ru.ftl")),
];

/// Started at logon: only the tray icon, no window.
pub const MINIMIZED_ARG: &str = "--minimized";

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Checks, saves and applies new settings (the window, `/system/config`).
pub fn apply_settings(hub: &Hub, mut next: scmon_model::Settings) -> Result<(), String> {
    next.game.passphrase = game::parse_passphrase(&next.game.passphrase)?.unwrap_or_default();
    next.overlay = next.overlay.checked()?;
    next.messages.volume = next.messages.volume.min(100);
    if next.api.port == 0 {
        return Err("the API port cannot be 0".into());
    }
    if next.forwarding.enabled {
        let url = next.forwarding.url.trim();
        let ok = match next.forwarding.mode {
            scmon_model::ForwardMode::HttpPost => {
                url.starts_with("http://") || url.starts_with("https://")
            }
            scmon_model::ForwardMode::WebSocket => {
                url.starts_with("ws://") || url.starts_with("wss://")
            }
        };
        if !ok {
            return Err(
                "the forwarding URL does not match the mode (http(s):// or ws(s)://)".into(),
            );
        }
    }
    let _saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    // Tokens change only through `update_access`: a window's older draft keeps them as saved.
    let previous = hub.settings();
    next.access = previous.access.clone();
    if previous.general.autostart != next.general.autostart
        && let Err(e) = platform::set_autostart(next.general.autostart, MINIMIZED_ARG)
    {
        log::warn!("autostart: {e}");
    }
    logfile::set_level(next.general.log_level);
    settings::save(&next)?;
    hub.settings.send_replace(next);
    Ok(())
}

/// One settings change at a time (the window, the API, token requests).
static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Changes the access settings (tokens, local access) alone, saved at once.
pub fn update_access(
    hub: &Hub,
    change: impl FnOnce(&mut scmon_model::AccessSettings),
) -> Result<(), String> {
    let _saving = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    let mut next = hub.settings();
    change(&mut next.access);
    settings::save(&next)?;
    hub.settings.send_replace(next);
    Ok(())
}

/// The background part: game detection, the gRPC link, status, API, forwarding, OSC.
fn start_core(hub: Arc<Hub>, link: Arc<GameLink>) {
    let spawned = std::thread::Builder::new()
        .name("scmon-core".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("scmon-rt")
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    log::error!("tokio runtime: {e}");
                    return;
                }
            };
            rt.block_on(async move {
                tokio::spawn(detect::run(hub.clone()));
                tokio::spawn(game::run(hub.clone(), link.clone()));
                tokio::spawn(status::run(hub.clone()));
                tokio::spawn(stage::run(hub.clone()));
                tokio::spawn(forward::run(hub.clone()));
                tokio::spawn(discovery::run(hub.clone()));
                tokio::spawn(osc::run(hub.clone(), link.clone()));
                api::run(api::Ctx { hub, link }).await;
            });
        });
    if let Err(e) = spawned {
        log::error!("core thread: {e}");
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--render-icons") {
        let dir = args.get(i + 1).map_or(".", String::as_str);
        match tray::render_icons(std::path::Path::new(dir)) {
            Ok(n) => println!("{n} icons written to {dir}"),
            Err(e) => eprintln!("{e}"),
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--openapi") {
        println!(
            "{}",
            serde_json::to_string_pretty(&api::openapi()).unwrap_or_default()
        );
        return Ok(());
    }
    // A restart after an update: the old copy first lets go of the single-instance lock.
    update::wait_for_previous(&args);
    let (settings, bad) = settings::load();
    let Some(instance) = platform::claim_instance() else {
        return Ok(());
    };
    update::cleanup();
    logfile::init(settings.general.log_level);
    let hub = Arc::new(Hub::new(settings.clone()));
    if let Some(e) = bad {
        log::warn!("{e}");
    }
    let link = Arc::new(GameLink::new());
    start_core(hub.clone(), link);
    messages::start(hub.clone());
    scan::start(hub.clone());
    shards::start(hub.clone());
    pc::start(hub.clone());

    if args.iter().any(|a| a == "--headless") {
        // No window, no tray: for servers and tests.
        loop {
            std::thread::park();
        }
    }

    let minimized = args.iter().any(|a| a == MINIMIZED_ARG);
    let icon = tray::window_icon();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            // Every page but Messages fits without scrolling, in both languages.
            .with_inner_size([820.0, 700.0])
            .with_min_inner_size([560.0, 420.0])
            .with_visible(!minimized)
            // The overlay's windows take this window's GL config: they need one with alpha.
            // This window's own panels cover all of it.
            .with_transparent(true)
            .with_icon(icon),
        // Built together with ScCoPilot, eframe has both renderers.
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(app::ScMonApp::new(cc, hub, instance, minimized)))),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn issue_link_carries_the_version() {
        let url = crate::app::new_issue_url();
        assert!(
            url.starts_with("https://github.com/h0useRus/ScMon/issues/new?body=SC%20Monitor%20")
        );
        assert!(!url.contains(' ') && !url.contains('\n'));
    }

    #[test]
    fn every_language_has_every_english_key() {
        assert_eq!(gob_i18n::check_complete(super::LANGUAGES), Ok(()));
    }

    /// Every key the window passes to `tr` as a literal is in en.ftl.
    #[test]
    fn english_has_every_key_the_code_uses() {
        let en = super::LANGUAGES[0].1;
        let defined: std::collections::HashSet<&str> = en
            .lines()
            .filter_map(|l| l.split_once(" ="))
            .map(|(k, _)| k.trim())
            .collect();
        let text = [
            include_str!("app.rs"),
            include_str!("app/access.rs"),
            include_str!("app/messages.rs"),
            include_str!("app/overlay.rs"),
            include_str!("update.rs"),
        ]
        .concat();
        let mut missing = Vec::new();
        for (at, _) in text.match_indices("tr(\"") {
            let rest = &text[at + 4..];
            let key = &rest[..rest.find('"').unwrap()];
            if !defined.contains(key) {
                missing.push(key);
            }
        }
        assert!(missing.is_empty(), "keys missing in en.ftl: {missing:?}");
        // The Messages page puts these together.
        for (group, list) in scmon_model::Message::GROUPS {
            assert!(defined.contains(&*format!("message-group-{group}")));
            for m in list {
                let key = format!("message-{}", m.id().replace('_', "-"));
                assert!(defined.contains(&*key), "{key} is missing in en.ftl");
            }
        }
    }
}
