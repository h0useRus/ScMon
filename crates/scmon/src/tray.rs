//! The notification area icon: the emblem on a circle colored by the link status (gray: game
//! not running, blue: no telemetry, green: telemetry flows, red: error).
//!
//! It lives on its own thread with its own message loop (Win32, or GTK on Linux), so it keeps
//! updating while the settings window is hidden (eframe runs no frames then).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use scmon_model::LinkStatus;

use crate::hub::Hub;

const EMBLEM: &[u8] = include_bytes!("../../../assets/icon/emblem.png");

/// Background color per status.
pub fn color(status: LinkStatus) -> [u8; 3] {
    match status {
        LinkStatus::Gray => [0x6b, 0x77, 0x85],
        LinkStatus::Blue => [0x39, 0xa7, 0xff],
        LinkStatus::Green => [0x3f, 0xd0, 0x7a],
        LinkStatus::Red => [0xe5, 0x48, 0x4d],
    }
}

/// The RSI launcher's accent: the window and exe icon.
const ACCENT: [u8; 3] = [0x4f, 0xa3, 0xe0];

fn emblem() -> &'static image::RgbaImage {
    static E: OnceLock<image::RgbaImage> = OnceLock::new();
    E.get_or_init(|| {
        image::load_from_memory(EMBLEM)
            .expect("embedded emblem is a valid PNG")
            .to_rgba8()
    })
}

pub fn rgba(status: LinkStatus, size: u32) -> Vec<u8> {
    crate::icon_art::compose(emblem(), size, color(status))
}

pub fn window_icon() -> eframe::egui::IconData {
    eframe::egui::IconData {
        rgba: crate::icon_art::compose(emblem(), 256, ACCENT),
        width: 256,
        height: 256,
    }
}

/// `--render-icons <dir>`: every status at every size, for checking by eye, and the app icon
/// (`ScMon-256.png`, the AppImage's).
pub fn render_icons(dir: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut n = 0;
    for (status, name) in [
        (LinkStatus::Gray, "gray"),
        (LinkStatus::Blue, "blue"),
        (LinkStatus::Green, "green"),
        (LinkStatus::Red, "red"),
    ] {
        for size in [16u32, 20, 24, 32, 48, 256] {
            let path = dir.join(format!("{name}-{size}.png"));
            image::save_buffer(
                &path,
                &rgba(status, size),
                size,
                size,
                image::ColorType::Rgba8,
            )
            .map_err(|e| format!("{}: {e}", path.display()))?;
            n += 1;
        }
    }
    let app = window_icon();
    let path = dir.join("ScMon-256.png");
    image::save_buffer(
        &path,
        &app.rgba,
        app.width,
        app.height,
        image::ColorType::Rgba8,
    )
    .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(n + 1)
}

/// Tray menu captions, translated by the window.
#[derive(Clone)]
pub struct Captions {
    pub settings: String,
    pub dashboard: String,
    pub docs: String,
    pub copilot: String,
    pub pause: String,
    pub quit: String,
    /// Tooltip per status: gray, blue, green, red.
    pub states: [String; 4],
}

/// What the tray asks of the window.
pub trait WindowControl: Send + Sync + 'static {
    fn show(&self);
}

