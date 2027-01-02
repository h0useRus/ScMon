//! Shared state between the game link, the API, the forwarders and the UI.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use scmon_model::{
    ClientInfo, EventKind, EventSource, ForwardingStatus, GameAction, GameEvent, Settings,
    SystemStatus, Travel,
};
use tokio::sync::{broadcast, watch};

use crate::pb;

/// Sections older than this are stale: the entity is gone (left the ship...).
pub const STALE_AFTER: Duration = Duration::from_secs(3);
/// Events kept for `GET /events`.
const EVENT_LOG: usize = 200;

/// One section of the telemetry and when it last came.
#[derive(Debug, Clone)]
pub struct Section<T> {
    pub value: T,
    pub at: Instant,
    pub at_ms: i64,
}

impl<T> Section<T> {
    fn new(value: T) -> Self {
        Self {
            value,
            at: Instant::now(),
            at_ms: crate::now_ms(),
        }
    }

    pub fn age(&self) -> Duration {
        self.at.elapsed()
    }

    pub fn fresh(&self) -> bool {
        self.age() <= STALE_AFTER
    }
}

/// The latest value of every section. Frames may carry only some sections, so each one is
/// kept until the next frame that has it.
#[derive(Debug, Default, Clone)]
pub struct Snapshot {
    pub header: Option<Section<pb::FrameHeader>>,
    pub game: Option<Section<pb::GameFrame>>,
    pub actor: Option<Section<pb::ActorFrame>>,
    pub vehicle: Option<Section<pb::VehicleFrame>>,
    pub weapons: Option<Section<pb::WeaponsFrame>>,
    pub force_feedback: Option<Section<pb::ForceFeedbackFrame>>,
    pub turret: Option<Section<pb::TurretFrame>>,
}

impl Snapshot {
    pub fn merge(&mut self, frame: pb::TelemetryStreamResponse) {
        fn put<T>(slot: &mut Option<Section<T>>, v: Option<T>) {
            if let Some(v) = v {
                *slot = Some(Section::new(v));
            }
        }
        put(&mut self.header, frame.header);
        put(&mut self.game, frame.game);
        let mut actor = frame.actor;
        if let Some(a) = actor.as_mut() {
            keep_contract_details(self.actor.as_ref().map(|s| &s.value), a);
        }
        put(&mut self.actor, actor);
        put(&mut self.vehicle, frame.vehicle);
        put(&mut self.weapons, frame.weapons);
        put(&mut self.force_feedback, frame.force_feedback);
        put(&mut self.turret, frame.turret);
    }
}

/// The tracked contract carries a revision and its details only when they change: a frame
/// with the same revision and no details keeps the details already known, so the contract
/// neither blinks out nor counts as new again on the next frame that has them.
fn keep_contract_details(before: Option<&pb::ActorFrame>, after: &mut pb::ActorFrame) {
    let Some(old) = before
        .and_then(|a| a.state.as_ref()?.tracked_contract.as_ref())
        .filter(|c| c.details.is_some())
    else {
        return;
    };
    if let Some(new) = after
        .state
        .as_mut()
        .and_then(|s| s.tracked_contract.as_mut())
        && new.details.is_none()
        && new.revision == old.revision
    {
        new.details = old.details.clone();
    }
}

impl Snapshot {
    /// Raw view: every section in proto field names, enums as numbers.
    pub fn raw_json(&self) -> serde_json::Value {
        fn sec<T: serde::Serialize>(s: &Option<Section<T>>) -> serde_json::Value {
            match s {
                Some(s) => serde_json::json!({
                    "age_ms": s.age().as_millis() as u64,
                    "stale": !s.fresh(),
                    "value": s.value,
                }),
                None => serde_json::Value::Null,
            }
        }
        serde_json::json!({
            "header": sec(&self.header),
            "game": sec(&self.game),
            "actor": sec(&self.actor),
            "vehicle": sec(&self.vehicle),
            "weapons": sec(&self.weapons),
            "force_feedback": sec(&self.force_feedback),
            "turret": sec(&self.turret),
        })
    }
}

/// Connection to the game as the link sees it.
#[derive(Debug, Clone, Default)]
pub struct LinkState {
    pub connected: bool,
    /// When the last stream ended.
    pub ended: Option<Instant>,
    pub last_frame: Option<Instant>,
    /// A protocol error: the status turns red.
    pub error: Option<String>,
    /// The game refused the passphrase (UNAUTHENTICATED); no new call until it changes.
    pub auth_rejected: bool,
    /// Frames counted for the rate, per second.
    pub rate_hz: f32,
}

/// Another place counts after so long: the game says that the player sits down, their role and the
/// vehicle one after the other, and the dashboards should turn once.
const SETTLED: Duration = Duration::from_millis(300);

