//! `settings.toml` in `%APPDATA%\ScMon` (Linux: `~/.config/ScMon`), or next to the exe
//! (portable copy).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use scmon_model::Settings;
use scmon_model::{Message, MessageChoice, MessageSettings, OverlaySettings, Voice};

const FILE: &str = "settings.toml";

/// Folder for settings and the log: the exe's folder when a `settings.toml` is there
/// (portable), else the user's (`%APPDATA%\ScMon`, `~/.config/ScMon`).
pub fn data_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        if let Some(dir) = &exe_dir
            && dir.join(FILE).is_file()
        {
            return exe_dir;
        }
        crate::platform::config_dir()
    })
    .as_deref()
}

pub fn path() -> Option<PathBuf> {
    data_dir().map(|d| d.join(FILE))
}

/// Folders with the player's own clips (`pull_up.wav`...): `sounds` next to the settings and
/// the exe, and ScCoPilot's, where they were before ScMon spoke.
pub fn sound_dirs() -> Vec<PathBuf> {
    [data_dir().map(Path::to_path_buf), exe_dir(), copilot_dir()]
        .into_iter()
        .flatten()
        .map(|d| d.join("sounds"))
        .collect()
}

fn exe_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// ScCoPilot's settings folder, beside ScMon's.
fn copilot_dir() -> Option<PathBuf> {
    Some(crate::platform::config_dir()?.parent()?.join("ScCoPilot"))
}

/// ScCoPilot found and spoke the messages before ScMon did: its choice is taken over as long
/// as these settings (`ours`) have none.
fn with_messages(ours: &str, mut s: Settings) -> Settings {
    if toml::from_str::<toml::Table>(ours).is_ok_and(|t| t.contains_key("messages")) {
        return s;
    }
    let files = [
        exe_dir().map(|d| d.join("sccopilot.toml")),
        copilot_dir().map(|d| d.join(FILE)),
    ];
    let text = files
        .into_iter()
        .flatten()
        .find_map(|p| std::fs::read_to_string(p).ok());
    if let Some(m) = text.and_then(|t| copilot_messages(&t)) {
        s.messages = m;
    }
    s
}

fn copilot_messages(text: &str) -> Option<MessageSettings> {
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Old {
        sound: bool,
        voice: Voice,
        messages: MessageChoice,
        /// The one switch of the ground messages, before each had its own.
        terrain_warning: Option<bool>,
    }
    let old: Old = toml::from_str(text).ok()?;
    let mut list = old.messages;
    if old.terrain_warning == Some(false) {
        for m in Message::ALL.into_iter().filter(|m| m.is_terrain()) {
            list.entry(m.id().into()).or_default().show = false;
        }
    }
    Some(MessageSettings {
        sound: old.sound,
        voice: old.voice,
        list,
        ..Default::default()
    })
}

/// The overlay as it can be drawn, whatever was written into the file by hand.
fn checked_overlay(mut o: OverlaySettings) -> OverlaySettings {
    // Up to 0.4.0-alpha.20 the scan element was only the place of the result, by default below the
    // middle; now the number is read there.
    if (o.scan.x, o.scan.y) == (0.5, 0.65) {
        o.scan.y = OverlaySettings::default().scan.y;
    }
    // On Windows also one with Ctrl, as the default was up to 0.4.0: an action key in the game.
    let hotkey = OverlaySettings::default().hotkey;
    o.clone()
        .checked()
        .or_else(|_| OverlaySettings { hotkey, ..o }.checked())
        .unwrap_or_default()
}

/// Up to 0.4.0-alpha.22 the place of the number grew with the scan element's scale.
fn with_scan_area(text: &str, mut o: OverlaySettings) -> OverlaySettings {
    let saved = toml::from_str::<toml::Table>(text).unwrap_or_default();
    let known = saved
        .get("overlay")
        .and_then(|o| o.as_table())
        .is_none_or(|o| o.contains_key("scan_area"));
    if !known {
        let by = o.scan.scale.max(1.0);
        o.scan_area.width *= by;
        o.scan_area.height *= by;
        o.scan_area = o.scan_area.checked();
    }
    o
}

