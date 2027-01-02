//! What Game.log tells of the player that the telemetry does not: the injuries by body part, the
//! bleeding, the jurisdiction, monitored space, the chosen quantum target and the loss of the
//! player's vehicle. detect.rs follows the file and gives its lines here; `View` (resources.rs)
//! puts what is known in where the telemetry says nothing. The injuries last longer than a
//! session, and the log names a quantum target only now and then: both are kept in
//! `game-log.json` next to the settings.
//!
//! The wording is the game's English one; in another language the notices are not understood.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use regex::Regex;
use scmon_model::{BodyPart, BodyParts, EventKind, Gauge, Injury, MonitoredSpace, Place};
use serde::{Deserialize, Serialize};

use crate::hub::Hub;
use crate::map;
use crate::shards::{Mark, line_time, mark};

const FILE: &str = "game-log.json";
/// Names of places kept per channel.
const POINTS: usize = 2000;
/// A line older than this, ms, is no news.
const NEWS: i64 = 30_000;
/// The telemetry follows an injury or its healing within this, ms.
const SETTLED: i64 = 5_000;
/// "No route" this soon after a target was chosen, ms, is still about the one before.
const ROUTED: i64 = 3_000;
/// The vehicles destroyed last, for the player's death that is told after.
const WRECKS: usize = 20;

/// What one line says.
#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    /// The player's id and name.
    Me(String, String),
    /// Another shard, or the menu: the zones are told anew.
    Elsewhere,
    Injured(BodyPart, Injury),
    Healed(String, Vec<BodyPart>),
    Bleeding,
    Jurisdiction(String),
    Monitored(MonitoredSpace),
    Destroyed(Wreck),
    /// Who died with which vehicle.
    Died(String, String),
    /// A quantum target chosen: its id, the class and the id of the vehicle it was chosen in.
    Target(String, String, String),
    /// A route to this id is being looked for.
    Routing(String),
    /// The name of where that route goes.
    RouteTo(String),
    /// The vehicle with this id has no route (the log tells it of other players' ones too).
    NoRoute(String),
    TargetGone,
    /// The name of a place by its id.
    Point(String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Wreck {
    id: String,
    class: String,
    owner: String,
    driver: String,
    reason: String,
}

macro_rules! re {
    ($pattern:literal) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new($pattern).expect("valid regex"))
    }};
}

/// What a line of Game.log says, and when (Unix ms).
pub fn read(line: &str) -> Option<(i64, Told)> {
    let told = if line.contains("<SHUDEvent_OnNotification> Added notification") {
        notice(line)?
    } else if line.contains("<Join PU>") || matches!(mark(line), Some(Mark::Off(_))) {
        Told::Elsewhere
    } else if line.contains("<AccountLoginCharacterStatus_Character>") {
        let c = re!(r"- geid (\d+) .*- name (\S+)").captures(line)?;
        Told::Me(c[1].into(), c[2].into())
    } else if line.contains("<MED BED HEAL>") {
        if !line.contains("surgery event Success") {
            return None;
        }
        let who = re!(r"Actor: (\S+)").captures(line)?[1].to_string();
        let healed = |part: &BodyPart| {
            let name = match part {
                BodyPart::Head => "head: true",
                BodyPart::Torso => "torso: true",
                BodyPart::LeftArm => "leftArm: true",
                BodyPart::RightArm => "rightArm: true",
                BodyPart::LeftLeg => "leftLeg: true",
                BodyPart::RightLeg => "rightLeg: true",
            };
            line.contains(name)
        };
        Told::Healed(who, BodyPart::ALL.into_iter().filter(healed).collect())
    } else if line.contains("<Vehicle Destroyed>") {
        let c = re!(
            r"\[(\d+)\] class '([^']+)' \(owner .*?\[(\d+)\], driver .*?\[(\d+)\]\) destroyed: reason \[(\w+)\] level \[\d\] -> \[2\]"
        )
        .captures(line)?;
        Told::Destroyed(Wreck {
            id: c[1].into(),
            class: c[2].into(),
            owner: c[3].into(),
            driver: c[4].into(),
            reason: c[5].into(),
        })
    } else if line.contains("<[ActorState] Dead>") {
        let c = re!(
            r"Actor '([^']+)' \[\d+\] ejected from zone '[^']*' \[(\d+)\].* in a destroyed vehicle"
        )
        .captures(line)?;
        Told::Died(c[1].into(), c[2].into())
    } else if line.contains("[QuantumTravel]") {
        quantum(line)?
    } else if line.contains("CancelQuantumRoute>") {
        Told::TargetGone
    } else if line.contains("Harvestable Slot Host [") {
        let c = re!(r"Slot Host \[\S+ \((.+?)\)\]\[(\d+)\]").captures(line)?;
        Told::Point(c[2].into(), c[1].into())
    } else {
        return None;
    };
    Some((line_time(line)?, told))
}

