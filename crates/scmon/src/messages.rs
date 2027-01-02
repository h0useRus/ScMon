//! The messages (`/vehicle/messages`): the dangers and the systems' lamps, terrain (gpws.rs), hull,
//! shields and fuel (level.rs), the player (body.rs), and what happened (quantum travel, contracts), found in the
//! telemetry on a thread of their own, for the overlay, ScCoPilot and any other program. Each goes
//! out complete, as the player set it up here: the displays only show it. Said aloud here
//! (sc-voice) when the player wants it, whatever window is open and in the tray.

mod body;
mod gpws;
mod level;

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use sc_voice::{Line, Script, Shelf, Speaker};
use scmon_model::{
    ActiveMessage, Envelope, EventKind, GameEvent, MasterModeKind, Message, MessageSettings,
    MessageStyle, Messages, Speaking, VehicleKind, Voice, WarningLevel,
};

use crate::hub::Hub;
use crate::resources::View;
use gpws::Callout;
use level::Level;

/// How often the telemetry is looked at.
const EVERY: Duration = Duration::from_millis(100);
/// Out of the vehicle this long: whatever was in force is over.
const LEFT: Duration = Duration::from_secs(10);
/// How often a changed recording is looked for.
const CLIPS: Duration = Duration::from_secs(5);
/// How long a test is shown.
const TEST: Duration = Duration::from_secs(4);
/// A system's lamp is a fault after this long, s: while a ship starts up they light for a while.
const FAULT_S: f64 = 8.0;
/// The radar lamp is a lock after this long, s: one odd frame is none.
const LOCK_S: f64 = 0.5;
/// How long something that happened is shown, s.
const NEWS_S: f64 = 6.0;
/// The longest detail (a contract's title) that is sent.
const DETAIL: usize = 60;

/// A message in force.
#[derive(Debug, Clone, PartialEq)]
struct Found {
    message: Message,
    flashing: bool,
    /// See [`ActiveMessage::worse`].
    worse: u32,
    style: MessageStyle,
    /// Shown after its name: a contract, a destination.
    detail: Option<String>,
}

impl Found {
    fn new(message: Message) -> Self {
        Self {
            message,
            flashing: false,
            worse: 0,
            style: message.style(),
            detail: None,
        }
    }

    fn flashing(self, flashing: bool) -> Self {
        Self { flashing, ..self }
    }
}

#[derive(Default)]
struct Inner {
    active: Vec<ActiveMessage>,
    speaking: Option<Speaking>,
    test: Option<(Message, Instant)>,
    /// To say once, whatever is switched on.
    say: Option<Line>,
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
        let test = s.test.filter(|(_, at)| at.elapsed() < TEST);
        Messages {
            active: s.active.clone(),
            test: test.map(|(m, _)| ActiveMessage::new(m)),
            speaking: s.speaking.clone(),
        }
    }

    /// Shows a message for a few seconds, whatever is switched on, and says it.
    pub fn try_out(&self, message: Message, how: &MessageSettings) {
        self.lock().test = Some((message, Instant::now()));
        self.say(message, how, false);
    }

    /// Says it in the voice and as loud as in `how`.
    pub fn say(&self, message: Message, how: &MessageSettings, alien: bool) {
        let male = how.voice == Voice::Male;
        let line = Line::of(&ActiveMessage::new(message), Speaker { male, alien });
        self.lock().say = line.map(|l| l.at_volume(how.volume));
    }
}

/// What of `found` the player wants to see, the most urgent first; the milder of two only without
/// the other.
fn wanted(found: &[Found], s: &MessageSettings) -> Vec<ActiveMessage> {
    let on = || found.iter().filter(|f| s.switches(f.message).show);
    let milder: Vec<_> = on().filter_map(|f| f.message.milder()).collect();
    let raised =
        |f: &Found| f.style == MessageStyle::Warning && f.message.style() != MessageStyle::Warning;
    let mut list: Vec<_> = on().filter(|f| !milder.contains(&f.message)).collect();
    // After what is a warning by itself.
    list.sort_by_key(|f| raised(f));
    let mut list: Vec<_> = list
        .into_iter()
        .map(|f| {
            let mut m = ActiveMessage::new(f.message);
            m.flashing = f.flashing;
            m.worse = f.worse;
            m.style = f.style;
            // A system the game says is badly broken goes before every caution.
            if raised(f) {
                m.urgency = m
                    .urgency
                    .min(ActiveMessage::new(Message::QuantumInterrupted).urgency);
            }
            if let Some(detail) = &f.detail {
                m.text = format!("{}: {detail}", m.text);
            }
            if !s.switches(f.message).voice {
                m.speech = None;
            }
            m
        })
        .collect();
    list.sort_by_key(|m| m.urgency);
    list
}

