//! What the ship's scanner found, for the overlay. The telemetry does not have it, so the number
//! at the scan ping is read off the screen (reader.rs), only while the game is in front and the
//! overlay shows it; signatures.rs says what it stands for. The pictures stay in memory.
//!
//! Where the number is and how often to look are Smart Citizen's (see NOTICE), like the two
//! modules.

mod reader;
mod signatures;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub use reader::Picture;
pub use signatures::Deposit;

use crate::hub::Hub;
use crate::platform::{self, Screen};
use crate::resources::View;

/// Where the scanner's number is in the game's picture: from the left, from the top, width, height.
const REGION: [f64; 4] = [0.38, 0.28, 0.24, 0.17];
const EVERY: Duration = Duration::from_millis(250);
/// A new number is looked at again this soon: long enough for the game to draw a new picture.
const AGAIN: Duration = Duration::from_millis(60);
/// It stays this long after it was last seen.
const HOLD: Duration = Duration::from_millis(1500);
/// The window says where to read a few times a second; not for this long: it is stuck.
const TARGET: Duration = Duration::from_secs(3);
/// How many results are kept.
const RECENT: usize = 8;

/// A number read off the scanner and what it can be; nothing for an unknown one.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub value: u32,
    pub found: Vec<(u32, Deposit)>,
}

#[derive(Default)]
struct Inner {
    /// Where the game's picture is, while it may be read.
    target: Option<(Screen, Instant)>,
    now: Option<Reading>,
    recent: VecDeque<Reading>,
}

/// What the scanner found, in the [`Hub`].
#[derive(Default)]
pub struct State(Mutex<Inner>);

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where the game's picture is on the desktop, while the overlay is to show what is scanned
    /// there.
    pub fn look_at(&self, picture: Option<Screen>) {
        self.lock().target = picture.map(|s| (s, Instant::now()));
    }

    pub fn now(&self) -> Option<Reading> {
        self.lock().now.clone()
    }

    /// The last results, the newest first.
    pub fn recent(&self) -> Vec<Reading> {
        self.lock().recent.iter().cloned().collect()
    }
}

/// Which number to believe: a new one only when it was read twice in a row.
#[derive(Default)]
struct Steady {
    shown: Option<(u32, Instant)>,
    candidate: Option<(u32, Instant)>,
}

impl Steady {
    /// Takes the number read at `t`; true: it is new, look again at once.
    fn read(&mut self, value: Option<u32>, t: Instant) -> bool {
        let old = |at: Instant| t.saturating_duration_since(at) > HOLD;
        self.shown = self.shown.filter(|(_, at)| !old(*at));
        self.candidate = self.candidate.filter(|(_, at)| !old(*at));
        let Some(value) = value else { return false };
        let is = |v: Option<(u32, Instant)>| v.is_some_and(|(v, _)| v == value);
        if is(self.shown) || is(self.candidate) {
            self.shown = Some((value, t));
            self.candidate = None;
            return false;
        }
        self.candidate = Some((value, t));
        true
    }
}

/// The newest first, each number once; an unknown one is no result.
fn remember(recent: &mut VecDeque<Reading>, r: &Reading) {
    if r.found.is_empty() {
        return;
    }
    recent.retain(|old| old.value != r.value);
    recent.push_front(r.clone());
    recent.truncate(RECENT);
}

fn region(s: Screen) -> Screen {
    let part = |k: f64, of: i32| (k * f64::from(of)).round() as i32;
    Screen {
        x: s.x + part(REGION[0], s.width),
        y: s.y + part(REGION[1], s.height),
        width: part(REGION[2], s.width),
        height: part(REGION[3], s.height),
    }
}

/// The game says that the player is in no vehicle: nothing to scan with.
fn on_foot(hub: &Hub) -> bool {
    let connected = hub.link().connected;
    let snap = hub.snapshot.read().unwrap_or_else(PoisonError::into_inner);
    connected
        && !snap.vehicle.as_ref().is_some_and(|v| v.fresh())
        && !snap.turret.as_ref().is_some_and(|t| t.fresh())
}