/// Where the player is, as the dashboards were told.
#[derive(Debug, Default)]
struct Place {
    told: Option<Travel>,
    /// Another one, and since when.
    next: Option<(Travel, Instant)>,
}

impl Place {
    /// The place to tell of, once it is another one.
    fn settle(&mut self, now: Travel, at: Instant) -> Option<Travel> {
        if self.told.as_ref() == Some(&now) {
            self.next = None;
            return None;
        }
        if self.told.is_some() {
            let since = match &self.next {
                Some((next, since)) if *next == now => *since,
                _ => {
                    self.next = Some((now, at));
                    return None;
                }
            };
            if at.duration_since(since) < SETTLED {
                return None;
            }
        }
        self.next = None;
        self.told = Some(now.clone());
        Some(now)
    }
}

pub struct Hub {
    pub snapshot: RwLock<Snapshot>,
    pub link: RwLock<LinkState>,
    pub client: RwLock<ClientInfo>,
    /// A game runs, of whatever channel: `client` knows only the channel the player chose.
    pub game_alive: AtomicBool,
    /// The game (its process id) that ScCoPilot was last started for.
    pub copilot_for: Mutex<Option<u32>>,
    pub status: watch::Sender<SystemStatus>,
    pub settings: watch::Sender<Settings>,
    pub forwarding: RwLock<ForwardingStatus>,
    /// Ticks once per merged frame.
    pub frames: broadcast::Sender<()>,
    pub events: broadcast::Sender<GameEvent>,
    event_log: Mutex<VecDeque<GameEvent>>,
    place: Mutex<Place>,
    event_seq: AtomicU64,
    pub frames_total: AtomicU64,
    /// The game's action catalog (5.x), cached.
    pub catalog: RwLock<Option<(Instant, Vec<GameAction>)>>,
    /// Errors that are not the game's: API port busy, bad settings.
    pub local_error: RwLock<Option<String>>,
    /// The tray's "pause forwarding".
    pub forwarding_paused: AtomicBool,
    /// `/navigation/heading-marker` and when it was set (Unix ms).
    pub heading_marker: RwLock<Option<(scmon_model::HeadingMarker, i64)>>,
    /// The pilot's stick at the last frame ([`crate::sticks`]).
    pub controls: RwLock<Option<scmon_model::Controls>>,
    /// The messages in force ([`crate::messages`]).
    pub messages: crate::messages::State,
    /// What the scanner found, read off the screen ([`crate::scan`]).
    pub scan: crate::scan::State,
    /// The shards the player was on ([`crate::shards`]).
    pub shards: crate::shards::State,
    /// What only Game.log tells ([`crate::gamelog`]).
    pub gamelog: crate::gamelog::State,
    /// What the computer and the game use ([`crate::pc`]).
    pub pc: crate::pc::State,
    /// The dashboards, and the layouts sent to them ([`crate::dashboards`]).
    pub dashboards: crate::dashboards::State,
    /// The player's screens ([`crate::screens`]).
    pub screens: crate::screens::State,
    /// Which of them are open ([`crate::stage`]).
    pub stage: crate::stage::State,
    /// Access tokens and the OAuth requests waiting for the player.
    pub access: crate::access::Access,
    pub started: Instant,
}

