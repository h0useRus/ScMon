//! ScCoPilot's settings: `%APPDATA%\ScCoPilot\settings.toml` (Linux:
//! `~/.config/ScCoPilot/settings.toml`), or next to the exe.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// ScMon's address.
    pub url: String,
    /// Bearer token, for a ScMon on another computer.
    pub token: String,
    /// UI language code; empty: the system's.
    pub language: String,
    pub always_on_top: bool,
    /// Ground proximity warnings (TERRAIN, PULL UP) on the flight display.
    pub terrain_warning: bool,
    /// Sounds (the spoken warnings); off by default.
    pub sound: bool,
    /// The skin: `auto` (by the vehicle's manufacturer) or a skin's id (`default`, `drake`...).
    pub skin: String,
    /// UI zoom (1.0 = 100 %).
    pub zoom: f32,
    pub window: Option<[f32; 4]>,
    /// The last screen shown (its id).
    pub page: String,
    /// The screens and their blocks.
    pub layout: crate::layout::Layout,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            url: scmon_client::DEFAULT_URL.into(),
            token: String::new(),
            language: String::new(),
            always_on_top: false,
            terrain_warning: true,
            sound: false,
            skin: crate::skin::AUTO.into(),
            zoom: 1.0,
            window: None,
            page: "mfds".into(),
            layout: crate::layout::Layout::default(),
        }
    }
}

fn dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(d) = &exe_dir
        && d.join("sccopilot.toml").is_file()
    {
        return exe_dir;
    }
    let root = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    root.map(|r| r.join("ScCoPilot"))
}

/// Folders searched for the warning clips (`pull_up.wav`, ...): the settings folder's and the exe's `sounds`.
pub fn sound_dirs() -> Vec<PathBuf> {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    [dir(), exe]
        .into_iter()
        .flatten()
        .map(|d| d.join("sounds"))
        .collect()
}

fn path() -> Option<PathBuf> {
    let d = dir()?;
    let portable = d.join("sccopilot.toml");
    Some(if portable.is_file() {
        portable
    } else {
        d.join("settings.toml")
    })
}

pub fn load() -> Settings {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) {
    let Some(p) = path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(text) = toml::to_string_pretty(s) {
        let tmp = p.with_extension("toml.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}