/// Starts the tray icon on its own thread: a Win32 message loop on Windows, GTK's main loop on
/// Linux (tray-icon over AppIndicator wants GTK on the thread that made it).
#[cfg(any(windows, target_os = "linux"))]
pub fn spawn(hub: Arc<Hub>, captions: Captions, window: impl WindowControl) {
    let spawned = std::thread::Builder::new()
        .name("scmon-tray".into())
        .spawn(move || {
            if let Err(e) = live::run(hub, captions, window) {
                log::error!("tray icon: {e}");
            }
        });
    if let Err(e) = spawned {
        log::error!("tray thread: {e}");
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn spawn(_hub: Arc<Hub>, _captions: Captions, _window: impl WindowControl) {}

#[cfg(any(windows, target_os = "linux"))]
mod live {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    fn icon(
        cache: &mut HashMap<(LinkStatus, u32), tray_icon::Icon>,
        status: LinkStatus,
    ) -> Option<tray_icon::Icon> {
        let size = crate::platform::tray_icon_size().clamp(16, 64);
        if let Some(i) = cache.get(&(status, size)) {
            return Some(i.clone());
        }
        let i = tray_icon::Icon::from_rgba(rgba(status, size), size, size).ok()?;
        cache.insert((status, size), i.clone());
        Some(i)
    }

    fn api_base(hub: &Hub) -> String {
        format!("http://127.0.0.1:{}", hub.settings().api.port)
    }

    /// The icon with its menu; [`Tray::tick`] follows the link status.
    struct Tray {
        hub: Arc<Hub>,
        captions: Captions,
        tray: TrayIcon,
        status_item: MenuItem,
        pause: CheckMenuItem,
        quit_now: Arc<AtomicBool>,
        cache: HashMap<(LinkStatus, u32), tray_icon::Icon>,
        shown: Option<(LinkStatus, Option<String>)>,
    }

    impl Tray {
        fn new(hub: Arc<Hub>, c: Captions, window: impl WindowControl) -> Result<Self, String> {
            let mut cache = HashMap::new();
            let settings = MenuItem::new(&c.settings, true, None);
            let dashboard = MenuItem::new(&c.dashboard, true, None);
            let docs = MenuItem::new(&c.docs, true, None);
            let copilot = MenuItem::new(&c.copilot, copilot_exe().is_some(), None);
            let pause = CheckMenuItem::new(&c.pause, true, false, None);
            let quit = MenuItem::new(&c.quit, true, None);
            let status_item = MenuItem::new("", false, None);
            let menu = Menu::new();
            let separator = PredefinedMenuItem::separator;
            menu.append_items(&[
                &status_item,
                &separator(),
                &settings,
                &dashboard,
                &docs,
                &copilot,
                &separator(),
                &pause,
                &quit,
            ])
            .map_err(|e| e.to_string())?;

            let first = hub.status.borrow().status;
            let tray = TrayIconBuilder::new()
                .with_tooltip(crate::APP_NAME)
                .with_icon(icon(&mut cache, first).ok_or("tray icon image")?)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
                .map_err(|e| e.to_string())?;

            let window = Arc::new(window);
            {
                let window = window.clone();
                TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = e
                    {
                        window.show();
                    }
                }));
            }
            let quit_now = Arc::new(AtomicBool::new(false));
            {
                let (window, hub, quit_now) = (window.clone(), hub.clone(), quit_now.clone());
                let ids = (
                    settings.id().clone(),
                    dashboard.id().clone(),
                    docs.id().clone(),
                    copilot.id().clone(),
                    pause.id().clone(),
                    quit.id().clone(),
                );
                MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
                    let (s, d, o, cp, p, q) = &ids;
                    if e.id == *s {
                        window.show();
                    } else if e.id == *d {
                        crate::platform::open(&format!("{}/", api_base(&hub)));
                    } else if e.id == *o {
                        crate::platform::open(&format!("{}/docs", api_base(&hub)));
                    } else if e.id == *cp {
                        launch_copilot();
                    } else if e.id == *p {
                        let paused = !hub.forwarding_paused.load(Ordering::Relaxed);
                        hub.forwarding_paused.store(paused, Ordering::Relaxed);
                        log::info!("forwarding paused: {paused}");
                    } else if e.id == *q {
                        quit_now.store(true, Ordering::Relaxed);
                    }
                }));
            }
            Ok(Self {
                hub,
                captions: c,
                tray,
                status_item,
                pause,
                quit_now,
                cache,
                shown: None,
            })
        }

        /// Quits when asked to, else shows the current status.
        fn tick(&mut self) {
            if self.quit_now.load(Ordering::Relaxed) {
                log::info!("quit from the tray");
                self.hub.shards.save();
                // exit() runs no destructors: take the icon away first (Windows leaves a dead
                // icon in the notification area otherwise).
                let _ = self.tray.set_visible(false);
                std::process::exit(0);
            }
            let st = self.hub.status.borrow().clone();
            let now = (st.status, st.reason.clone());
            if self.shown.as_ref() != Some(&now) {
                if let Some(i) = icon(&mut self.cache, st.status) {
                    let _ = self.tray.set_icon(Some(i));
                }
                let idx = match st.status {
                    LinkStatus::Gray => 0,
                    LinkStatus::Blue => 1,
                    LinkStatus::Green => 2,
                    LinkStatus::Red => 3,
                };
                let state = &self.captions.states[idx];
                let mut tip = format!("{} — {state}", crate::APP_NAME);
                if st.status == LinkStatus::Red
                    && let Some(r) = &st.reason
                {
                    tip.push('\n');
                    tip.push_str(r);
                }
                // Windows cuts tooltips at 127 characters.
                let tip: String = tip.chars().take(120).collect();
                let _ = self.tray.set_tooltip(Some(&tip));
                self.status_item.set_text(state);
                self.shown = Some(now);
            }
            let paused = self.hub.forwarding_paused.load(Ordering::Relaxed);
            if self.pause.is_checked() != paused {
                self.pause.set_checked(paused);
            }
        }
    }

    #[cfg(windows)]
    pub fn run(hub: Arc<Hub>, c: Captions, window: impl WindowControl) -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
            TranslateMessage,
        };
        let mut tray = Tray::new(hub, c, window)?;
        let mut msg = MSG::default();
        loop {
            // SAFETY: the standard message pump of this thread (tray-icon's hidden window).
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            tray.tick();
            // SAFETY: waits for input or 250 ms, nothing else.
            unsafe {
                MsgWaitForMultipleObjects(None, false, 250, QS_ALLINPUT);
            }
        }
    }

    /// GTK on this thread: the icon (AppIndicator), its menu and a 250 ms status tick.
    #[cfg(target_os = "linux")]
    pub fn run(hub: Arc<Hub>, c: Captions, window: impl WindowControl) -> Result<(), String> {
        crate::platform::tray_supported()?;
        gtk::init().map_err(|e| format!("GTK: {e}"))?;
        let mut tray = Tray::new(hub, c, window)?;
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            tray.tick();
            gtk::glib::ControlFlow::Continue
        });
        gtk::main();
        Ok(())
    }
}