/// A notice on the player's visor.
fn notice(line: &str) -> Option<Told> {
    let text = line.split_once("Added notification \"")?.1;
    let text = text.split("\" [").next()?.trim().trim_end_matches(':');
    if let Some(c) =
        re!(r"^(Minor|Moderate|Severe) Injury Detected - (\w+(?: \w+)?) -").captures(text)
    {
        let injury = match &c[1] {
            "Minor" => Injury::Minor,
            "Moderate" => Injury::Moderate,
            _ => Injury::Severe,
        };
        let key = c[2].to_ascii_lowercase().replace(' ', "_");
        let part = BodyPart::ALL.into_iter().find(|p| p.key() == key)?;
        return Some(Told::Injured(part, injury));
    }
    if text.starts_with("Bleeding:") {
        return Some(Told::Bleeding);
    }
    let space = match text {
        "Entered Monitored Space" | "Monitored Space Restored" => Some(MonitoredSpace::Monitored),
        "Monitored Space Down" => Some(MonitoredSpace::Down),
        "Exited Monitored Space" => Some(MonitoredSpace::Unmonitored),
        _ => None,
    };
    if let Some(space) = space {
        return Some(Told::Monitored(space));
    }
    let name = text
        .strip_prefix("Entered ")?
        .strip_suffix(" Jurisdiction")?;
    Some(Told::Jurisdiction(name.into()))
}

fn quantum(line: &str) -> Option<Told> {
    if line.contains("Selected Quantum Target - Local>") {
        let c = re!(r"\| *([^|\[\]]+)\[(\d+)\]\|[^|]*\|.*has selected point (\d+) as")
            .captures(line)?;
        let class = map::strip_id(c[1].trim()).into();
        return Some(Told::Target(c[3].into(), class, c[2].into()));
    }
    if line.contains("Arrived at Final Destination") {
        return Some(Told::TargetGone);
    }
    if line.contains("No Route loaded") {
        let c = re!(r"\| *[^|\[\]]+\[(\d+)\]\|").captures(line)?;
        return Some(Told::NoRoute(c[1].into()));
    }
    if let Some(c) =
        re!(r"while routing from .+? to (.+?)(?: Routing around)? Obstructing").captures(line)
    {
        return Some(Told::RouteTo(c[1].into()));
    }
    let c = re!(r"to destination (\d+)").captures(line)?;
    Some(Told::Routing(c[1].into()))
}

/// What is kept of a channel (each has its own character).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    injuries: BodyParts,
    /// The time of the last line about them, Unix ms: not taken twice from the same log.
    injuries_unix_ms: i64,
    /// Names of places by the game's id.
    points: BTreeMap<u64, String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Target {
    id: String,
    /// The class of the vehicle it was chosen in.
    ship: String,
    /// The id of that vehicle.
    vehicle: String,
    /// As known when the jump was planned: it does not change on the way.
    name: Option<String>,
    at: i64,
}

