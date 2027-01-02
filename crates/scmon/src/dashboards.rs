//! The dashboards that show ScMon's data, and the layouts sent to them: a dashboard says that it
//! is there and asks for its layout when that is another one. ScMon does not look into a layout.
//! Kept in `dashboards.json` next to the settings.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use scmon_model::{COPILOT, Dashboard, DashboardHello, DashboardKind, DashboardLayout};
use serde::{Deserialize, Serialize};

const FILE: &str = "dashboards.json";
/// Dashboards kept; the one not seen for the longest gives way.
const KEEP: usize = 20;
/// One that said nothing for so long, ms, is not there any more.
const ONLINE: i64 = 12_000;
/// The largest layout, as text.
pub const LARGEST: usize = 256 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Device {
    id: String,
    hello: DashboardHello,
    seen_unix_ms: i64,
    /// It runs on this computer.
    #[serde(skip)]
    local: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<DashboardLayout>,
}

impl Device {
    fn shown(&self, now: i64) -> Dashboard {
        Dashboard {
            id: self.id.clone(),
            name: self.hello.name.clone(),
            app: self.hello.app.clone(),
            kind: self.hello.kind,
            size: self.hello.size,
            online: (0..ONLINE).contains(&(now - self.seen_unix_ms)),
            seen_unix: self.seen_unix_ms / 1000,
            layout: self.layout.as_ref().map(|l| l.name.clone()),
            revision: self.layout.as_ref().map_or(0, |l| l.revision),
        }
    }
}

/// Why a request is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// No such dashboard.
    Unknown,
    /// The layout is for another program.
    OtherApp,
    /// The request itself is wrong.
    Invalid(&'static str),
}

#[derive(Default)]
pub struct State {
    devices: Mutex<Vec<Device>>,
    /// Where they are kept; `None`: nowhere (tests).
    file: Option<PathBuf>,
}

/// A text without control characters, not longer than `most`.
fn short(text: &str, most: usize) -> String {
    let clean = text.chars().filter(|c| !c.is_control()).take(most);
    clean.collect::<String>().trim().to_string()
}

