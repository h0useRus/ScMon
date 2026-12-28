//! The messages (`/vehicle/messages`): missile, proximity, terrain (gpws.rs), hull and shields
//! (level.rs), found in the telemetry on a thread of their own, for the overlay, ScCoPilot and
//! any other program. Said aloud here (sc-voice) when the player wants it, whatever window is
//! open and in the tray.

mod gpws;
mod level;

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use sc_voice::{Script, Speaker};
use scmon_model::{
    ActiveMessage, Envelope, MasterModeKind, Message, MessageSettings, Messages, VehicleKind, Voice,
};

use crate::hub::Hub;
use crate::resources::View;
use gpws::Callout;
use level::Level;

/// How often the telemetry is looked at.
const EVERY: Duration = Duration::from_millis(100);
/// Out of the vehicle this long: whatever was in force is over.
const LEFT: Duration = Duration::from_secs(10);
/// How long a test is shown.
const TEST: Duration = Duration::from_secs(4);

/// A message in force and whether it flashes.
type Found = (Message, bool);

#[derive(Default)]
struct Inner {
    active: Vec<ActiveMessage>,
    test: Option<(Message, Instant)>,
    /// To say once, whatever is switched on.
    say: Option<(Message, Speaker)>,
}

/// What is in force, in the [`Hub`].
#[derive(Default)]
pub struct State {
    inner: Mutex<Inner>,
    /// Called when something changed (the window draws the overlay).
    pub wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn now(&self) -> Messages {
        let s = self.lock();
        Messages {
            active: s.active.clone(),
            test: s.test.filter(|(_, at)| at.elapsed() < TEST).map(|(m, _)| m),
        }
    }

    /// Shows a message for a few seconds, whatever is switched on, and says it.
    pub fn try_out(&self, message: Message, voice: Voice) {
        self.lock().test = Some((message, Instant::now()));
        self.say(message, voice, false);
    }

    pub fn say(&self, message: Message, voice: Voice, alien: bool) {
        let male = voice == Voice::Male;
        self.lock().say = Some((message, Speaker { male, alien }));
    }
}

/// What of `found` the player wants to see; the milder of two only without the other.
fn wanted(found: &[Found], s: &MessageSettings) -> Vec<ActiveMessage> {
    let on = || found.iter().filter(|(m, _)| s.switches(*m).show);
    let milder: Vec<_> = on().filter_map(|(m, _)| m.milder()).collect();
    on().filter(|(m, _)| !milder.contains(m))
        .map(|(m, flashing)| ActiveMessage::new(*m, *flashing, s.switches(*m).voice))
        .collect()
}

fn limits(s: &MessageSettings, critical: Message, low: Message) -> level::Limits {
    level::Limits {
        low: s.threshold(low) / 100.0,
        critical: s.threshold(critical) / 100.0,
    }
}

/// The data of a resource while the game sends it.
fn fresh<T>(e: Envelope<T>) -> Option<T> {
    e.data.filter(|_| e.meta.available && !e.meta.stale)
}

#[derive(Default)]
struct Finder {
    ground: gpws::Monitor,
    hull: level::Monitor,
    shields: level::Monitor,
    guard: level::ShieldGuard,
}

impl Finder {
    /// Everything the telemetry says at `t` (seconds), the most urgent first, whatever is
    /// switched on.
    fn find(&mut self, view: &View, t: f64, s: &MessageSettings) -> Vec<Found> {
        let vehicle = fresh(view.vehicle());
        let v = vehicle.as_ref();
        let ship = v.map_or("", |v| v.class_name.as_str());
        let flight = fresh(view.flight());
        let f = flight.as_ref();
        let ground = self.ground.update(&gpws::Sample {
            t,
            radar_m: f.and_then(|f| f.radar_altitude_m),
            vertical_mps: f.map_or(0.0, |f| f.vertical_speed_mps),
            speed_mps: f.map_or(0.0, |f| f.speed_mps),
            gear_out: fresh(view.landing_gear()).is_some_and(|g| {
                [g.gear, g.vtol]
                    .iter()
                    .any(|d| d.and_then(|d| d.is_out()) == Some(true))
            }),
            landed: v.and_then(|v| v.is_landed).unwrap_or(false),
            flying: f.is_some() && v.map(|v| v.kind) == Some(VehicleKind::Spaceship),
            terrain_m: s.threshold(Message::Terrain),
            too_low_m: s.threshold(Message::TooLowTerrain),
        });
        let hull = self.hull.update(
            t,
            ship,
            v.and_then(|v| v.health_ratio),
            limits(s, Message::HullCritical, Message::HullLow),
        );
        // Off by the pilot, or down for the quantum drive: that is no damage.
        let on = fresh(view.power()).is_none_or(|p| p.shield_generators && p.shield_emitters)
            && fresh(view.master_mode()).is_none_or(|m| m.mode != MasterModeKind::Nav);
        let shield_limits = limits(s, Message::ShieldsCritical, Message::ShieldsLow);
        let shields = fresh(view.shields()).map(|s| s.level_ratio);
        let shields = self.guard.level(ship, shields, on, shield_limits.low);
        let shields = self.shields.update(t, ship, shields, shield_limits);

        let mut found = Vec::new();
        match ground {
            Some(Callout::PullUp) => found.push((Message::PullUp, false)),
            Some(Callout::Terrain) => found.push((Message::Terrain, false)),
            Some(Callout::TooLowTerrain) => found.push((Message::TooLowTerrain, false)),
            None => {}
        }
        if let Some(w) = fresh(view.warnings()) {
            for (l, m) in [(w.misl, Message::Missile), (w.prox, Message::Proximity)] {
                if l.is_major() || l.is_minor() {
                    found.push((m, l.is_flashing()));
                }
            }
        }
        for (level, critical) in [
            (hull, Message::HullCritical),
            (shields, Message::ShieldsCritical),
        ] {
            if level == Some(Level::Critical) {
                found.push((critical, true));
            }
            if let (Some(_), Some(low)) = (level, critical.milder()) {
                found.push((low, false));
            }
        }
        found.sort_by_key(|(m, _)| Message::ALL.iter().position(|a| a == m));
        found
    }
}