/// ScCoPilot next to ScMon, if installed.
pub fn copilot_exe() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = dir.join(if cfg!(windows) {
        "ScCoPilot.exe"
    } else {
        "ScCoPilot"
    });
    exe.is_file().then_some(exe)
}

pub fn launch_copilot() {
    start_copilot(&[]);
}

/// So long the telemetry of a running game has to be away before its coming back starts ScCoPilot
/// again: one closed by hand stays closed when the game changes servers.
const AWAY: std::time::Duration = std::time::Duration::from_secs(20);

/// The telemetry came, `gone`: when it was last there. Starts ScCoPilot if the player wants that,
/// for a game started anew at once (ScCoPilot closed with the one before); one that runs already
/// goes on as it is.
pub fn copilot_with_game(hub: &Hub, gone: Option<std::time::Instant>) {
    let pid = hub.client().pid;
    let mut last = hub.copilot_for.lock().unwrap_or_else(|e| e.into_inner());
    let other_game = pid.is_some() && *last != pid;
    *last = pid.or(*last);
    drop(last);
    let again = other_game || gone.is_none_or(|t| t.elapsed() > AWAY);
    if hub.settings().general.copilot_with_game && again {
        start_copilot(&["--with-game"]);
    }
}

pub fn start_copilot(args: &[&str]) {
    if let Some(exe) = copilot_exe()
        && let Err(e) = std::process::Command::new(&exe).args(args).spawn()
    {
        log::warn!("starting {}: {e}", exe.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_keeps_emblem_and_fills_circle() {
        let px = rgba(LinkStatus::Green, 32);
        assert_eq!(px.len(), 32 * 32 * 4);
        // Corner: outside the circle, transparent.
        assert_eq!(px[3], 0);
        // Edge of the circle, outside the emblem: the status color.
        let i = (16 * 32 + 1) * 4;
        assert!(px[i + 3] > 200);
        assert_eq!(&px[i..i + 3], &color(LinkStatus::Green));
    }
}