/// What happened lately: each kind for some seconds, the newest of it.
#[derive(Default)]
struct News {
    /// The last event looked at.
    seq: u64,
    /// Until when each is shown.
    shown: Vec<(Found, f64)>,
}

impl News {
    fn update(&mut self, t: f64, events: Vec<GameEvent>) -> Vec<Found> {
        self.shown.retain(|(_, until)| t < *until);
        for e in events {
            self.seq = self.seq.max(e.seq);
            let message = match e.kind {
                EventKind::QuantumArrived => Message::QuantumArrived,
                EventKind::QuantumInterrupted => Message::QuantumInterrupted,
                EventKind::ContractChanged => Message::Contract,
                EventKind::ObjectiveChanged => Message::Objective,
                _ => continue,
            };
            let detail = e.detail.as_deref().map(short).filter(|d| !d.is_empty());
            // Another one while the last is still shown: said again.
            let before = self.shown.iter().find(|(f, _)| f.message == message);
            let worse = before.map_or(0, |(f, _)| f.worse + 1);
            self.shown.retain(|(f, _)| f.message != message);
            let found = Found {
                detail,
                worse,
                ..Found::new(message)
            };
            self.shown.push((found, t + NEWS_S));
        }
        self.shown.iter().map(|(f, _)| f.clone()).collect()
    }
}

/// One line, not longer than [`DETAIL`].
fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= DETAIL {
        return line;
    }
    let cut: String = line.chars().take(DETAIL - 1).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// The lamps of the ship's systems: since when each is lit.
#[derive(Default)]
struct Lamps {
    lit: Vec<(Message, f64)>,
}

impl Lamps {
    /// The faults among `lamps`; each counts only while its last value says so.
    fn update(&mut self, t: f64, lamps: &[(Message, WarningLevel, bool)]) -> Vec<Found> {
        let on = |l: WarningLevel| l.is_major() || l.is_minor();
        self.lit.retain(|(m, _)| {
            lamps
                .iter()
                .any(|(l, level, ok)| l == m && *ok && on(*level))
        });
        let mut found = Vec::new();
        for (m, level, ok) in lamps {
            if !*ok || !on(*level) {
                continue;
            }
            let since = match self.lit.iter().find(|(l, _)| l == m) {
                Some((_, since)) => *since,
                None => {
                    self.lit.push((*m, t));
                    t
                }
            };
            if t - since >= FAULT_S {
                found.push(Found {
                    style: if level.is_major() {
                        MessageStyle::Warning
                    } else {
                        MessageStyle::Caution
                    },
                    ..Found::new(*m).flashing(level.is_flashing())
                });
            }
        }
        found
    }
}

/// The radar lamp: no fault of the ship's own radar, somebody has locked on to it.
#[derive(Default)]
struct Lock {
    /// Since when the ship's own radar runs, and the lamp is lit.
    on: Option<f64>,
    lit: Option<f64>,
}

impl Lock {
    /// `on`: the engines and the sensors are. The lamp may be lit while they start up.
    fn update(&mut self, t: f64, lamp: WarningLevel, on: bool) -> Option<Found> {
        if !on {
            *self = Self::default();
            return None;
        }
        let ready = t - *self.on.get_or_insert(t) >= FAULT_S;
        if !ready || !(lamp.is_major() || lamp.is_minor()) {
            self.lit = None;
            return None;
        }
        let since = *self.lit.get_or_insert(t);
        (t - since >= LOCK_S).then(|| Found::new(Message::Radar).flashing(lamp.is_flashing()))
    }
}

/// The hydrogen reads 0 while the engines are off and until the game sends it: no empty tank.
#[derive(Default)]
struct FuelGuard {
    seen: bool,
    ship: String,
}

