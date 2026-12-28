//! What the ship's scanner found, for the overlay. The telemetry does not have it, so the number
//! at the scan ping is read off the screen (reader.rs), at the place of the overlay's scan element
//! and only while the game is in front and the ship in its scanning mode; signatures.rs says what
//! it stands for. The pictures stay in memory.
//!
//! How often to look and what to believe are Smart Citizen's (see NOTICE), like the two
//! modules.

mod reader;
mod signatures;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub use reader::Picture;
pub use signatures::Deposit;

use scmon_model::OperatorMode;

use crate::hub::Hub;
use crate::platform::{self, Screen};
use crate::resources::View;

const EVERY: Duration = Duration::from_millis(250);
/// A new number is looked at again this soon: long enough for the game to draw a new picture.
const AGAIN: Duration = Duration::from_millis(60);
/// It stays this long after it was last seen.
const HOLD: Duration = Duration::from_millis(1500);
/// The window says where to read a few times a second; not for this long: it is stuck.
const TARGET: Duration = Duration::from_secs(3);
/// How many results are kept.
const RECENT: usize = 8;

/// Both on the desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    /// The game's picture: its height gives the size of the digits.
    pub picture: Screen,
    /// Where the number is expected.
    pub zone: Screen,
}

impl Target {
    /// The part of the zone inside the picture.
    fn area(&self) -> Option<Screen> {
        let (p, z) = (self.picture, self.zone);
        let (x, y) = (z.x.max(p.x), z.y.max(p.y));
        let width = (z.x + z.width).min(p.x + p.width) - x;
        let height = (z.y + z.height).min(p.y + p.height) - y;
        (width > 0 && height > 0).then_some(Screen {
            x,
            y,
            width,
            height,
        })
    }
}

/// A number read off the scanner and what it can be.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub value: u32,
    pub found: Vec<(u32, Deposit)>,
}

#[derive(Default)]
struct Inner {
    /// What to read, while it may be.
    target: Option<(Target, Instant)>,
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

    /// What to read, while the overlay is to show what is scanned.
    pub fn look_at(&self, target: Option<Target>) {
        self.lock().target = target.map(|t| (t, Instant::now()));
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

/// The newest first, each number once.
fn remember(recent: &mut VecDeque<Reading>, r: &Reading) {
    recent.retain(|old| old.value != r.value);
    recent.push_front(r.clone());
    recent.truncate(RECENT);
}

/// The ship is in its scanning mode, or the game does not say which one it is in.
fn scanning(hub: &Hub) -> bool {
    let player = View::new(hub).player();
    if !hub.link().connected {
        return true;
    }
    // Connected, but nobody in the world: the menu, a loading screen.
    let Some(player) = player.data.filter(|_| !player.meta.stale) else {
        return false;
    };
    match player.operator_mode.unwrap_or_default() {
        OperatorMode::Scanning => true,
        // On foot there is no scanner either way.
        OperatorMode::Unknown => {
            let snap = hub.snapshot.read().unwrap_or_else(PoisonError::into_inner);
            snap.vehicle.as_ref().is_some_and(|v| v.fresh())
                || snap.turret.as_ref().is_some_and(|t| t.fresh())
        }
        _ => false,
    }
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
    let mut last = None;
    loop {
        std::thread::sleep(wait);
        wait = EVERY;
        let target = hub.scan.lock().target;
        let target = target
            .filter(|(_, at)| at.elapsed() < TARGET)
            .map(|(t, _)| t)
            .filter(|_| scanning(hub));
        let value = target.and_then(|t| {
            let digit = reader::DIGIT_PX_AT_1600 * f64::from(t.picture.height) / 1600.0;
            reader::read(&platform::capture(t.area()?)?, digit)
        });
        if steady.read(value, Instant::now()) {
            wait = AGAIN;
        }
        let shown = steady.shown.map(|(v, _)| v);
        if last == shown {
            continue;
        }
        last = shown;
        // A number that no deposit has is something else on the HUD, or misread: no result.
        let now = shown
            .map(|value| (value, signatures::decode(value)))
            .filter(|(_, found)| !found.is_empty())
            .map(|(value, found)| Reading {
                value,
                found: signatures::plausible(found, in_space(&View::new(hub))),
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
        for v in [3_170, 7_200, 3_170] {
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
    fn only_inside_the_game() {
        let at = |x, y, width, height| Screen {
            x,
            y,
            width,
            height,
        };
        let area = |zone| {
            let picture = at(-3440, 100, 1600, 900);
            Target { picture, zone }.area()
        };
        assert_eq!(area(at(-3000, 200, 300, 90)), Some(at(-3000, 200, 300, 90)));
        assert_eq!(area(at(-3500, 50, 300, 90)), Some(at(-3440, 100, 240, 40)));
        assert_eq!(area(at(0, 200, 300, 90)), None);
    }

    /// Only the scanning mode, unless the game does not say.
    #[test]
    fn only_while_scanning() {
        use crate::pb::{self, ActorOperatorMode as M};
        let hub = Hub::new(scmon_model::Settings::default());
        assert!(scanning(&hub));
        hub.update_link(|l| l.connected = true);
        assert!(!scanning(&hub));
        for (mode, reads) in [
            (Some(M::Scanning), true),
            (Some(M::Flight), false),
            (Some(M::Inactive), false),
            (None, false),
        ] {
            let state = pb::ActorState {
                operator_mode: mode.map(|m| m as i32),
                ..Default::default()
            };
            hub.push_frame(pb::TelemetryStreamResponse {
                actor: Some(pb::ActorFrame {
                    state: Some(state),
                    ..Default::default()
                }),
                ..Default::default()
            });
            assert_eq!(scanning(&hub), reads, "{mode:?}");
        }
        // No mode, but in a ship.
        hub.push_frame(pb::TelemetryStreamResponse {
            vehicle: Some(pb::VehicleFrame::default()),
            ..Default::default()
        });
        assert!(scanning(&hub));
    }
}
