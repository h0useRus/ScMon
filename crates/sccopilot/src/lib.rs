//! ScCoPilot: a Star Citizen telemetry dashboard in the game's colors. It reads everything
//! from ScMon's API (one SSE stream) and sends changes back through it.
//! The desktop app (`main.rs`) starts it with [`run`], Android with `android_main` (android.rs).

mod actions;
#[cfg(target_os = "android")]
mod android;
mod app;
mod bio;
mod boards;
mod canvas;
mod canvasview;
mod character;
mod connect;
mod crt;
mod devices;
mod editor;
mod emergency;
mod fade;
#[cfg(debug_assertions)]
mod film;
// Kept for later, in no release (Cargo.toml).
mod glass;
#[cfg(any(test, feature = "globe"))]
#[cfg_attr(not(feature = "globe"), allow(dead_code))]
mod globe;
mod guides;
mod import;
mod interaction;
mod layout;
mod legacy;
mod messages;
mod mobile;
mod pfd;
mod platform;
mod playerview;
mod presence;
#[cfg(debug_assertions)]
mod preview;
mod profiles;
mod qtd;
mod screens;
mod settings;
mod shards;
mod sharp;
mod ship;
mod ships;
mod shipview;
#[cfg(debug_assertions)]
mod shots;
mod skin;
mod sync;
mod telemetry;
mod undo;
mod units;
mod usage;
mod weaponsview;
mod widgets;

pub const APP_NAME: &str = "SC Co-Pilot";
/// A phone or tablet: one window that fills the screen, touch, ScMon on another computer.
pub const MOBILE: bool = cfg!(target_os = "android");
pub const VERSION: &str = env!("SCMON_VERSION");
/// ScMon starts it with this when the game's telemetry comes: it closes when that is gone.
#[cfg(not(target_os = "android"))]
const WITH_GAME: &str = "--with-game";
/// Started by ScMon for the screens in windows of their own.
#[cfg(not(target_os = "android"))]
const SCREENS: &str = "--screens";
pub const DONATE_URL: &str = "https://www.paypal.com/paypalme/h0userus";

pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", include_str!("../../../lang/sccopilot/en.ftl")),
    ("ru", include_str!("../../../lang/sccopilot/ru.ftl")),
];

/// The window icon (built once).
pub(crate) fn window_icon() -> std::sync::Arc<egui::IconData> {
    static ICON: std::sync::OnceLock<std::sync::Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| std::sync::Arc::new(make_window_icon()))
        .clone()
}

fn make_window_icon() -> egui::IconData {
    let emblem = image::load_from_memory(include_bytes!("../../../assets/icon/emblem.png"))
        .expect("embedded emblem")
        .to_rgba8();
    egui::IconData {
        rgba: compose(&emblem, 256, [0x39, 0xa7, 0xff]),
        width: 256,
        height: 256,
    }
}

include!("../../scmon/src/icon_art.rs");

/// The desktop app; returns when its window closes.
#[cfg(not(target_os = "android"))]
pub fn run() -> eframe::Result {
    if !platform::claim_instance() {
        // Started by hand once more: the one that runs shows its main window.
        if std::env::args().any(|a| a == WITH_GAME) {
            platform::call_with_game();
        } else if !std::env::args().any(|a| a == SCREENS) {
            platform::call_main();
        }
        return Ok(());
    }
    // Another copy may come before the first frame.
    platform::with_game_called();
    let screens = std::env::args().any(|a| a == SCREENS);
    let by_scmon = screens || std::env::args().any(|a| a == WITH_GAME);
    let settings = settings::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([960.0, 600.0])
        .with_icon(window_icon());
    if let Some([x, y, w, h]) = settings.window {
        viewport = viewport.with_position([x, y]).with_inner_size([w, h]);
    }
    if settings.always_on_top {
        viewport = viewport.with_always_on_top();
    }
    // Started by ScMon with the game, it leaves the game the keyboard.
    if by_scmon {
        viewport = viewport.with_active(false);
    }
    // Taking pictures, it leaves the keyboard to who works or plays meanwhile.
    if cfg!(debug_assertions) && std::env::var_os("SCCOPILOT_SHOTS").is_some() {
        viewport = viewport.with_active(false);
    }
    let run = |mut options: eframe::NativeOptions| {
        options.viewport = viewport.clone();
        let settings = settings.clone();
        let start: eframe::AppCreator<'_> = Box::new(move |cc| {
            let mut app = app::CoPilot::new(cc, settings);
            if by_scmon {
                app.start_by_scmon(screens);
            }
            Ok(Box::new(app))
        });
        eframe::run_native(APP_NAME, options, start)
    };
    #[cfg(windows)]
    match run(directx()) {
        // No window came up: this computer has no DirectX 12 that will do.
        Err(eframe::Error::Wgpu(_)) => {}
        done => return done,
    }
    run(eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    })
}

/// Draws with DirectX 12: NVIDIA's OpenGL driver (621.24) loses about half a kilobyte with each
/// picture it puts on the screen, several hundred megabytes an hour with a few screens open.
#[cfg(windows)]
fn directx() -> eframe::NativeOptions {
    use eframe::{egui_wgpu, wgpu};
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if let egui_wgpu::WgpuSetup::CreateNew(new) = &mut options.wgpu_options.wgpu_setup {
        new.instance_descriptor.backends = wgpu::Backends::DX12;
        // No debug layer, which takes a few hundred megabytes itself.
        new.instance_descriptor.flags = wgpu::InstanceFlags::empty();
        // The graphics card of the main display.
        new.power_preference = wgpu::PowerPreference::None;
        let usual = new.device_descriptor.clone();
        new.device_descriptor = std::sync::Arc::new(move |adapter| wgpu::DeviceDescriptor {
            // Else it sets much more aside than a few windows ever need.
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..usual(adapter)
        });
    }
    options
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_language_has_every_english_key() {
        assert_eq!(gob_i18n::check_complete(super::LANGUAGES), Ok(()));
    }

    #[test]
    fn grouping() {
        assert_eq!(super::character::group(10_916_625, "en"), "10,916,625");
        assert_eq!(
            super::character::group(-1_284_560, "ru"),
            "-1\u{a0}284\u{a0}560"
        );
        assert_eq!(super::character::group(999, "en"), "999");
    }
}
