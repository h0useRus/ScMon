//! The player's screens ([`scmon_model::ScreenProfile`]): a file each in the folder `screens` next
//! to the settings. Those for a phone and a tablet come with ScMon, and one with the telemetry for
//! when the player has none: nobody can remove them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use scmon_model::{
    DashboardKind, ScreenEntry, ScreenProfile, ScreenSource, screen_file, screen_xml,
};
use sha2::{Digest, Sha256};

const FOLDER: &str = "screens";
/// The largest file, and how many of them there are.
pub const LARGEST: usize = 512 * 1024;
const MOST: usize = 200;
/// As the expected revision of a file that must not be there.
pub const NEW: &str = "new";

pub const PHONE: &str = "@phone";
pub const TABLET: &str = "@tablet";
pub const TELEMETRY: &str = "@telemetry";

/// Those of ScMon's own; written by a test of ScCoPilot's (import.rs), which knows the elements.
const OWN: [(&str, &str); 3] = [
    (PHONE, include_str!("../assets/screens/phone.xml")),
    (TABLET, include_str!("../assets/screens/tablet.xml")),
    (TELEMETRY, include_str!("../assets/screens/telemetry.xml")),
];

/// Why a request is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    Unknown,
    /// It comes with ScMon.
    BuiltIn,
    /// Another one saved it meanwhile, or there is one of this name.
    Changed,
    /// This other file is for the same device.
    DeviceTaken(String),
    Invalid(String),
    /// The disk.
    Failed(String),
}

pub struct State {
    /// `None`: nowhere to keep them.
    dir: Option<PathBuf>,
    /// Held while the files are looked at and changed.
    busy: Mutex<()>,
    /// Counts what was saved and removed here.
    changes: AtomicU64,
}