#[derive(Default)]
struct Inner {
    /// None: nothing is written (tests, or a file that cannot be read).
    path: Option<PathBuf>,
    kept: BTreeMap<String, Kept>,
    /// The channel whose log is followed; none without the game.
    channel: Option<String>,
    /// Injuries up to this time are in `kept` already.
    known_until: i64,
    me: Option<(String, String)>,
    jurisdiction: Option<String>,
    monitored: Option<MonitoredSpace>,
    target: Option<Target>,
    /// The target that was just reached or given up, and when it was.
    last_target: Option<(Target, i64)>,
    routing: Option<String>,
    wrecks: VecDeque<Wreck>,
    bleeding: bool,
}

#[derive(Default)]
pub struct State(Mutex<Inner>);

/// What is known now, for the resources.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    /// None: no log was read.
    injuries: Option<BodyParts>,
    pub jurisdiction: Option<String>,
    pub monitored: Option<MonitoredSpace>,
    target: Option<Target>,
}

/// The game lowers the most health a player can have with each injury.
fn unhurt(health: Option<Gauge>) -> Option<bool> {
    health.filter(|h| h.max > 0.0).map(|h| h.max >= 99.9)
}

impl Target {
    /// Whether the player's vehicle, of this class, is the one it was chosen in; an unknown one may be.
    fn chosen_in(&self, class: &str) -> bool {
        let class = map::strip_id(class);
        class.is_empty() || class.eq_ignore_ascii_case(&self.ship)
    }
}

impl Now {
    /// The injuries, as far as they agree with the health: none when it says that there are some
    /// the log did not tell of.
    pub fn injuries(&self, health: Option<Gauge>) -> Option<BodyParts> {
        let known = self.injuries.filter(|p| p.worst() != Injury::None);
        known.or_else(|| (unhurt(health) == Some(true)).then(BodyParts::default))
    }

    /// The target chosen in a vehicle of this class: its name, if the log ever told it.
    pub fn target(&self, class: &str) -> Option<Option<Place>> {
        let t = self.target.as_ref()?;
        if !t.chosen_in(class) {
            return None;
        }
        Some(t.name.as_ref().map(|name| Place {
            id: t.id.clone(),
            name: name.clone(),
        }))
    }
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads what was kept; from now on it is written too.
    pub fn open(&self) {
        let Some(path) = crate::settings::data_dir().map(|d| d.join(FILE)) else {
            return;
        };
        let kept = match std::fs::read(&path) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|e| {
                log::warn!("{FILE} is invalid, begun anew: {e}");
                BTreeMap::new()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => {
                log::warn!("{FILE} cannot be read, nothing is written to it: {e}");
                return;
            }
        };
        let mut s = self.lock();
        s.kept = kept;
        s.path = Some(path);
    }

    /// A log is read from its beginning: a new session, or ScMon has just started.
    pub fn begin(&self, channel: &str) {
        let mut s = self.lock();
        s.forget();
        s.known_until = s.kept.get(channel).map_or(0, |k| k.injuries_unix_ms);
        s.channel = Some(channel.into());
    }

    /// The game is gone.
    pub fn end(&self) {
        self.lock().forget();
    }

    /// Takes in new lines, in order; returns what just happened.
    pub fn take(&self, lines: Vec<(i64, Told)>, now: i64) -> Vec<(EventKind, Option<String>)> {
        if lines.is_empty() {
            return Vec::new();
        }
        let mut s = self.lock();
        let before = s.channel.as_ref().and_then(|c| s.kept.get(c)).cloned();
        let mut events = Vec::new();
        for (at, told) in lines {
            let news = (now - at).abs() < NEWS;
            if let Some(w) = s.step(at, told, news).filter(|_| news) {
                events.push((EventKind::VehicleDestroyed, Some(w.detail())));
            }
        }
        if s.channel.as_ref().and_then(|c| s.kept.get(c)) != before.as_ref() {
            s.write();
        }
        events
    }