impl FuelGuard {
    fn level(&mut self, ship: &str, level: Option<f32>, engines: bool) -> Option<f32> {
        let level = level?;
        if self.ship != ship {
            self.ship = ship.to_string();
            self.seen = false;
        }
        self.seen = engines && (self.seen || level > 0.0);
        self.seen.then_some(level)
    }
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
    fuel: level::Monitor,
    fuel_guard: FuelGuard,
    lamps: Lamps,
    lock: Lock,
}

impl Finder {
    /// Everything the telemetry of the vehicle says at `t` (seconds), whatever is switched on.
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
            flying: f.is_some_and(gpws::over_ground)
                && v.map(|v| v.kind) == Some(VehicleKind::Spaceship),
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
        let power = fresh(view.power());
        let nav = fresh(view.master_mode()).is_some_and(|m| m.mode == MasterModeKind::Nav);
        let on = power.is_none_or(|p| p.shield_generators && p.shield_emitters) && !nav;
        let shield_limits = limits(s, Message::ShieldsCritical, Message::ShieldsLow);
        let shields = fresh(view.shields()).map(|s| s.level_ratio);
        let shields = self.guard.level(ship, shields, on, shield_limits.low);
        let shields = self.shields.update(t, ship, shields, shield_limits);

        let engines = power.is_some_and(|p| p.engines);
        let fuel = fresh(view.fuel()).map(|f| f.hydrogen_ratio);
        let fuel = self.fuel_guard.level(ship, fuel, engines);
        let fuel_limits = limits(s, Message::FuelCritical, Message::FuelLow);
        let fuel = self.fuel.update(t, ship, fuel, fuel_limits);

        let mut found = Vec::new();
        let ground = ground.map(|c| match c {
            Callout::PullUp => Message::PullUp,
            Callout::Terrain => Message::Terrain,
            Callout::TooLowTerrain => Message::TooLowTerrain,
        });
        found.extend(ground.map(|m| Found {
            worse: self.ground.worse(),
            ..Found::new(m)
        }));
        let w = fresh(view.warnings()).unwrap_or_default();
        for (l, m) in [
            (w.misl, Message::Missile),
            (w.prox, Message::Proximity),
            (w.hit, Message::Hit),
        ] {
            if l.is_major() || l.is_minor() {
                found.push(Found::new(m).flashing(l.is_flashing()));
            }
        }
        let sensors = power.is_some_and(|p| p.sensors);
        found.extend(self.lock.update(t, w.radr, engines && sensors));
        // What the pilot switched off, or what is down to travel, is no fault.
        let weapons = engines && !nav && power.is_some_and(|p| p.weapons);
        found.extend(self.lamps.update(
            t,
            &[
                (Message::Power, w.pwr, engines),
                (Message::Thrusters, w.thr, engines),
                (Message::ShieldGenerator, w.shld, engines && on),
                (Message::Weapons, w.wpn, weapons),
                (Message::Cooling, w.cool, engines),
                (Message::QuantumDrive, w.qdrv, engines),
            ],
        ));
        if engines && fresh(view.boost()).is_some_and(|b| b.critical) {
            found.push(Found::new(Message::BoostLow));
        }
        for (level, critical) in [
            (hull, Message::HullCritical),
            (shields, Message::ShieldsCritical),
            (fuel, Message::FuelCritical),
        ] {
            if level == Some(Level::Critical) {
                found.push(Found::new(critical).flashing(true));
            }
            if let (Some(_), Some(low)) = (level, critical.milder()) {
                found.push(Found::new(low));
            }
        }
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
    let shelf = Shelf::new(dirs.clone());
    let voice = sc_voice::speaker(shelf.clone(), sc_voice::Player::default);
    let start = Instant::now();
    let mut finder = Finder::default();
    let mut body = body::Monitor::default();
    let mut script = Script::new(shelf.clone());
    // The recordings for the other devices, and when they were looked at.
    let mut clips: Option<(String, Instant)> = None;
    let mut news = News::default();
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
        let mut found = if seated {
            let view = View::new(hub);
            alien = view
                .vehicle()
                .data
                .is_some_and(|v| sc_ui::makers::alien(&v.manufacturer, &v.class_name));
            finder.find(&view, t, &settings)
        } else {
            finder = Finder::default();
            Vec::new()
        };
        {
            let view = View::new(hub);
            found.extend(body.update(
                t,
                fresh(view.player()).map(|p| p.locomotion),
                fresh(view.player_vitals()).as_ref(),
                fresh(view.player_environment()).as_ref(),
                hub.gamelog.take_bleeding(),
                &settings,
            ));
        }
        found.extend(news.update(t, hub.recent_events(32, Some(news.seq))));
        let active = wanted(&found, &settings);
        let speaking = settings.devices.then(|| {
            if clips.as_ref().is_none_or(|(_, at)| at.elapsed() > CLIPS) {
                let mark = sc_voice::own_mark(&dirs);
                clips = Some((format!("{}{mark}", env!("SCMON_VERSION")), Instant::now()));
            }
            Speaking {
                voice: settings.voice,
                alien,
                clips: clips.as_ref().map_or_else(String::new, |(m, _)| m.clone()),
            }
        });
        if settings.sound {
            let male = settings.voice == Voice::Male;
            let who = Speaker { male, alien };
            if let Some(line) = script.next(t, &active, who) {
                let _ = voice.send(line.at_volume(settings.volume));
            }
        } else {
            script = Script::new(shelf.clone());
        }
        let changed = {
            let mut s = hub.messages.lock();
            let changed = s.active != active;
            s.active = active;
            s.speaking = speaking;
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
        let found = [ShieldsLow, HullCritical, HullLow].map(Found::new);
        let shown = |off_ids: &[&str]| -> Vec<Message> {
            let list = wanted(&found, &off(off_ids));
            let known = |id: &str| Message::ALL.into_iter().find(|m| m.id() == id);
            list.iter().filter_map(|m| known(&m.id)).collect()
        };
        assert_eq!(shown(&[]), [HullCritical, ShieldsLow]);
        assert_eq!(shown(&["hull_critical"]), [HullLow, ShieldsLow]);
        assert_eq!(shown(&["hull_low", "shields_low"]), [HullCritical]);
    }