/// Far from any surface. Landed there is no altitude either.
fn in_space(view: &View) -> bool {
    let landed = view
        .vehicle()
        .data
        .is_none_or(|v| v.is_landed != Some(false));
    let flight = view.flight();
    let known = flight.meta.available && !flight.meta.stale;
    let Some(f) = flight.data.filter(|_| known) else {
        return false;
    };
    !landed
        && f.altitude_m.is_none()
        && f.radar_altitude_m.is_none()
        && f.atmospheric_density == 0.0
}

/// Starts the reading thread; it lives as long as the program.
pub fn start(hub: Arc<Hub>) {
    let spawned = std::thread::Builder::new()
        .name("scan".into())
        .spawn(move || watch(&hub));
    if let Err(e) = spawned {
        log::error!("the scanner's thread: {e}");
    }
}

fn watch(hub: &Hub) {
    let mut steady = Steady::default();
    let mut wait = EVERY;
    loop {
        std::thread::sleep(wait);
        wait = EVERY;
        let target = hub.scan.lock().target;
        let screen = target
            .filter(|(_, at)| at.elapsed() < TARGET)
            .map(|(s, _)| s)
            .filter(|_| !on_foot(hub));
        let value = screen.and_then(|s| {
            let digit = reader::DIGIT_PX_AT_1600 * f64::from(s.height) / 1600.0;
            reader::read(&platform::capture(region(s))?, digit)
        });
        if steady.read(value, Instant::now()) {
            wait = AGAIN;
        }
        let shown = steady.shown.map(|(v, _)| v);
        let changed = hub.scan.lock().now.as_ref().map(|r| r.value) != shown;
        if !changed {
            continue;
        }
        let now = shown.map(|value| Reading {
            value,
            found: signatures::plausible(signatures::decode(value), in_space(&View::new(hub))),
        });
        log::debug!("scan: {now:?}");
        {
            let mut s = hub.scan.lock();
            if let Some(r) = &now {
                remember(&mut s.recent, r);
            }
            s.now = now;
        }
        if let Some(wake) = hub.messages.wake.get() {
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_has_to_be_read_twice() {
        let start = Instant::now();
        let mut s = Steady::default();
        let mut read = |value, ms| {
            let again = s.read(value, start + Duration::from_millis(ms));
            (s.shown.map(|(v, _)| v), again)
        };
        assert_eq!(read(Some(7_200), 0), (None, true));
        assert_eq!(read(Some(7_200), 60), (Some(7_200), false));
        // A misread between two good ones changes nothing.
        assert_eq!(read(Some(7_280), 300), (Some(7_200), true));
        assert_eq!(read(Some(7_200), 360), (Some(7_200), false));
        assert_eq!(read(Some(7_280), 600), (Some(7_200), true));
        assert_eq!(read(Some(10_200), 660), (Some(7_200), true));
        assert_eq!(read(Some(10_200), 720), (Some(10_200), false));
        // Gone for a moment, then for good.
        assert_eq!(read(None, 2_000), (Some(10_200), false));
        assert_eq!(read(None, 2_300), (None, false));
        // Seen once long ago is not seen twice.
        assert_eq!(read(Some(3_170), 3_000), (None, true));
        assert_eq!(read(Some(3_170), 9_000), (None, true));
    }

    #[test]
    fn results_are_kept_once() {
        let reading = |value| Reading {
            value,
            found: signatures::decode(value),
        };
        let mut recent = VecDeque::new();
        for v in [3_170, 7_200, 3_170, 15_697] {
            remember(&mut recent, &reading(v));
        }
        let values: Vec<_> = recent.iter().map(|r| r.value).collect();
        assert_eq!(values, [3_170, 7_200]);
        for n in 1..=20 {
            remember(&mut recent, &reading(n * 2_000));
        }
        assert_eq!(recent.len(), RECENT);
        assert_eq!(recent[0].value, 40_000);
    }

    #[test]
    fn the_region_is_on_its_screen() {
        let s = Screen {
            x: -3440,
            y: 100,
            width: 3440,
            height: 1440,
        };
        let r = region(s);
        assert_eq!((r.x, r.y, r.width, r.height), (-2133, 503, 826, 245));
    }
}