    /// Compares the injuries with the telemetry: full health again, and they are healed (also by
    /// a new body after death, of which the log says nothing).
    pub fn compare(&self, health: Option<Gauge>, now: i64) {
        let healthy = unhurt(health) == Some(true) && health.is_some_and(|h| h.current > 0.0);
        let mut s = self.lock();
        let Some(kept) = s.kept() else { return };
        if healthy && kept.injuries.worst() != Injury::None && now - kept.injuries_unix_ms > SETTLED
        {
            kept.injuries = BodyParts::default();
            kept.injuries_unix_ms = now;
            s.write();
        }
    }

    pub fn now(&self) -> Now {
        let s = self.lock();
        let channel = s.channel.as_ref();
        Now {
            injuries: channel.map(|c| s.kept.get(c).map(|k| k.injuries).unwrap_or_default()),
            jurisdiction: s.jurisdiction.clone(),
            monitored: s.monitored,
            target: s.target.clone(),
        }
    }

    /// Where the jump of a vehicle of this class goes, or went to a moment ago.
    pub fn target_name(&self, class: &str, now: i64) -> Option<String> {
        let s = self.lock();
        let last = s.last_target.as_ref();
        let last = last.filter(|(_, gone)| now - gone < SETTLED).map(|l| &l.0);
        let target = s.target.as_ref().or(last)?;
        target.chosen_in(class).then(|| target.name.clone())?
    }

    /// Whether the player began to bleed since this was last asked.
    pub fn take_bleeding(&self) -> bool {
        std::mem::take(&mut self.lock().bleeding)
    }
}

impl Wreck {
    /// The vehicle and how it was lost.
    fn detail(&self) -> String {
        let name = map::split_class(&self.class).0;
        match self.reason.as_str() {
            "Combat" => format!("{name}, combat"),
            "Collision" => format!("{name}, collision"),
            "SelfDestruct" => format!("{name}, self-destruct"),
            "BoundaryViolation" => format!("{name}, out of bounds"),
            _ => name,
        }
    }
}

impl Inner {
    /// Everything of the session.
    fn forget(&mut self) {
        *self = Self {
            path: self.path.take(),
            kept: std::mem::take(&mut self.kept),
            ..Self::default()
        };
    }

    fn kept(&mut self) -> Option<&mut Kept> {
        Some(self.kept.entry(self.channel.clone()?).or_default())
    }

    fn lose_target(&mut self, at: i64) {
        if let Some(t) = self.target.take() {
            self.last_target = Some((t, at));
        }
    }

    fn name(&mut self, id: String, name: String) {
        let (Ok(id), Some(kept)) = (id.parse(), self.kept()) else {
            return;
        };
        kept.points.insert(id, name);
        // The game counts its ids up: the lowest are the oldest.
        while kept.points.len() > POINTS {
            kept.points.pop_first();
        }
    }