impl Hub {
    pub fn new(settings: Settings) -> Self {
        Self {
            snapshot: RwLock::default(),
            link: RwLock::default(),
            client: RwLock::default(),
            game_alive: AtomicBool::new(false),
            copilot_for: Mutex::default(),
            status: watch::channel(SystemStatus::default()).0,
            settings: watch::channel(settings).0,
            forwarding: RwLock::default(),
            frames: broadcast::channel(16).0,
            events: broadcast::channel(256).0,
            event_log: Mutex::new(VecDeque::with_capacity(EVENT_LOG)),
            place: Mutex::default(),
            event_seq: AtomicU64::new(0),
            frames_total: AtomicU64::new(0),
            catalog: RwLock::new(None),
            local_error: RwLock::new(None),
            forwarding_paused: AtomicBool::new(false),
            heading_marker: RwLock::default(),
            controls: RwLock::default(),
            messages: Default::default(),
            scan: Default::default(),
            shards: Default::default(),
            gamelog: Default::default(),
            pc: Default::default(),
            dashboards: crate::dashboards::State::load(),
            screens: crate::screens::State::load(),
            stage: Default::default(),
            access: Default::default(),
            started: Instant::now(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.borrow().clone()
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn client(&self) -> ClientInfo {
        self.client
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn link(&self) -> LinkState {
        self.link.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The running client accepts actions (probed on connect).
    pub fn writable(&self) -> bool {
        self.client
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .capabilities
            .actions
            == Some(true)
    }

    pub fn update_client(&self, f: impl FnOnce(&mut ClientInfo)) {
        f(&mut self.client.write().unwrap_or_else(|e| e.into_inner()));
    }

    pub fn update_link(&self, f: impl FnOnce(&mut LinkState)) {
        f(&mut self.link.write().unwrap_or_else(|e| e.into_inner()));
    }

    /// Merges a frame, derives events from what changed, and wakes the streams.
    pub fn push_frame(&self, frame: pb::TelemetryStreamResponse) {
        let game_events: Vec<i32> = frame
            .events
            .as_ref()
            .map(|e| e.events.iter().map(|ev| ev.r#type).collect())
            .unwrap_or_default();
        let derived = {
            let mut snap = self.snapshot.write().unwrap_or_else(|e| e.into_inner());
            let before = snap.clone();
            snap.merge(frame);
            crate::derive::changes(&before, &snap)
        };
        self.tell_place();
        for t in game_events {
            if let Some(kind) = crate::map::game_event(t) {
                self.emit(kind, EventSource::Game, None);
            }
        }
        for (kind, mut detail) in derived {
            use EventKind::{QuantumArrived, QuantumInterrupted, QuantumStarted};
            if detail.is_none()
                && matches!(kind, QuantumStarted | QuantumArrived | QuantumInterrupted)
            {
                let snap = self.snapshot();
                let vehicle = snap.vehicle.and_then(|v| crate::map::vehicle(&v.value));
                let class = vehicle.map(|v| v.class_name).unwrap_or_default();
                detail = self.gamelog.target_name(&class, crate::now_ms());
            }
            self.emit(kind, EventSource::Derived, detail);
        }
        self.frames_total.fetch_add(1, Ordering::Relaxed);
        self.update_link(|l| l.last_frame = Some(Instant::now()));
        let _ = self.frames.send(());
    }

    /// Where the dashboards were told the player is.
    pub fn place(&self) -> Option<Travel> {
        let place = self.place.lock().unwrap_or_else(|e| e.into_inner());
        place.told.clone()
    }

    /// Tells the dashboards where the player is, when that is another place.
    fn tell_place(&self) {
        let Some(now) = crate::resources::View::new(self).place_now() else {
            return;
        };
        let mut place = self.place.lock().unwrap_or_else(|e| e.into_inner());
        let new = place.settle(now, Instant::now());
        drop(place);
        if let Some(new) = new
            && let Ok(kind) = serde_json::from_value(new.name().into())
        {
            self.emit(kind, EventSource::Derived, None);
        }
    }

    pub fn emit(&self, kind: EventKind, source: EventSource, detail: Option<String>) {
        // The next frame says again where the player is.
        if kind == EventKind::TelemetryLost {
            *self.place.lock().unwrap_or_else(|e| e.into_inner()) = Place::default();
        }
        let ev = GameEvent {
            seq: self.event_seq.fetch_add(1, Ordering::Relaxed) + 1,
            at_unix_ms: crate::now_ms(),
            kind,
            source,
            detail,
        };
        log::debug!("event {:?} {:?}", ev.kind, ev.detail);
        {
            let mut log = self.event_log.lock().unwrap_or_else(|e| e.into_inner());
            if log.len() == EVENT_LOG {
                log.pop_front();
            }
            log.push_back(ev.clone());
        }
        let _ = self.events.send(ev);
    }

    /// The last `limit` events, oldest first; only those after `since` when given.
    pub fn recent_events(&self, limit: usize, since: Option<u64>) -> Vec<GameEvent> {
        let log = self.event_log.lock().unwrap_or_else(|e| e.into_inner());
        let items: Vec<GameEvent> = log
            .iter()
            .filter(|e| since.is_none_or(|s| e.seq > s))
            .cloned()
            .collect();
        let skip = items.len().saturating_sub(limit);
        items.into_iter().skip(skip).collect()
    }

    /// Drops the telemetry (the game closed): resources become unavailable.
    pub fn clear_snapshot(&self) {
        *self.snapshot.write().unwrap_or_else(|e| e.into_inner()) = Snapshot::default();
        *self.controls.write().unwrap_or_else(|e| e.into_inner()) = None;
        *self.catalog.write().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = self.frames.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_counts_when_it_stays() {
        let mut p = Place::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(p.settle(Travel::FOOT, t), Some(Travel::FOOT), "at once");
        // The seat first, then the role.
        assert_eq!(p.settle(Travel::SHIP_PILOT, at(1000)), None);
        assert_eq!(p.settle(Travel::SHIP_GUNNER, at(1100)), None);
        assert_eq!(p.settle(Travel::SHIP_GUNNER, at(1350)), None);
        let told = p.settle(Travel::SHIP_GUNNER, at(1400));
        assert_eq!(told, Some(Travel::SHIP_GUNNER));
        assert_eq!(p.settle(Travel::SHIP_GUNNER, at(1500)), None);
    }
}