/// Starts the watching thread; it lives as long as the program.
pub fn start(hub: Arc<Hub>) {
    let spawned = std::thread::Builder::new()
        .name("messages".into())
        .spawn(move || watch(&hub));
    if let Err(e) = spawned {
        log::error!("the messages' thread: {e}");
    }
}

fn watch(hub: &Hub) {
    let dirs = crate::settings::sound_dirs();
    let voice = sc_voice::speaker(dirs.clone(), || sc_voice::Player);
    let start = Instant::now();
    let mut finder = Finder::default();
    let mut script = Script::new(dirs.clone());
    loop {
        std::thread::sleep(EVERY);
        if let Some(line) = hub.messages.lock().say.take() {
            let _ = voice.send(line);
        }
        let settings = hub.settings.borrow().messages.clone();
        let t = start.elapsed().as_secs_f64();
        let seated = hub
            .snapshot
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .vehicle
            .as_ref()
            .is_some_and(|v| v.age() < LEFT);
        let mut alien = false;
        let active = if seated {
            let view = View::new(hub);
            alien = view
                .vehicle()
                .data
                .is_some_and(|v| sc_ui::makers::alien(&v.manufacturer, &v.class_name));
            wanted(&finder.find(&view, t, &settings), &settings)
        } else {
            finder = Finder::default();
            Vec::new()
        };
        if settings.sound {
            let spoken: Vec<Message> = active
                .iter()
                .filter(|m| m.spoken)
                .map(|m| m.message)
                .collect();
            let male = settings.voice == Voice::Male;
            let who = Speaker { male, alien };
            if let Some(m) = script.next(t, &spoken, who) {
                let _ = voice.send((m, who));
            }
        } else {
            script = Script::new(dirs.clone());
        }
        let changed = {
            let mut s = hub.messages.lock();
            let changed = s.active != active;
            s.active = active;
            changed
        };
        if changed && let Some(wake) = hub.messages.wake.get() {
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scmon_model::Switches;

    fn off(ids: &[&str]) -> MessageSettings {
        let switches = Switches {
            show: false,
            ..Switches::default()
        };
        MessageSettings {
            list: ids.iter().map(|id| (id.to_string(), switches)).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_milder_one_only_without_the_other() {
        use Message::{HullCritical, HullLow, ShieldsLow};
        let found = [HullCritical, HullLow, ShieldsLow].map(|m| (m, false));
        let shown = |off_ids: &[&str]| -> Vec<Message> {
            let list = wanted(&found, &off(off_ids));
            list.iter().map(|m| m.message).collect()
        };
        assert_eq!(shown(&[]), [HullCritical, ShieldsLow]);
        assert_eq!(shown(&["hull_critical"]), [HullLow, ShieldsLow]);
        assert_eq!(shown(&["hull_low", "shields_low"]), [HullCritical]);
    }

    #[test]
    fn a_test_is_shown_whatever_is_on() {
        let hub = Hub::new(scmon_model::Settings::default());
        assert!(!View::new(&hub).messages().meta.available);
        hub.messages.try_out(Message::PullUp, Voice::Male);
        let e = View::new(&hub).messages();
        assert_eq!(e.data.unwrap().test, Some(Message::PullUp));
        assert!(hub.messages.lock().say.is_some_and(|(_, who)| who.male));
    }
}
