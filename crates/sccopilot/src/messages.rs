//! The messages of the flight display: missile, proximity, terrain (gpws.rs), hull and shields
//! (level.rs). Each can be switched off, and its voice (voice.rs) apart from it.
//!
//! They are found on their own thread with their own stream from ScMon, so they are spoken
//! whatever page is shown and while the window is minimized. [Messages::shown] is all a display
//! needs to know.

use std::collections::BTreeMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use scmon_client::{Client, Live};
use scmon_model::{
    Flight, LandingGear, MasterMode, MasterModeKind, Power, Shields, Vehicle, VehicleKind, Warnings,
};
use serde::{Deserialize, Serialize};

use crate::gpws::{self, Callout};
use crate::level::{self, Level};
use crate::settings::Settings;
use crate::voice::{self, Script, Speaker};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    PullUp,
    Missile,
    Terrain,
    TooLowTerrain,
    HullCritical,
    ShieldsCritical,
    HullLow,
    ShieldsLow,
    Proximity,
}

impl Message {
    /// The most urgent first: said in this order.
    pub const ALL: [Message; 9] = [
        Message::PullUp,
        Message::Missile,
        Message::Terrain,
        Message::TooLowTerrain,
        Message::HullCritical,
        Message::ShieldsCritical,
        Message::HullLow,
        Message::ShieldsLow,
        Message::Proximity,
    ];

    /// The same, as the settings list them: those without a threshold first, then what belongs
    /// together one under another.
    pub const LISTED: [Message; 9] = [
        Message::PullUp,
        Message::Missile,
        Message::Proximity,
        Message::Terrain,
        Message::TooLowTerrain,
        Message::HullLow,
        Message::HullCritical,
        Message::ShieldsLow,
        Message::ShieldsCritical,
    ];

    /// Its name in the settings, of its clips and (with `msg-`) of its description.
    pub fn id(self) -> &'static str {
        match self {
            Message::PullUp => "pull_up",
            Message::Missile => "missile",
            Message::Terrain => "terrain",
            Message::TooLowTerrain => "too_low_terrain",
            Message::HullCritical => "hull_critical",
            Message::ShieldsCritical => "shields_critical",
            Message::HullLow => "hull_low",
            Message::ShieldsLow => "shields_low",
            Message::Proximity => "proximity",
        }
    }

    /// Shown on the display (aviation English, like the voice).
    pub fn label(self) -> &'static str {
        match self {
            Message::PullUp => "PULL UP",
            Message::Missile => "MISSILE",
            Message::Terrain => "TERRAIN",
            Message::TooLowTerrain => "TOO LOW TERRAIN",
            Message::HullCritical => "HULL CRITICAL",
            Message::ShieldsCritical => "SHIELDS CRITICAL",
            Message::HullLow => "HULL LOW",
            Message::ShieldsLow => "SHIELDS LOW",
            Message::Proximity => "PROXIMITY",
        }
    }

    /// An amber caution, else a red warning.
    pub fn is_caution(self) -> bool {
        matches!(
            self,
            Message::Terrain | Message::TooLowTerrain | Message::HullLow | Message::ShieldsLow
        )
    }

    /// Drawn in the middle of the attitude, not in the warning area.
    pub fn is_terrain(self) -> bool {
        matches!(
            self,
            Message::PullUp | Message::Terrain | Message::TooLowTerrain
        )
    }

    /// The value it begins at, if the user can set one.
    pub fn threshold(self) -> Option<Threshold> {
        let percent = |default| Threshold {
            default,
            min: 1.0,
            max: 95.0,
            step: 1.0,
            unit: " %",
        };
        Some(match self {
            Message::HullLow | Message::ShieldsLow => percent(30.0),
            Message::HullCritical | Message::ShieldsCritical => percent(15.0),
            Message::Terrain => Threshold {
                default: gpws::CEILING_M,
                min: 100.0,
                max: gpws::CEILING_M,
                step: 100.0,
                unit: " m",
            },
            Message::TooLowTerrain => Threshold {
                default: gpws::TOO_LOW_M,
                min: 10.0,
                max: 500.0,
                step: 5.0,
                unit: " m",
            },
            Message::PullUp | Message::Missile | Message::Proximity => return None,
        })
    }

    pub fn more_urgent(self, than: Message) -> bool {
        let rank = |m| Self::ALL.iter().position(|a| *a == m);
        rank(self) < rank(than)
    }

    /// The milder message of the same thing: out of place while this one is shown.
    pub fn milder(self) -> Option<Message> {
        match self {
            Message::HullCritical => Some(Message::HullLow),
            Message::ShieldsCritical => Some(Message::ShieldsLow),
            _ => None,
        }
    }
}

