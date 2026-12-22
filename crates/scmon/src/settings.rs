//! `settings.toml` in `%APPDATA%\ScMon` (Linux: `~/.config/ScMon`), or next to the exe
//! (portable copy).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use scmon_model::Settings;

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

/// The saved settings; defaults when there are none or they do not parse (the bad file is
/// kept as `settings.bad.toml`).
pub fn load() -> (Settings, Option<String>) {
    let Some(path) = path() else {
        return (Settings::default(), None);
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return (Settings::default(), None);
    };
    match toml::from_str::<Settings>(&text) {
        Ok(s) => (s, None),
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
}