    #[test]
    fn a_test_is_shown_whatever_is_on() {
        let hub = Hub::new(scmon_model::Settings::default());
        assert_eq!(View::new(&hub).messages().data.unwrap().test, None);
        let how = MessageSettings {
            voice: Voice::Male,
            volume: 40,
            ..Default::default()
        };
        hub.messages.try_out(Message::PullUp, &how);
        let e = View::new(&hub).messages();
        let test = e.data.unwrap().test.unwrap();
        assert_eq!(test, ActiveMessage::new(Message::PullUp));
        let male = Speaker {
            male: true,
            alien: false,
        };
        let line = Line::of(&test, male).unwrap();
        assert_eq!(hub.messages.lock().say, Some(line.at_volume(40)));
    }

    #[test]
    fn a_lamp_is_a_fault_after_a_while() {
        let mut l = Lamps::default();
        let mut at = |t, level, ok| {
            let found = l.update(t, &[(Message::Cooling, level, ok)]);
            found.first().map(|f| (f.style, f.flashing))
        };
        assert_eq!(at(0.0, WarningLevel::Minor, true), None);
        assert_eq!(at(7.9, WarningLevel::Minor, true), None);
        let minor = Some((MessageStyle::Caution, false));
        assert_eq!(at(8.0, WarningLevel::Minor, true), minor);
        let worse = Some((MessageStyle::Warning, true));
        assert_eq!(at(9.0, WarningLevel::MajorFlashing, true), worse);
        // The engines off, and on again: from the start.
        assert_eq!(at(10.0, WarningLevel::Major, false), None);
        assert_eq!(at(11.0, WarningLevel::Major, true), None);
        assert!(at(19.0, WarningLevel::Major, true).is_some());
    }