/// What the user can set for a message to begin at, in `unit`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threshold {
    pub default: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub unit: &'static str,
}

/// The user's switches of one message.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switches {
    pub show: bool,
    /// Spoken, when shown and the voice is on.
    pub voice: bool,
    /// Another value than [Message::threshold]'s, in its unit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f32>,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            show: true,
            voice: true,
            threshold: None,
        }
    }
}

/// By [Message::id]; one without an entry is on.
pub type Choice = BTreeMap<String, Switches>;

fn switches(choice: &Choice, m: Message) -> Switches {
    choice.get(m.id()).copied().unwrap_or_default()
}

/// Where a message begins, in the unit of its threshold; 0 when it has none.
pub fn threshold(choice: &Choice, m: Message) -> f32 {
    m.threshold().map_or(0.0, |t| {
        let own = switches(choice, m).threshold.filter(|v| v.is_finite());
        own.unwrap_or(t.default).clamp(t.min, t.max)
    })
}

fn limits(choice: &Choice, critical: Message, low: Message) -> level::Limits {
    level::Limits {
        low: threshold(choice, low) / 100.0,
        critical: threshold(choice, critical) / 100.0,
    }
}

/// A message in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub message: Message,
    pub flashing: bool,
}

/// How long a test stays on the display, s.
const TEST_S: f64 = 4.0;

#[derive(Default)]
struct State {
    /// Everything the telemetry says, whatever is switched on.
    found: Vec<Shown>,
    choice: Choice,
    /// The voice is on.
    sound: bool,
    male: bool,
    test: Option<(Message, Instant)>,
    stop: bool,
}

/// What of `found` the user wants to see; the milder of two only without the other.
fn wanted(found: &[Shown], choice: &Choice) -> Vec<Shown> {
    let on: Vec<Shown> = found
        .iter()
        .copied()
        .filter(|s| switches(choice, s.message).show)
        .collect();
    let milder: Vec<_> = on.iter().filter_map(|s| s.message.milder()).collect();
    on.into_iter()
        .filter(|s| !milder.contains(&s.message))
        .collect()
}