    /// Takes in a line; returns the player's vehicle when it says that it was destroyed.
    fn step(&mut self, at: i64, told: Told, news: bool) -> Option<Wreck> {
        let known = at <= self.known_until;
        match told {
            Told::Me(id, name) => self.me = Some((id, name)),
            Told::Elsewhere => {
                self.jurisdiction = None;
                self.monitored = None;
                self.target = None;
                self.routing = None;
            }
            Told::Injured(part, injury) if !known => {
                let kept = self.kept()?;
                kept.injuries.set(part, injury);
                kept.injuries_unix_ms = at;
            }
            Told::Healed(who, parts) if !known => {
                // Somebody else's in the next bed.
                if self.me.as_ref().is_some_and(|(_, me)| *me != who) {
                    return None;
                }
                let kept = self.kept()?;
                for part in parts {
                    kept.injuries.set(part, Injury::None);
                }
                kept.injuries_unix_ms = at;
            }
            Told::Injured(..) | Told::Healed(..) => {}
            Told::Bleeding => self.bleeding |= news,
            Told::Jurisdiction(name) => self.jurisdiction = Some(name),
            Told::Monitored(space) => self.monitored = Some(space),
            Told::Destroyed(wreck) => {
                if self.target.as_ref().is_some_and(|t| t.vehicle == wreck.id) {
                    self.target = None;
                }
                let me = self.me.as_ref().map(|(id, _)| id.as_str());
                if me.is_some_and(|me| wreck.owner == me || wreck.driver == me) {
                    return Some(wreck);
                }
                self.wrecks.push_back(wreck);
                if self.wrecks.len() > WRECKS {
                    self.wrecks.pop_front();
                }
            }
            Told::Died(who, vehicle) => {
                if self.me.as_ref().is_some_and(|(_, me)| *me == who) {
                    let i = self.wrecks.iter().position(|w| w.id == vehicle)?;
                    return self.wrecks.remove(i);
                }
            }
            Told::Target(id, ship, vehicle) => {
                let point = id.parse().ok();
                let name = self.kept().and_then(|k| k.points.get(&point?).cloned());
                self.routing = Some(id.clone());
                self.target = Some(Target {
                    id,
                    ship,
                    vehicle,
                    name,
                    at,
                });
            }
            Told::Routing(id) => self.routing = Some(id),
            Told::RouteTo(name) => {
                let id = self.routing.clone()?;
                if let Some(t) = self.target.as_mut().filter(|t| t.id == id) {
                    t.name = Some(name.clone());
                }
                self.name(id, name);
            }
            Told::NoRoute(vehicle) => {
                // Not about another point that was only looked at on the map.
                let about = |t: &Target| {
                    t.vehicle == vehicle
                        && self.routing.as_ref() == Some(&t.id)
                        && at - t.at > ROUTED
                };
                if self.target.as_ref().is_some_and(about) {
                    self.lose_target(at);
                }
            }
            Told::TargetGone => self.lose_target(at),
            Told::Point(id, name) => self.name(id, name),
        }
        None
    }

    fn write(&self) {
        if let Some(path) = &self.path
            && let Err(e) = write(path, &self.kept)
        {
            log::warn!("{FILE}: {e}");
        }
    }
}

