//! The user's profiles: each is a whole layout (screens, windows, canvases) in a file of its own
//! in the folder `profiles` beside the settings, named like the profile, so it can be copied,
//! shared and backed up. A few are put there at the first start; nothing private is in them.

use std::path::{Path, PathBuf};

use scmon_model::Travel;

use crate::canvas::Canvas;
use crate::layout::{Layout, Places, Screen};

/// The profile of a fresh start.
pub const STANDARD: &str = "Standard";
/// The one a layout from before profiles becomes.
const MINE: &str = "My layout";
/// The longest name.
const LONGEST: usize = 60;

/// Where they are.
pub fn folder() -> Option<PathBuf> {
    // A test must never touch the profiles of whoever runs it.
    if cfg!(test) {
        return None;
    }
    crate::settings::dir().map(|d| d.join("profiles"))
}

/// Those that come with the app.
fn predefined() -> Vec<(&'static str, Layout)> {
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

/// A name as a file can have it; `None`: nothing is left of it.
pub fn clean(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(LONGEST)
        .collect();
    let name = name.trim_matches([' ', '.']).to_string();
    // Names of devices on Windows, also with an ending.
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    (!name.is_empty() && !device).then_some(name)
}

fn file(dir: &Path, name: &str) -> Option<PathBuf> {
    // A name from the settings file is no path to elsewhere.
    (clean(name).as_deref() == Some(name)).then(|| dir.join(format!("{name}.toml")))
}

/// The names, in order.
pub fn list(dir: &Path) -> Vec<String> {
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
        .filter(|n| file(dir, n).is_some())
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub fn read(dir: &Path, name: &str) -> Option<Layout> {
    let text = std::fs::read_to_string(file(dir, name)?).ok()?;
    let mut l: Layout = toml::from_str(&text).ok()?;
    // Its screens become canvases: the file as it was is kept beside it.
    let kept = dir.join(format!("{name}.toml.old"));
    if l.is_old() && !kept.exists() {
        let _ = std::fs::write(kept, &text);
    }
    l.normalize();
    Some(l)
}

/// Saves it, when it is not what the file says already.
pub fn write(dir: &Path, name: &str, layout: &Layout) -> std::io::Result<()> {
    let invalid = |e: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, e);
    let path = file(dir, name).ok_or_else(|| invalid("the name".into()))?;
    let text = toml::to_string_pretty(layout).map_err(|e| invalid(e.to_string()))?;
    if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

/// `name`, or with a number when there is one of that name.
pub fn free(dir: &Path, name: &str) -> String {
    let taken = list(dir);
    let is_free = |n: &String| !taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    std::iter::once(name.to_string())
        .chain((2..).map(|i| {
            let short: String = name.chars().take(LONGEST - 5).collect();
            format!("{} {i}", short.trim_end())
        }))
        .find(is_free)
        .unwrap_or_default()
}

/// Renames one; returns its name now, `None` when that is taken or no name.
pub fn rename(dir: &Path, from: &str, to: &str) -> Option<String> {
    let to = clean(to)?;
    // Another way to write the same name is no other profile.
    let same = to.to_lowercase() == from.to_lowercase();
    if !same && free(dir, &to) != to {
        return None;
    }
    std::fs::rename(file(dir, from)?, file(dir, &to)?).ok()?;
    Some(to)
}

pub fn delete(dir: &Path, name: &str) -> bool {
    file(dir, name).is_some_and(|p| std::fs::remove_file(p).is_ok())
}

/// The profile `name` of this computer's own screens, else the first other one of them; not
/// `but`.
pub fn own(dir: &Path, name: &str, but: &str) -> (String, Layout) {
    std::iter::once(name.to_string())
        .chain(list(dir))
        .filter(|n| n != but)
        .find_map(|n| read(dir, &n).filter(|l| l.device.is_none()).map(|l| (n, l)))
        .unwrap_or_else(|| (free(dir, STANDARD), Layout::default()))
}

/// At the start: the predefined ones into a new folder, and the profile to begin with. `name`:
/// the one last used, empty before there were profiles; `old`: the layout the settings then had.
pub fn open(dir: &Path, name: &str, mut old: Layout) -> (String, Layout) {
    old.normalize();
    if !dir.is_dir() {
        for (n, l) in predefined() {
            let _ = write(dir, n, &l);
        }
    }
    if name.is_empty() && old != Layout::default() {
        // Saved with the settings, which keep it until then.
        return (free(dir, MINE), old);
    }
    let name = if name.is_empty() { STANDARD } else { name };
    if let Some(l) = read(dir, name) {
        return (name.to_string(), l);
    }
    // Gone, or damaged: that file is left alone, so nothing is saved under its name.
    for n in list(dir) {
        if let Some(l) = read(dir, &n) {
            return (n, l);
        }
    }
    (free(dir, STANDARD), Layout::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Op;

    /// A folder of its own under the build's, gone at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let exe = std::env::current_exe().unwrap();
            let id = std::process::id();
            let dir = exe
                .parent()
                .unwrap()
                .join(format!("profiles-test-{name}-{id}"));
            let _ = std::fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_first_start_has_the_predefined_ones() {
        let f = Folder::new("first");
        let (name, l) = open(&f.0, "", Layout::default());
        assert_eq!((name.as_str(), l), (STANDARD, Layout::default()));
        assert_eq!(
            list(&f.0),
            ["On foot and in a ship", "Standard", "Wide display"]
        );
        // Only the canvas on the wide one, also after the repairs of loading.
        let wide = read(&f.0, "Wide display").unwrap();
        assert_eq!(wide.screens.len(), 1);
        assert_eq!(wide.screens[0].canvas, Canvas::wide([2560.0, 720.0]));
        // One deleted stays away.
        assert!(delete(&f.0, "Wide display"));
        open(&f.0, STANDARD, Layout::default());
        assert_eq!(list(&f.0).len(), 2);
    }

    #[test]
    fn a_layout_from_before_becomes_a_profile() {
        let f = Folder::new("before");
        let mut old = Layout::default();
        old.apply(Op::Detach(0, true));
        let (name, l) = open(&f.0, "", old.clone());
        assert_eq!((name.as_str(), &l), (MINE, &old));
        write(&f.0, &name, &l).unwrap();
        assert_eq!(open(&f.0, MINE, Layout::default()), (name, old));
    }

    #[test]
    fn a_damaged_one_is_left_alone() {
        let f = Folder::new("damaged");
        open(&f.0, "", Layout::default());
        let path = f.0.join("Standard.toml");
        std::fs::write(&path, "screens = 7").unwrap();
        let (name, _) = open(&f.0, STANDARD, Layout::default());
        assert_eq!(name, "On foot and in a ship");
        for n in ["On foot and in a ship", "Wide display"] {
            delete(&f.0, n);
        }
        assert_eq!(open(&f.0, STANDARD, Layout::default()).0, "Standard 2");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "screens = 7");
    }

    #[test]
    fn one_of_before_is_kept_beside_the_new() {
        let f = Folder::new("old");
        std::fs::create_dir_all(&f.0).unwrap();
        let text = "[[screens]]\nid = \"telemetry\"\n[[screens.columns]]\nwidth = 1.0\n\
            rows = [{ height = 1.0, blocks = [\"emotes\"] }]\n";
        std::fs::write(f.0.join("Desk.toml"), text).unwrap();
        let l = read(&f.0, "Desk").unwrap();
        write(&f.0, "Desk", &l).unwrap();
        assert_eq!(read(&f.0, "Desk"), Some(l));
        let kept = std::fs::read_to_string(f.0.join("Desk.toml.old")).unwrap();
        assert_eq!(kept, text);
        assert_eq!(list(&f.0), ["Desk"]);
    }

    #[test]
    fn names() {
        assert_eq!(clean(" Desk: 2/3. ").as_deref(), Some("Desk  2 3"));
        assert_eq!(clean("Пульт").as_deref(), Some("Пульт"));
        for bad in ["", " .. ", "???", "con", "NUL.x", "Com1"] {
            assert_eq!(clean(bad), None, "{bad}");
        }
        let f = Folder::new("names");
        let l = Layout::default();
        assert!(write(&f.0, "../out", &l).is_err());
        assert!(read(&f.0, "..\\settings").is_none());
        write(&f.0, "One", &l).unwrap();
        write(&f.0, "Two", &l).unwrap();
        assert_eq!(free(&f.0, "one"), "one 2");
        assert_eq!(rename(&f.0, "One", "two"), None, "taken");
        assert_eq!(rename(&f.0, "One", "ONE").as_deref(), Some("ONE"));
        assert_eq!(rename(&f.0, "ONE", "Desk").as_deref(), Some("Desk"));
        assert_eq!(list(&f.0), ["Desk", "Two"]);
    }
}