impl State {
    /// With what is kept from before.
    pub fn load() -> Self {
        let file = if cfg!(test) {
            None
        } else {
            crate::settings::data_dir().map(|d| d.join(FILE))
        };
        let devices = file.as_deref().map(read).unwrap_or_default();
        Self {
            devices: Mutex::new(devices),
            file,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Device>> {
        self.devices.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, devices: &[Device]) {
        if let Some(path) = &self.file
            && let Err(e) = write(path, devices)
        {
            log::warn!("{FILE}: {e}");
        }
    }

    /// The dashboard is there. Returns what is kept of it, with the revision of its layout.
    pub fn hello(&self, id: &str, hello: DashboardHello, now: i64) -> Result<Dashboard, Refused> {
        let good = (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
        if !good {
            return Err(Refused::Invalid("the id is 1 to 64 letters and digits"));
        }
        if !hello
            .size
            .iter()
            .all(|v| v.is_finite() && (100.0..=8000.0).contains(v))
        {
            return Err(Refused::Invalid("size is width and height, 100 to 8000"));
        }
        let hello = DashboardHello {
            app: short(&hello.app, 40),
            name: short(&hello.name, 60),
            ..hello
        };
        let mut devices = self.lock();
        let at = devices.iter().position(|d| d.id == id);
        let at = at.unwrap_or_else(|| {
            if devices.len() >= KEEP
                && let Some(oldest) = (0..devices.len()).min_by_key(|i| devices[*i].seen_unix_ms)
            {
                devices.remove(oldest);
            }
            devices.push(Device {
                id: id.into(),
                ..Default::default()
            });
            devices.len() - 1
        });
        // Not each time it says so.
        let news = devices[at].hello != hello;
        devices[at].hello = hello;
        devices[at].seen_unix_ms = now;
        if news {
            self.save(&devices);
        }
        Ok(devices[at].shown(now))
    }

    /// All of them, the ones there now first.
    pub fn list(&self, now: i64) -> Vec<Dashboard> {
        let mut all: Vec<Dashboard> = self.lock().iter().map(|d| d.shown(now)).collect();
        all.sort_by_key(|d| (!d.online, d.name.to_lowercase(), d.id.clone()));
        all
    }

    pub fn kind(&self, id: &str) -> Option<DashboardKind> {
        let devices = self.lock();
        devices.iter().find(|d| d.id == id).map(|d| d.hello.kind)
    }

    /// The dashboard `id` said hello from this computer, or from another one.
    pub fn is_here(&self, id: &str, local: bool) {
        if let Some(d) = self.lock().iter_mut().find(|d| d.id == id) {
            d.local = local;
        }
    }

    /// SC Co-Pilot's main window is open on this computer.
    pub fn window(&self, now: i64) -> bool {
        self.copilot(now, |d| d.hello.window)
    }

    /// SC Co-Pilot runs on this computer.
    pub fn copilot_here(&self, now: i64) -> bool {
        self.copilot(now, |_| true)
    }

    fn copilot(&self, now: i64, is: impl Fn(&Device) -> bool) -> bool {
        let open = |d: &Device| {
            d.local
                && is(d)
                && d.hello.app == COPILOT
                && d.hello.kind == DashboardKind::Computer
                && d.shown(now).online
        };
        self.lock().iter().any(open)
    }

    pub fn layout(&self, id: &str) -> Option<DashboardLayout> {
        let devices = self.lock();
        devices.iter().find(|d| d.id == id)?.layout.clone()
    }

    /// Gives the dashboard a layout, or with `None` its own back.
    pub fn send(
        &self,
        id: &str,
        layout: Option<DashboardLayout>,
        now: i64,
    ) -> Result<Dashboard, Refused> {
        if let Some(l) = &layout {
            if !l.layout.is_object() {
                return Err(Refused::Invalid("layout is an object"));
            }
            if l.layout.to_string().len() > LARGEST {
                return Err(Refused::Invalid("the layout is too large"));
            }
        }
        let mut devices = self.lock();
        let at = devices.iter().position(|d| d.id == id);
        let d = &mut devices[at.ok_or(Refused::Unknown)?];
        if layout.as_ref().is_some_and(|l| l.app != d.hello.app) {
            return Err(Refused::OtherApp);
        }
        // The time: also another number than another ScMon gave it.
        let before = d.layout.as_ref().map_or(0, |l| l.revision);
        d.layout = layout.map(|l| DashboardLayout {
            app: l.app,
            name: short(&l.name, 60),
            revision: (now.max(1) as u64).max(before + 1),
            layout: l.layout,
        });
        let shown = d.shown(now);
        self.save(&devices);
        Ok(shown)
    }
}

fn read(path: &Path) -> Vec<Device> {
    let Ok(text) = std::fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice(&text).unwrap_or_else(|e| {
        log::warn!("{FILE} is invalid, kept as dashboards.bad.json: {e}");
        let _ = std::fs::copy(path, path.with_extension("bad.json"));
        Vec::new()
    })
}

fn write(path: &Path, devices: &[Device]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string(devices)?)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn phone() -> DashboardHello {
        DashboardHello {
            name: "Pixel\n 8".into(),
            app: "sccopilot".into(),
            kind: DashboardKind::Phone,
            size: [1249.0, 572.0],
            window: false,
        }
    }

    #[test]
    fn a_layout_reaches_its_device() {
        let s = State::default();
        let at = 1_000_000;
        assert_eq!(s.send("a", None, at), Err(Refused::Unknown));
        let d = s.hello("a", phone(), at).unwrap();
        assert_eq!(
            (d.name.as_str(), d.revision, d.online),
            ("Pixel 8", 0, true)
        );
        let sent = DashboardLayout {
            app: "sccopilot".into(),
            name: "Mine".into(),
            revision: 7,
            layout: json!({"screens": []}),
        };
        let first = s.send("a", Some(sent.clone()), at + 1).unwrap().revision;
        // Another number each time, also within one millisecond.
        let second = s.send("a", Some(sent), at + 1).unwrap().revision;
        assert!(first > 7 && second > first);
        assert_eq!(s.hello("a", phone(), at + 2).unwrap().revision, second);
        assert_eq!(s.layout("a").unwrap().revision, second);
        let other = DashboardLayout {
            app: "deck".into(),
            layout: json!({}),
            ..Default::default()
        };
        assert_eq!(s.send("a", Some(other), at), Err(Refused::OtherApp));
        // Its own again.
        s.send("a", None, at + 3).unwrap();
        assert_eq!(s.hello("a", phone(), at + 4).unwrap().revision, 0);
        assert_eq!(s.layout("a"), None);
        assert!(!s.list(at + 60_000)[0].online);
    }

    #[test]
    fn only_a_window_here_counts() {
        let s = State::default();
        let open = |window| DashboardHello {
            window,
            kind: DashboardKind::Computer,
            ..phone()
        };
        let p = DashboardHello {
            window: true,
            ..phone()
        };
        s.hello("p", p, 1000).unwrap();
        s.is_here("p", true);
        s.hello("a", open(true), 1000).unwrap();
        assert!(!s.window(1000), "it may be anywhere");
        s.is_here("a", true);
        assert!(s.window(1000) && !s.window(1000 + ONLINE));
        s.hello("a", open(false), 2000).unwrap();
        assert!(!s.window(2000));
    }

    #[test]
    fn wrong_ones_are_refused() {
        let s = State::default();
        for id in ["", "../x", "a b", &"x".repeat(65)] {
            assert!(s.hello(id, phone(), 1).is_err(), "{id}");
        }
        for size in [[f32::NAN, 500.0], [0.0, 500.0], [500.0, 1e9]] {
            let h = DashboardHello { size, ..phone() };
            assert!(s.hello("a", h, 1).is_err());
        }
        s.hello("a", phone(), 1).unwrap();
        for layout in [json!([1]), json!({"x": "y".repeat(LARGEST)})] {
            let l = DashboardLayout {
                layout,
                ..Default::default()
            };
            assert!(matches!(s.send("a", Some(l), 2), Err(Refused::Invalid(_))));
        }
    }

    #[test]
    fn the_oldest_gives_way() {
        let s = State::default();
        for i in 0..=KEEP {
            s.hello(&format!("d{i}"), phone(), i as i64 + 1).unwrap();
        }
        let all = s.list(100);
        assert_eq!(all.len(), KEEP);
        assert!(!all.iter().any(|d| d.id == "d0"));
    }
}
