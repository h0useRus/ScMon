//! The profiles of before ScMon kept the screens ([crate::boards]): each a whole layout in a file
//! in the folder `profiles` beside the settings. They are read once, for ScMon
//! ([crate::import]); the files stay as they are.

use std::path::{Path, PathBuf};

use scmon_model::Travel;

use crate::canvas::Canvas;
use crate::layout::{Layout, Places, Screen};

/// The profile of a fresh start.
pub const STANDARD: &str = "Standard";

/// Where they are.
pub fn folder() -> Option<PathBuf> {
    // A test must never touch the profiles of whoever runs it.
    if cfg!(test) {
        return None;
    }
    crate::settings::dir().map(|d| d.join("profiles"))
}

/// Those that came with the app.
pub fn predefined() -> Vec<(&'static str, Layout)> {
    let mut by_place = Layout::default();
    for s in &mut by_place.screens {
        s.places = match s.id.as_str() {
            "mfds" => Places::only(&Travel::AT_CONTROLS),
            "interaction" => Places::only(&Travel::FREE),
            _ => continue,
        };
    }
    let wide = Layout {
        screens: vec![Screen {
            id: "screen-1".into(),
            name: "Wide".into(),
            canvas: Canvas::wide([2560.0, 720.0]),
            ..Default::default()
        }],
        ..Default::default()
    };
    vec![
        (STANDARD, Layout::default()),
        ("On foot and in a ship", by_place),
        ("Wide display", wide),
    ]
}

/// The names, in order.
fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
        })
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// All that can be read, by name.
pub fn all(dir: &Path) -> Vec<(String, Layout)> {
    let read = |name: String| {
        let text = std::fs::read_to_string(dir.join(format!("{name}.toml"))).ok()?;
        let mut l: Layout = toml::from_str(&text).ok()?;
        l.normalize();
        Some((name, l))
    };
    list(dir).into_iter().filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_that_can_be_read() {
        let exe = std::env::current_exe().unwrap();
        let id = std::process::id();
        let dir = exe.parent().unwrap().join(format!("profiles-test-{id}"));
        std::fs::create_dir_all(&dir).unwrap();
        let old = "[[screens]]\nid = \"telemetry\"\n[[screens.columns]]\nwidth = 1.0\n\
            rows = [{ height = 1.0, blocks = [\"emotes\"] }]\n";
        let new = toml::to_string_pretty(&Layout::default()).unwrap();
        for (name, text) in [
            ("desk.toml", old),
            ("Damaged.toml", "screens = 7"),
            ("Alone.toml", &new),
            ("Desk.toml.old", old),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let got = all(&dir);
        let kept = std::fs::read_to_string(dir.join("desk.toml")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let names: Vec<&str> = got.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Alone", "desk"]);
        assert_eq!(got[0].1, Layout::default());
        assert!(!got[1].1.is_old());
        assert_eq!(kept, old);
    }
}