/// The whole file at once (temp file + rename), so a crash never leaves half of it.
fn write(path: &Path, kept: &BTreeMap<String, Kept>) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string(kept).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Gives the hub what was read, and tells of what just happened.
pub fn follow(hub: &Hub, lines: Vec<(i64, Told)>, behind: bool) {
    for (kind, detail) in hub.gamelog.take(lines, crate::now_ms()) {
        hub.emit(kind, scmon_model::EventSource::Derived, detail);
    }
    if !behind {
        let health = hub.snapshot().actor.filter(|a| a.fresh());
        let health = health.and_then(|a| map::vitals(&a.value)?.health);
        hub.gamelog.compare(health, crate::now_ms());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "<2026-12-30T10:28:15.076Z> [Notice] ";
    const AT: i64 = 1_798_626_495_076;

    fn notice(text: &str) -> String {
        format!(
            "{T}<SHUDEvent_OnNotification> Added notification \"{text}\" [12] to queue. New queue size: 1, MissionId: [0]"
        )
    }

    fn told(line: &str) -> Told {
        let (at, told) = read(line).unwrap_or_else(|| panic!("{line}"));
        assert_eq!(at, AT);
        told
    }

    /// As after `lines`, a second apart; the events of it.
    fn feed(s: &State, lines: &[String]) -> Vec<(EventKind, Option<String>)> {
        s.take(lines.iter().filter_map(|l| read(l)).collect(), AT)
    }

    fn me() -> String {
        format!(
            "{T}<AccountLoginCharacterStatus_Character> Character: createdAt 1 - updatedAt 2 - geid 1001 - accountId 7 - name Pilot - state STATE_CURRENT [Login]"
        )
    }

    fn heal(who: &str, part: &str) -> String {
        format!(
            "{T}<MED BED HEAL> Actor: {who} (Non-Authoritative CLIENT: {who}) | [CEntityComponentMedBed::HandleComponentEvent:1101] | -> Perform surgery event Success, med bed name: Bed, vehicle name: none, head: false torso: false leftArm: {} rightArm: false leftLeg: {} rightLeg: false [Actor]",
            part == "leftArm",
            part == "leftLeg"
        )
    }

    fn destroyed(owner: &str, driver: &str, id: &str) -> String {
        format!(
            "{T}<Vehicle Destroyed> Vehicle 'DRAK_Golem_OX_{id}' [{id}] class 'DRAK_Golem_OX' (owner player [{owner}], driver [{driver}]) destroyed: reason [SelfDestruct] level [0] -> [2] flags [0] killer 'x' [5] authority [0] [Vehicle]"
        )
    }

    fn target(id: &str) -> String {
        format!(
            "{T}<Player Selected Quantum Target - Local> [ItemNavigation][CL][1] | NOT AUTH | DRAK_Golem_OX_1000000001[1000000001]|CSCItemNavigation::OnPlayerSelectedQuantumTarget|Player has selected point {id} as their destination, routing locally [Team_CGP4][QuantumTravel]"
        )
    }

    fn state() -> State {
        let s = State::default();
        s.begin("LIVE");
        s
    }

    fn health(max: f32) -> Option<Gauge> {
        Some(Gauge::new(80.0, max))
    }

    #[test]
    fn notices() {
        let n = |text| told(&notice(text));
        assert_eq!(
            n("Moderate Injury Detected - Left arm - Tier 2 Treatment Required: "),
            Told::Injured(BodyPart::LeftArm, Injury::Moderate)
        );
        assert_eq!(
            n("Severe Injury Detected - Head - Tier 1 Treatment Required: "),
            Told::Injured(BodyPart::Head, Injury::Severe)
        );
        assert_eq!(
            n("Bleeding: You are bleeding and will continue to lose health over time."),
            Told::Bleeding
        );
        assert_eq!(
            n("Entered People's Alliance Jurisdiction: "),
            Told::Jurisdiction("People's Alliance".into())
        );
        for (text, space) in [
            ("Entered Monitored Space: ", MonitoredSpace::Monitored),
            ("Monitored Space Down: ", MonitoredSpace::Down),
            ("Monitored Space Restored: ", MonitoredSpace::Monitored),
            ("Exited Monitored Space: ", MonitoredSpace::Unmonitored),
        ] {
            assert_eq!(n(text), Told::Monitored(space));
        }
        assert_eq!(read(&notice("Entering Private Property: ")), None);
        // The same text comes again as the notice goes.
        let again = notice("Entered Monitored Space: ").replace(
            "SHUDEvent_OnNotification> Added",
            "UpdateNotificationItem> Next",
        );
        assert_eq!(read(&again), None);
    }

    #[test]
    fn injuries_until_they_are_healed() {
        let s = state();
        let arm = notice("Minor Injury Detected - Left arm - Tier 3 Treatment Required: ");
        let leg = notice("Severe Injury Detected - Left leg - Tier 1 Treatment Required: ");
        feed(&s, &[me(), arm, leg]);
        let both = BodyParts {
            left_arm: Injury::Minor,
            left_leg: Injury::Severe,
            ..Default::default()
        };
        assert_eq!(s.now().injuries(health(80.0)), Some(both));
        feed(&s, &[heal("Other", "leftArm")]);
        assert_eq!(s.now().injuries(health(80.0)), Some(both));
        feed(&s, &[heal("Pilot", "leftArm")]);
        let leg = BodyParts {
            left_arm: Injury::None,
            ..both
        };
        assert_eq!(s.now().injuries(health(90.0)), Some(leg));
        // The same log read again by another ScMon: what was healed since stays so.
        s.begin("LIVE");
        feed(
            &s,
            &[notice(
                "Minor Injury Detected - Left arm - Tier 3 Treatment Required: ",
            )],
        );
        assert_eq!(s.now().injuries(health(90.0)), Some(leg));
        // Another channel is another character.
        s.begin("PTU");
        assert_eq!(s.now().injuries(health(100.0)), Some(BodyParts::default()));
        s.begin("LIVE");
        // At once after the line the telemetry may still be the one from before.
        s.compare(health(100.0), AT + 1000);
        assert_eq!(s.now().injuries(health(100.0)), Some(leg));
        s.compare(health(95.0), AT + 10_000);
        s.compare(None, AT + 10_000);
        assert_eq!(s.now().injuries(health(95.0)), Some(leg));
        s.compare(health(100.0), AT + 10_000);
        assert_eq!(s.now().injuries(health(100.0)), Some(BodyParts::default()));
        // Hurt, and nobody knows where.
        assert_eq!(s.now().injuries(health(95.0)), None);
        assert_eq!(s.now().injuries(None), None);
        s.end();
        assert_eq!(s.now(), Now::default());
    }

    #[test]
    fn zones_and_bleeding() {
        let s = state();
        feed(
            &s,
            &[
                notice("Entered UEE Jurisdiction: "),
                notice("Entered Monitored Space: "),
                notice("Bleeding: You are bleeding."),
            ],
        );
        let now = s.now();
        assert_eq!(now.jurisdiction.as_deref(), Some("UEE"));
        assert_eq!(now.monitored, Some(MonitoredSpace::Monitored));
        assert!(s.take_bleeding() && !s.take_bleeding());
        feed(&s, &[format!("{T}<Join PU> shard[pub_apse2a_1_020] x")]);
        assert_eq!((s.now().jurisdiction, s.now().monitored), (None, None));
        // An hour ago: no message now.
        s.take(vec![(AT - 3_600_000, Told::Bleeding)], AT);
        assert!(!s.take_bleeding());
    }

    #[test]
    fn the_players_own_vehicle_is_lost() {
        let s = state();
        feed(&s, &[me()]);
        let lost = vec![(
            EventKind::VehicleDestroyed,
            Some("Golem OX, self-destruct".to_string()),
        )];
        assert_eq!(feed(&s, &[destroyed("1001", "0", "50")]), lost);
        assert_eq!(feed(&s, &[destroyed("2002", "1001", "51")]), lost);
        // Somebody else's near by; then one the player was aboard.
        assert_eq!(feed(&s, &[destroyed("2002", "2002", "52")]), []);
        let died = |who: &str| {
            format!(
                "{T}<[ActorState] Dead> [ACTOR STATE] Actor '{who}' [1] ejected from zone 'DRAK_Golem_OX_52' [52] to zone 'x' [9] due to previous zone being in a destroyed vehicle with detached interior. [Actor]"
            )
        };
        assert_eq!(feed(&s, &[died("Other")]), []);
        assert_eq!(feed(&s, &[died("Pilot")]), lost);
        assert_eq!(feed(&s, &[died("Pilot")]), []);
        // Read from an old part of the log.
        let old = read(&destroyed("1001", "0", "53")).unwrap();
        assert_eq!(s.take(vec![(old.0 - 60_000, old.1)], AT), []);
    }

    #[test]
    fn the_quantum_target() {
        let s = state();
        let class = "DRAK_Golem_OX";
        assert_eq!(s.now().target(class), None);
        feed(&s, &[target("900")]);
        assert_eq!(s.now().target(class), Some(None), "chosen, without a name");
        assert_eq!(s.now().target("MISC_Prospector"), None, "another ship");
        let route = format!(
            "{T}<Found Obstruction while Routing> | A_1[1]|X|Found obsruction while routing from Hurston to Everus Harbor Routing around Obstructing Entity 7 [Team_CGP4][QuantumTravel]"
        );
        feed(&s, std::slice::from_ref(&route));
        let name = |s: &State| s.now().target(class).flatten().map(|p| p.name);
        assert_eq!(name(&s).as_deref(), Some("Everus Harbor"));
        // A route looked at on the map is not the one chosen.
        let look = format!(
            "{T}<Player Requested Fuel to Quantum Target - Local> | A_1[1]|X|Player has requested fuel calculation to destination 901 [Team_CGP4][QuantumTravel]"
        );
        let other = route.replace("Everus Harbor", "Lorville");
        feed(&s, &[look, other]);
        assert_eq!(name(&s).as_deref(), Some("Everus Harbor"));
        let none = |at, vehicle: &str| {
            let line = format!(
                "{T}<Failed to get starmap route data!> [ItemNavigation][CL][1] | AUTH | DRAK_Golem_OX_{vehicle}[{vehicle}]|CSCItemNavigation::GetStarmapRouteSegmentData|No Route loaded! [Team_CGP4][QuantumTravel]"
            );
            s.take(vec![(at, read(&line).unwrap().1)], AT);
            s.now().target(class).is_none()
        };
        let mine = "1000000001";
        assert!(!none(AT + 10_000, mine), "about the one looked at");
        feed(&s, &[target("900")]);
        assert!(!none(AT + 500, mine) && !none(AT + 10_000, "1000000002"));
        assert!(none(AT + 10_000, mine));
        let name_at = |class, at| s.target_name(class, at);
        assert_eq!(
            name_at(class, AT + 11_000).as_deref(),
            Some("Everus Harbor")
        );
        assert_eq!(name_at("DRAK_Corsair", AT + 11_000), None, "another ship");
        assert_eq!(name_at(class, AT + 60_000), None);
        // The name is known the next time, also one of a place seen before.
        feed(&s, &[target("901")]);
        assert_eq!(name(&s).as_deref(), Some("Lorville"));
        let host = format!(
            "{T}<InitializeSlotMetadata_Success> Harvestable Slot Host [location_a_002 (Burchard's Main Site)][902] has sucessfully found metadata for [82] slots. [Harvestable]"
        );
        feed(&s, &[host, target("902")]);
        assert_eq!(name(&s).as_deref(), Some("Burchard's Main Site"));
        feed(
            &s,
            &[format!(
                "{T}<CMapDisplayStarMap::CancelQuantumRoute> We are requesting a cancellation of the quantum route [UI]"
            )],
        );
        assert_eq!(s.now().target(class), None);
    }

    #[test]
    fn the_target_goes_with_the_ship() {
        let s = state();
        feed(&s, &[me(), target("900"), destroyed("1001", "0", "50")]);
        assert!(s.now().target("DRAK_Golem_OX").is_some(), "another one");
        feed(&s, &[destroyed("1001", "0", "1000000001")]);
        assert_eq!(s.now().target("DRAK_Golem_OX"), None);
    }

    #[test]
    fn the_oldest_names_go_first() {
        let s = state();
        let point = |id: u64| (AT, Told::Point(id.to_string(), id.to_string()));
        s.take((0..POINTS as u64).map(|i| point(900 + i)).collect(), AT);
        s.take(vec![point(10_000)], AT);
        let kept = &s.lock().kept["LIVE"].points;
        assert!(kept.len() == POINTS && !kept.contains_key(&900) && kept.contains_key(&10_000));
    }

    #[test]
    fn kept_in_a_file() {
        let path = std::env::temp_dir().join(format!("scmon-gamelog-{}.json", std::process::id()));
        let kept = BTreeMap::from([(
            "LIVE".to_string(),
            Kept {
                injuries: BodyParts {
                    torso: Injury::Moderate,
                    ..Default::default()
                },
                injuries_unix_ms: 5,
                points: BTreeMap::from([(900, "Everus Harbor".into())]),
            },
        )]);
        write(&path, &kept).unwrap();
        let text = std::fs::read(&path).unwrap();
        assert_eq!(
            serde_json::from_slice::<BTreeMap<String, Kept>>(&text).unwrap(),
            kept
        );
        let _ = std::fs::remove_file(&path);
    }
}