/// The saved settings; defaults when there are none or they do not parse (the bad file is
/// kept as `settings.bad.toml`).
pub fn load() -> (Settings, Option<String>) {
    let Some(path) = path() else {
        return (Settings::default(), None);
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return (with_messages("", Settings::default()), None);
    };
    match toml::from_str::<Settings>(&text) {
        Ok(mut s) => {
            s.overlay = with_scan_area(&text, checked_overlay(s.overlay));
            (with_messages(&text, s), None)
        }
        Err(e) => {
            let _ = std::fs::copy(&path, path.with_extension("bad.toml"));
            (
                Settings::default(),
                Some(format!("settings.toml is invalid, defaults used: {e}")),
            )
        }
    }
}

/// Writes the whole file at once (temp file + rename), so a crash never leaves half of it.
pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path().ok_or("no settings folder")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(settings).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = Settings::default();
        s.api.port = 9999;
        s.osc.mappings.truncate(1);
        let text = toml::to_string_pretty(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn a_bad_overlay_is_put_right() {
        let mut o = OverlaySettings {
            hotkey: "O".into(),
            ..Default::default()
        };
        o.scan.scale = 100.0;
        o.panel.x = f32::NAN;
        let o = checked_overlay(o);
        assert_eq!(o.hotkey, OverlaySettings::default().hotkey);
        assert_eq!((o.scan.scale, o.panel.x), (3.0, 0.5));

        // The default up to 0.4.0; the rest stays as it was set.
        let mut ctrl = OverlaySettings {
            hotkey: "Ctrl+Alt+O".into(),
            enabled: true,
            ..Default::default()
        };
        ctrl.warnings.y = 0.67;
        let ctrl = checked_overlay(ctrl);
        let expected = if cfg!(windows) {
            "Win+Alt+O"
        } else {
            "Ctrl+Alt+O"
        };
        assert_eq!(ctrl.hotkey, expected);
        assert!(ctrl.enabled && ctrl.warnings.y == 0.67);

        // The place of the scan element before it was where the number is read.
        let mut old = OverlaySettings::default();
        (old.scan.x, old.scan.y) = (0.5, 0.65);
        assert_eq!(checked_overlay(old), OverlaySettings::default());
    }

    #[test]
    fn a_larger_scan_element_keeps_its_area() {
        let read = |text: &str| {
            let s: Settings = toml::from_str(text).unwrap();
            let area = with_scan_area(text, checked_overlay(s.overlay)).scan_area;
            (area.width, area.height)
        };
        assert_eq!(read("[overlay.scan]\nscale = 1.5\n"), (622.5, 276.0));
        assert_eq!(read("[overlay.scan]\nscale = 0.5\n"), (415.0, 184.0));
        assert_eq!(read(""), (415.0, 184.0));
        // Set since then: the scale is only the result's.
        let now =
            "[overlay.scan]\nscale = 1.5\n[overlay.scan_area]\nwidth = 200.0\nheight = 80.0\n";
        assert_eq!(read(now), (200.0, 80.0));
    }

    #[test]
    fn the_messages_come_from_sccopilot_once() {
        let old = "sound = true\nvoice = \"male\"\nterrain_warning = false\nzoom = 1.0\n\
                   [messages.hull_low]\nshow = true\nvoice = false\nthreshold = 40.0\n";
        let m = copilot_messages(old).unwrap();
        assert!(m.sound && m.voice == Voice::Male);
        assert_eq!(m.threshold(Message::HullLow), 40.0);
        assert!(!m.switches(Message::HullLow).voice && !m.switches(Message::PullUp).show);
        // Once ScMon has its own, ScCoPilot's do not count.
        let mut own = Settings::default();
        own.messages.voice = Voice::Male;
        let text = toml::to_string_pretty(&own).unwrap();
        assert_eq!(with_messages(&text, own.clone()), own);
    }
}