    #[test]
    fn the_radar_lamp_is_a_lock_at_once() {
        let mut l = Lock::default();
        let mut at = |t, level, on| {
            let found = l.update(t, level, on);
            found.map(|f| (f.message, f.style, f.flashing))
        };
        let lock = |flashing| Some((Message::Radar, MessageStyle::Warning, flashing));
        // The ship starts up.
        assert_eq!(at(0.0, WarningLevel::Minor, true), None);
        assert_eq!(at(7.0, WarningLevel::Minor, true), None);
        assert_eq!(at(8.0, WarningLevel::Nominal, true), None);
        assert_eq!(at(9.0, WarningLevel::Minor, true), None);
        assert_eq!(at(9.5, WarningLevel::Minor, true), lock(false));
        assert_eq!(at(10.0, WarningLevel::MajorFlashing, true), lock(true));
        assert_eq!(at(11.0, WarningLevel::Nominal, true), None);
        // Switched off, and on again.
        assert_eq!(at(12.0, WarningLevel::Major, false), None);
        assert_eq!(at(13.0, WarningLevel::Major, true), None);
        assert_eq!(at(14.0, WarningLevel::Major, true), None);
    }

    #[test]
    fn an_empty_tank_was_full_before() {
        let mut g = FuelGuard::default();
        assert_eq!(g.level("a", Some(0.0), true), None);
        assert_eq!(g.level("a", Some(0.4), true), Some(0.4));
        assert_eq!(g.level("a", Some(0.0), true), Some(0.0));
        assert_eq!(g.level("a", Some(0.0), false), None);
        assert_eq!(g.level("a", Some(0.0), true), None);
        assert_eq!(g.level("a", Some(0.4), true), Some(0.4));
        assert_eq!(g.level("b", Some(0.0), true), None);
    }

    #[test]
    fn news_for_some_seconds() {
        let event = |seq, kind, detail: &str| GameEvent {
            seq,
            at_unix_ms: 0,
            kind,
            source: scmon_model::EventSource::Derived,
            detail: Some(detail.into()),
        };
        let mut news = News::default();
        let long = "Deliver  the\ngoods ".repeat(9);
        let found = news.update(
            1.0,
            vec![
                event(4, EventKind::ContractChanged, &long),
                event(5, EventKind::VehicleLeft, ""),
            ],
        );
        assert_eq!((news.seq, found.len()), (5, 1));
        // Off by default; its text is one line and not too long.
        assert!(wanted(&found, &MessageSettings::default()).is_empty());
        let mut on = MessageSettings::default();
        on.list.insert("contract".into(), Switches::default());
        let text = &wanted(&found, &on)[0].text;
        assert!(text.starts_with("NEW CONTRACT: Deliver the goods"));
        assert!(text.ends_with('\u{2026}') && text.chars().count() <= 14 + DETAIL);
        let second = news.update(3.0, vec![event(6, EventKind::ContractChanged, "B")]);
        assert_eq!((second.len(), found[0].worse, second[0].worse), (1, 0, 1));
        assert_eq!(second[0].detail.as_deref(), Some("B"));
        assert_eq!(news.update(8.0, Vec::new()).len(), 1);
        assert!(news.update(9.0, Vec::new()).is_empty());
    }

    #[test]
    fn without_its_voice_it_is_only_shown() {
        let mut s = MessageSettings::default();
        let quiet = Switches {
            voice: false,
            ..Switches::default()
        };
        s.list.insert("hit".into(), quiet);
        let list = wanted(
            &[Found::new(Message::Hit), Found::new(Message::Cooling)],
            &s,
        );
        assert!(list[0].speech.is_none() && list[1].speech.is_some());
    }

    #[test]
    fn a_serious_fault_goes_before_the_cautions() {
        let power = Found {
            style: MessageStyle::Warning,
            ..Found::new(Message::Power)
        };
        let found = [Message::HullLow, Message::Cooling].map(Found::new);
        let list = wanted(
            &[&found[..], std::slice::from_ref(&power)].concat(),
            &MessageSettings::default(),
        );
        let ids: Vec<_> = list.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["power", "hull_low", "cooling"]);

        // And after the warnings; what is one by itself keeps its place.
        let found = [
            Found::new(Message::Proximity),
            power,
            Found::new(Message::HullLow),
            Found::new(Message::QuantumInterrupted),
            Found::new(Message::FuelCritical),
        ];
        let list = wanted(&found, &MessageSettings::default());
        let ids: Vec<_> = list.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "fuel_critical",
                "quantum_interrupted",
                "power",
                "hull_low",
                "proximity"
            ]
        );
    }
}