fn revision(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn entry(file: &str, built_in: bool, text: &str) -> ScreenEntry {
    let (screen, error) = match screen_xml::read(text) {
        Ok(s) => (Some(s), None),
        Err(e) => (None, Some(e)),
    };
    ScreenEntry {
        file: file.into(),
        built_in,
        revision: revision(text),
        error,
        screen,
    }
}

fn own(file: &str) -> Option<ScreenEntry> {
    let (_, text) = OWN.iter().find(|(f, _)| *f == file)?;
    Some(entry(file, true, text))
}

/// Whether the player sees it on a computer.
fn on_computer(e: &ScreenEntry) -> bool {
    use ScreenSource::*;
    let source = e.screen.as_ref().map(|s| s.source);
    matches!(source, Some(Tab | Window | Monitor))
}

impl State {
    pub fn load() -> Self {
        // A test must never touch the screens of whoever runs it.
        let dir = (!cfg!(test)).then(crate::settings::data_dir).flatten();
        Self::at(dir.map(|d| d.join(FOLDER)))
    }

    fn at(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            busy: Mutex::new(()),
            changes: AtomicU64::new(0),
        }
    }

    /// Another number after each change made here.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The player's files by name.
    fn files(&self) -> Vec<(String, PathBuf)> {
        let dir = self.dir.iter().filter_map(|d| std::fs::read_dir(d).ok());
        let paths = dir.flatten().flatten().map(|e| e.path());
        let mut all: Vec<(String, PathBuf)> = paths
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")))
            .filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), p)))
            .filter(|(n, _)| screen_file(n).as_ref() == Some(n))
            .collect();
        all.sort_by_key(|(n, _)| n.to_lowercase());
        all
    }

    /// The file of this name, however its letters are written.
    fn find(&self, file: &str) -> Option<(String, PathBuf)> {
        let mut all = self.files();
        let exact = all.iter().position(|(n, _)| n == file);
        let low = file.to_lowercase();
        let at = exact.or_else(|| all.iter().position(|(n, _)| n.to_lowercase() == low))?;
        Some(all.swap_remove(at))
    }

    fn players(&self) -> Vec<ScreenEntry> {
        self.files().iter().map(|(n, p)| look(n, p)).collect()
    }

    /// The player's own, then ScMon's: the one with the telemetry only when there is none to be
    /// seen on a computer, so that SC Co-Pilot always has one.
    pub fn list(&self) -> Vec<ScreenEntry> {
        let _busy = self.lock();
        let mut all = self.players();
        let none = !all.iter().any(on_computer);
        let needed = |f: &&str| *f != TELEMETRY || none;
        all.extend(OWN.iter().map(|(f, _)| *f).filter(needed).filter_map(own));
        all
    }

    pub fn get(&self, file: &str) -> Option<ScreenEntry> {
        let _busy = self.lock();
        own(file).or_else(|| self.find(file).map(|(n, p)| look(&n, &p)))
    }

    /// The one a phone or tablet shows: the player's for just this device, else ScMon's.
    pub fn for_device(&self, id: &str, kind: DashboardKind) -> Option<ScreenEntry> {
        let _busy = self.lock();
        if let Some(mine) = self.players().into_iter().find(|e| device(e) == Some(id)) {
            return Some(mine);
        }
        match kind {
            DashboardKind::Phone => own(PHONE),
            DashboardKind::Tablet => own(TABLET),
            DashboardKind::Computer | DashboardKind::Other => None,
        }
    }

    /// Keeps a screen. `expected`: the revision it was made from, or [`NEW`]; `None`: whatever
    /// is there gives way.
    pub fn put(
        &self,
        file: &str,
        screen: &ScreenProfile,
        expected: Option<&str>,
    ) -> Result<ScreenEntry, Refused> {
        if file.starts_with('@') {
            return Err(Refused::BuiltIn);
        }
        if screen_file(file).as_deref() != Some(file) {
            return Err(Refused::Invalid(format!("{file:?} is no name for a file")));
        }
        screen.check().map_err(Refused::Invalid)?;
        let text = screen_xml::write(screen);
        // Read again: what comes back is what the file says.
        let new = entry(file, false, &text);
        if let Some(e) = new.error {
            return Err(Refused::Invalid(e));
        }
        if text.len() > LARGEST {
            return Err(Refused::Invalid("the screen is too large".into()));
        }
        let _busy = self.lock();
        let Some(dir) = &self.dir else {
            return Err(Refused::Failed("there is no folder for the screens".into()));
        };
        let old = self.find(file);
        let now = old.as_ref().map(|(n, p)| look(n, p).revision);
        match (expected, &now) {
            (Some(NEW), Some(_)) => return Err(Refused::Changed),
            (Some(NEW), None) | (None, _) => {}
            (Some(e), now) if now.as_deref() != Some(e) => return Err(Refused::Changed),
            _ => {}
        }
        if old.is_none() && self.files().len() >= MOST {
            return Err(Refused::Invalid(format!("there are {MOST} screens")));
        }
        let (name, path) = old.unwrap_or_else(|| (file.into(), dir.join(format!("{file}.xml"))));
        if let Some(id) = device(&new) {
            let same = |e: &ScreenEntry| e.file != name && device(e) == Some(id);
            if let Some(other) = self.players().into_iter().find(same) {
                return Err(Refused::DeviceTaken(other.file));
            }
        }
        write(&path, &text).map_err(|e| Refused::Failed(e.to_string()))?;
        self.changes.fetch_add(1, Ordering::Relaxed);
        Ok(ScreenEntry { file: name, ..new })
    }

    pub fn delete(&self, file: &str) -> Result<(), Refused> {
        if file.starts_with('@') {
            return Err(Refused::BuiltIn);
        }
        let _busy = self.lock();
        let (_, path) = self.find(file).ok_or(Refused::Unknown)?;
        std::fs::remove_file(path).map_err(|e| Refused::Failed(e.to_string()))?;
        self.changes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

/// The device an application's screen is for.
fn device(e: &ScreenEntry) -> Option<&str> {
    let s = e.screen.as_ref()?;
    let id = s.device.as_ref().map(|d| d.id.as_str());
    id.filter(|id| s.source == ScreenSource::Application && !id.is_empty())
}

/// A file as it is now; one that cannot be read says why.
fn look(name: &str, path: &Path) -> ScreenEntry {
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    let text = match size > LARGEST as u64 {
        true => Err("the file is too large".to_string()),
        false => std::fs::read_to_string(path).map_err(|e| e.to_string()),
    };
    match text {
        Ok(text) => entry(name, false, &text),
        Err(e) => ScreenEntry {
            file: name.into(),
            error: Some(e),
            ..Default::default()
        },
    }
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("xml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use scmon_model::{ScreenDevice, ScreenLayout};

    /// A folder of its own under the build's, gone at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> (Self, State) {
            let exe = std::env::current_exe().unwrap();
            let dir = exe.parent().unwrap().join(format!("screens-test-{name}"));
            let _ = std::fs::remove_dir_all(&dir);
            (Self(dir.clone()), State::at(Some(dir)))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn screen(name: &str) -> ScreenProfile {
        ScreenProfile {
            name: name.into(),
            width: 800.0,
            height: 600.0,
            layouts: vec![ScreenLayout::default()],
            ..Default::default()
        }
    }

    fn names(s: &State) -> Vec<String> {
        s.list().into_iter().map(|e| e.file).collect()
    }

    #[test]
    fn those_of_scmon_can_be_read() {
        for (file, _) in OWN {
            let e = own(file).unwrap();
            assert_eq!(e.error, None, "{file}");
            let s = e.screen.unwrap();
            assert!(!s.layouts[0].items.is_empty(), "{file}");
            let app = s.source == ScreenSource::Application;
            assert_eq!(app, file != TELEMETRY);
            assert!(s.device.is_none());
        }
    }

    #[test]
    fn there_is_always_one_for_the_computer() {
        let (dir, s) = Folder::new("always");
        assert_eq!(names(&s), [PHONE, TABLET, TELEMETRY]);
        s.put("Mine", &screen("Mine"), Some(NEW)).unwrap();
        assert_eq!(names(&s), ["Mine", PHONE, TABLET]);
        // Only one that cannot be read, or one for a phone: as if there were none.
        std::fs::write(dir.0.join("Mine.xml"), "<Screen").unwrap();
        let mut phone = screen("Phone");
        phone.source = ScreenSource::Application;
        s.put("Phone", &phone, None).unwrap();
        assert_eq!(names(&s), ["Mine", "Phone", PHONE, TABLET, TELEMETRY]);
        assert!(s.list()[0].error.is_some() && s.list()[0].screen.is_none());
        s.delete("Mine").unwrap();
        s.delete("phone").unwrap();
        assert_eq!(names(&s).len(), 3);
        assert_eq!(s.delete("Mine"), Err(Refused::Unknown));
        assert_eq!(s.delete(TELEMETRY), Err(Refused::BuiltIn));
        assert_eq!(s.put(PHONE, &phone, None), Err(Refused::BuiltIn));
    }

    #[test]
    fn nobody_overwrites_by_accident() {
        let (_dir, s) = Folder::new("revisions");
        let a = s.put("Desk", &screen("A"), Some(NEW)).unwrap();
        assert_eq!(s.get("Desk"), Some(a.clone()));
        let other = s.put("desk", &screen("B"), Some(NEW));
        assert_eq!(other, Err(Refused::Changed));
        let b = s.put("desk", &screen("B"), Some(&a.revision)).unwrap();
        assert!(b.file == "Desk" && b.revision != a.revision);
        let late = s.put("Desk", &screen("C"), Some(&a.revision));
        assert_eq!(late, Err(Refused::Changed));
        assert_eq!(
            s.put("Gone", &screen("C"), Some(&a.revision)),
            Err(Refused::Changed)
        );
        s.put("Desk", &screen("C"), None).unwrap();
        for bad in ["", "../x", "a/b", "nul", "x."] {
            let r = s.put(bad, &screen("X"), None);
            assert!(matches!(r, Err(Refused::Invalid(_))), "{bad}");
        }
        assert!(matches!(
            s.put("X", &screen(""), None),
            Err(Refused::Invalid(_))
        ));
        assert_eq!(names(&s), ["Desk", PHONE, TABLET]);
    }

    #[test]
    fn a_device_has_its_own_or_that_of_scmon() {
        let (_dir, s) = Folder::new("devices");
        let file = |id: &str, kind| s.for_device(id, kind).map(|e| e.file);
        assert_eq!(file("a", DashboardKind::Phone).as_deref(), Some(PHONE));
        assert_eq!(file("a", DashboardKind::Tablet).as_deref(), Some(TABLET));
        assert_eq!(file("a", DashboardKind::Computer), None);
        let mut mine = screen("Mine");
        mine.source = ScreenSource::Application;
        mine.device = Some(ScreenDevice {
            id: "a".into(),
            name: "Pixel".into(),
        });
        s.put("Mine", &mine, None).unwrap();
        assert_eq!(file("a", DashboardKind::Phone).as_deref(), Some("Mine"));
        assert_eq!(file("b", DashboardKind::Phone).as_deref(), Some(PHONE));
        // Itself again, but no other one.
        s.put("Mine", &mine, None).unwrap();
        let taken = s.put("Second", &mine, None);
        assert_eq!(taken, Err(Refused::DeviceTaken("Mine".into())));
        s.delete("Mine").unwrap();
        assert_eq!(file("a", DashboardKind::Phone).as_deref(), Some(PHONE));
    }
}