/// The watching thread; dropping this stops it.
pub struct Messages {
    state: Arc<Mutex<State>>,
    speaker: Sender<(Message, Speaker)>,
    ctx: egui::Context,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Messages {
    pub fn start(client: &Client, settings: &Settings, ctx: egui::Context) -> Self {
        let own = Self {
            state: Arc::default(),
            speaker: voice::speaker(),
            ctx,
        };
        own.apply(settings);
        let (client, state) = (client.clone(), own.state.clone());
        let (speaker, ctx) = (own.speaker.clone(), own.ctx.clone());
        let _ = std::thread::Builder::new()
            .name("messages".into())
            .spawn(move || watch(client, &state, &speaker, ctx));
        own
    }

    /// Takes over the user's choice.
    pub fn apply(&self, s: &Settings) {
        let mut state = lock(&self.state);
        state.choice = s.messages.clone();
        state.sound = s.sound;
        state.male = s.voice == voice::MALE;
    }

    /// The messages to show, the most urgent first.
    pub fn shown(&self) -> Vec<Shown> {
        let s = lock(&self.state);
        wanted(&s.found, &s.choice)
    }

    /// The message being tried out.
    pub fn test(&self) -> Option<Message> {
        let left = |at: Instant| TEST_S - at.elapsed().as_secs_f64();
        let test = lock(&self.state).test;
        test.filter(|(_, at)| left(*at) > 0.0).map(|(m, _)| m)
    }

    /// Shows a message for a few seconds, whatever is switched on, and says it.
    pub fn try_out(&self, message: Message, voice: &str) {
        lock(&self.state).test = Some((message, Instant::now()));
        let who = Speaker {
            male: voice == voice::MALE,
            alien: false,
        };
        let _ = self.speaker.send((message, who));
        self.ctx
            .request_repaint_after(Duration::from_secs_f64(TEST_S + 0.05));
    }

    /// Says one message as an alien ship's computer.
    pub fn say_alien(&self, voice: &str) {
        let who = Speaker {
            male: voice == voice::MALE,
            alien: true,
        };
        let _ = self.speaker.send((Message::HullLow, who));
    }
}

impl Drop for Messages {
    fn drop(&mut self) {
        lock(&self.state).stop = true;
    }
}

const RESOURCES: &[&str] = &[
    "vehicle",
    "vehicle/flight",
    "vehicle/landing-gear",
    "vehicle/warnings",
    "vehicle/shields",
    "vehicle/power",
    "vehicle/master-mode",
];

/// The data of a resource while the game sends it.
fn fresh<T: serde::de::DeserializeOwned>(live: &Live, name: &str) -> Option<T> {
    let e = live.get::<T>(name);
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
    fn find(&mut self, live: &Live, t: f64, choice: &Choice) -> Vec<Shown> {
        let flight = fresh::<Flight>(live, "vehicle/flight");
        let gear = live.data::<LandingGear>("vehicle/landing-gear");
        let last = live.data::<Vehicle>("vehicle");
        let ship = last.as_ref().map_or("", |v| v.class_name.as_str());
        let f = flight.as_ref();
        let ground = self.ground.update(&gpws::Sample {
            t,
            radar_m: f.and_then(|f| f.radar_altitude_m),
            vertical_mps: f.map_or(0.0, |f| f.vertical_speed_mps),
            speed_mps: f.map_or(0.0, |f| f.speed_mps),
            gear_out: gear.is_some_and(|g| {
                [g.gear, g.vtol]
                    .iter()
                    .any(|d| d.and_then(|d| d.is_out()) == Some(true))
            }),
            landed: last.as_ref().and_then(|v| v.is_landed).unwrap_or(false),
            flying: f.is_some() && last.as_ref().map(|v| v.kind) == Some(VehicleKind::Spaceship),
            terrain_m: threshold(choice, Message::Terrain),
            too_low_m: threshold(choice, Message::TooLowTerrain),
        });
        let hull = fresh::<Vehicle>(live, "vehicle").and_then(|v| v.health_ratio);
        let hull_limits = limits(choice, Message::HullCritical, Message::HullLow);
        let hull = self.hull.update(t, ship, hull, hull_limits);
        // Off by the pilot, or down for the quantum drive: that is no damage.
        let on = live
            .data::<Power>("vehicle/power")
            .is_none_or(|p| p.shield_generators && p.shield_emitters)
            && live
                .data::<MasterMode>("vehicle/master-mode")
                .is_none_or(|m| m.mode != MasterModeKind::Nav);
        let shields = fresh::<Shields>(live, "vehicle/shields").map(|s| s.level_ratio);
        let shield_limits = limits(choice, Message::ShieldsCritical, Message::ShieldsLow);
        let shields = self.guard.level(ship, shields, on, shield_limits.low);
        let shields = self.shields.update(t, ship, shields, shield_limits);

        let mut found = Vec::new();
        let mut add = |message, flashing| found.push(Shown { message, flashing });
        match ground {
            Some(Callout::PullUp) => add(Message::PullUp, false),
            Some(Callout::Terrain) => add(Message::Terrain, false),
            Some(Callout::TooLowTerrain) => add(Message::TooLowTerrain, false),
            None => {}
        }
        if let Some(w) = fresh::<Warnings>(live, "vehicle/warnings") {
            for (l, m) in [(w.misl, Message::Missile), (w.prox, Message::Proximity)] {
                if l.is_major() || l.is_minor() {
                    add(m, l.is_flashing());
                }
            }
        }
        for (level, critical) in [
            (hull, Message::HullCritical),
            (shields, Message::ShieldsCritical),
        ] {
            if level == Some(Level::Critical) {
                add(critical, true);
            }
            if let (Some(_), Some(low)) = (level, critical.milder()) {
                add(low, false);
            }
        }
        found.sort_by_key(|s| Message::ALL.iter().position(|m| *m == s.message));
        found
    }
}

fn watch(
    client: Client,
    state: &Mutex<State>,
    speaker: &Sender<(Message, Speaker)>,
    ctx: egui::Context,
) {
    let mut live = Live::start(&client, RESOURCES, 20.0, || {});
    let start = Instant::now();
    let mut finder = Finder::default();
    let mut script = Script::new();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        live.drain();
        let t = start.elapsed().as_secs_f64();
        let choice = lock(state).choice.clone();
        let found = finder.find(&live, t, &choice);
        let (spoken, male, changed) = {
            let mut s = lock(state);
            if s.stop {
                return;
            }
            let spoken: Option<Vec<Message>> = s.sound.then(|| {
                wanted(&found, &s.choice)
                    .iter()
                    .map(|m| m.message)
                    .filter(|m| switches(&s.choice, *m).voice)
                    .collect()
            });
            let changed = s.found != found;
            s.found = found;
            (spoken, s.male, changed)
        };
        if changed {
            ctx.request_repaint();
        }
        let Some(spoken) = spoken else {
            script = Script::new();
            continue;
        };
        let alien = live
            .data::<Vehicle>("vehicle")
            .is_some_and(|v| crate::skin::alien(&v.manufacturer, &v.class_name));
        let who = Speaker { male, alien };
        if let Some(m) = script.next(t, &spoken, who) {
            let _ = speaker.send((m, who));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(list: &[Message]) -> Vec<Shown> {
        list.iter()
            .map(|m| Shown {
                message: *m,
                flashing: false,
            })
            .collect()
    }

    fn off(ids: &[&str]) -> Choice {
        let switches = Switches {
            show: false,
            ..Switches::default()
        };
        ids.iter().map(|id| (id.to_string(), switches)).collect()
    }

    #[test]
    fn every_message_is_listed_once() {
        let mut ids: Vec<_> = Message::ALL.iter().map(|m| m.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Message::ALL.len());
    }

    #[test]
    fn thresholds() {
        let mut choice = Choice::default();
        assert_eq!(threshold(&choice, Message::HullLow), 30.0);
        assert_eq!(threshold(&choice, Message::Missile), 0.0);
        let mut set = |m: Message, v| {
            let own = Switches {
                threshold: Some(v),
                ..Default::default()
            };
            choice.insert(m.id().into(), own);
        };
        set(Message::HullLow, 40.0);
        // Typed into the file by hand.
        set(Message::TooLowTerrain, -5.0);
        set(Message::Terrain, f32::NAN);
        assert_eq!(threshold(&choice, Message::HullLow), 40.0);
        assert_eq!(threshold(&choice, Message::TooLowTerrain), 10.0);
        assert_eq!(threshold(&choice, Message::Terrain), gpws::CEILING_M);
        let mut listed = Message::LISTED.map(Message::id);
        let mut all = Message::ALL.map(Message::id);
        listed.sort_unstable();
        all.sort_unstable();
        assert_eq!(listed, all);
    }

    #[test]
    fn the_milder_one_only_without_the_other() {
        let hull = found(&[Message::HullCritical, Message::HullLow, Message::ShieldsLow]);
        assert_eq!(
            wanted(&hull, &Choice::default()),
            found(&[Message::HullCritical, Message::ShieldsLow])
        );
        assert_eq!(
            wanted(&hull, &off(&["hull_critical"])),
            found(&[Message::HullLow, Message::ShieldsLow])
        );
        assert_eq!(
            wanted(&hull, &off(&["hull_low", "shields_low"])),
            found(&[Message::HullCritical])
        );
    }
}
