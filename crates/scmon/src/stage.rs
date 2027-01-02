//! Which of the player's screens are open, and which of its layouts each shows. A screen opens with
//! its event and closes with the other one, or when the player closes it: then it stays closed until
//! the next such event. SC Co-Pilot only shows what is told here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use scmon_model::*;

use crate::hub::Hub;
use crate::resources::View;

const TICK: Duration = Duration::from_millis(100);
/// How often the files are looked at, for those changed by hand.
const LOOK: Duration = Duration::from_secs(2);
/// A state counts, and is over, after so long: no layout flickers.
const SETTLED: Duration = Duration::from_millis(300);

/// What opens and closes screens, as it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Going {
    game: bool,
    world: bool,
    copilot: bool,
}

impl Going {
    fn runs(self, at: RunAt) -> bool {
        match at {
            RunAt::GameStart => self.game,
            RunAt::WorldEnter => self.world,
            RunAt::CoPilotStart => self.copilot,
            RunAt::ScMonStart => true,
            RunAt::Manual => false,
        }
    }

    fn over(self, at: CloseAt) -> bool {
        match at {
            CloseAt::GameFinish => !self.game,
            CloseAt::WorldLeave => !self.world,
            CloseAt::CoPilotExit => !self.copilot,
            CloseAt::ScMonExit | CloseAt::Manual => false,
        }
    }

    /// `telemetry`: the game sends its data; `running`: there is a game at all. Loading, or a
    /// moment without data, ends nothing.
    fn next(self, telemetry: bool, running: bool, state: GameState, copilot: bool) -> Self {
        let game = telemetry || self.game && running;
        let world = match state {
            GameState::InGame => true,
            GameState::FrontEnd => false,
            GameState::Loading | GameState::Unknown => self.world,
        };
        Self {
            game,
            world: world && game,
            copilot,
        }
    }
}

/// The states that hold, each once it has stayed so.
#[derive(Debug, Default)]
struct Settle {
    told: BTreeSet<&'static str>,
    /// Those that are about to change, and since when.
    turning: HashMap<&'static str, Instant>,
}

impl Settle {
    /// `in_world`: the player is somewhere, also while the game does not say where (in its menus,
    /// or changing servers).
    fn update(&mut self, now: &BTreeSet<&'static str>, in_world: bool, at: Instant) {
        // The first ones, and another place, which has settled already (`Hub::place`), at once.
        if self.told.is_empty() {
            self.told = now.clone();
        }
        if let Some(place) = now.iter().find(|s| is_place_state(s)) {
            self.told.retain(|s| !is_place_state(s));
            self.told.insert(place);
        }
        let mut now = now.clone();
        if in_world && !now.iter().any(|s| is_place_state(s)) {
            let place = |s: &&&str| is_place_state(s) || **s == "eva";
            now.extend(self.told.iter().filter(place));
        }
        let other: Vec<&'static str> = self.told.symmetric_difference(&now).copied().collect();
        self.turning.retain(|s, _| other.contains(s));
        for s in other {
            let since = *self.turning.entry(s).or_insert(at);
            if at.duration_since(since) >= SETTLED {
                self.turning.remove(s);
                if !self.told.remove(s) {
                    self.told.insert(s);
                }
            }
        }
    }
}

#[derive(Default)]
struct Stage {
    going: Going,
    settle: Settle,
    /// Whether each screen of this computer is open, and what went on when that was last looked at.
    open: BTreeMap<String, (bool, Going)>,
    list: Vec<ScreenEntry>,
    now: ScreensNow,
}

impl Stage {
    fn on_computer(&self) -> impl Iterator<Item = (&ScreenEntry, &ScreenProfile)> {
        use ScreenSource::*;
        let here = |s: &ScreenProfile| matches!(s.source, Tab | Window | Monitor);
        let entry = move |e: &'_ ScreenEntry| e.screen.as_ref().is_some_and(here);
        let all = self.list.iter().filter(move |e| entry(e));
        all.filter_map(|e| Some((e, e.screen.as_ref()?)))
    }

    /// Opens and closes by what changed since the last time. A screen seen for the first time is
    /// as if everything had begun just now. Whether one in a window of its own has opened.
    fn turn(&mut self, going: Going) -> bool {
        let mut window = false;
        self.going = going;
        let mut open = BTreeMap::new();
        for (e, s) in self.on_computer() {
            let was = self.open.get(&e.file).copied();
            let begins = going.runs(s.run_at) && was.is_none_or(|(_, b)| !b.runs(s.run_at));
            let ends = going.over(s.close_at) && was.is_some_and(|(_, b)| !b.over(s.close_at));
            let was = was.is_some_and(|(is, _)| is);
            let is = begins || was && !ends;
            window |= begins && !was && s.source != ScreenSource::Tab;
            open.insert(e.file.clone(), (is, going));
        }
        // One whose file cannot be read just now goes on from here once it can.
        for e in self.list.iter().filter(|e| e.screen.is_none()) {
            if let Some(was) = self.open.get(&e.file) {
                open.insert(e.file.clone(), *was);
            }
        }
        self.open = open;
        window
    }

    fn tell(&mut self, revision: String) {
        let states: Vec<String> = self.settle.told.iter().map(|s| s.to_string()).collect();
        let shown = |e: &ScreenEntry| self.open.get(&e.file).is_some_and(|o| o.0);
        let open = self.on_computer().filter(|(e, _)| shown(e));
        let open = open.map(|(e, s)| OpenScreen {
            file: e.file.clone(),
            revision: e.revision.clone(),
            layout: s.layout_for(&states),
        });
        let open = open.collect();
        self.now = ScreensNow {
            states,
            open,
            revision,
        };
    }
}

#[derive(Default)]
pub struct State(Mutex<Stage>);

impl State {
    fn lock(&self) -> MutexGuard<'_, Stage> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn now(&self) -> ScreensNow {
        self.lock().now.clone()
    }

    /// The player opens or closes a screen: where it is shown. `None`: there is none of this name
    /// on this computer.
    pub fn by_hand(&self, file: &str, open: bool) -> Option<ScreenSource> {
        let mut stage = self.lock();
        let source = stage.on_computer().find(|(e, _)| e.file == file)?.1.source;
        stage.open.get_mut(file)?.0 = open;
        let revision = stage.now.revision.clone();
        stage.tell(revision);
        Some(source)
    }

    /// Another list of screens.
    fn screens(&self, list: Vec<ScreenEntry>) {
        self.lock().list = list;
    }

    /// Whether a screen in a window of its own has opened.
    fn step(&self, going: impl FnOnce(Going) -> Going, states: &BTreeSet<&'static str>) -> bool {
        let mut stage = self.lock();
        let next = going(stage.going);
        let window = stage.turn(next);
        let in_world = next.game && !states.contains("main_menu");
        stage.settle.update(states, in_world, Instant::now());
        let revision = revision(&stage.list);
        stage.tell(revision);
        window
    }
}

fn revision(list: &[ScreenEntry]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    for e in list {
        (&e.file, &e.revision).hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// The states of this moment.
fn states(view: &View) -> BTreeSet<&'static str> {
    let mut on = BTreeSet::new();
    let mut is = |name: &'static str, yes: bool| {
        if yes {
            on.insert(name);
        }
    };
    if let Some(p) = view.player().data {
        let place = p.travel.as_ref().map(Travel::name);
        let known = GAME_STATES
            .iter()
            .flat_map(|(_, names)| names.iter().copied());
        if let Some(name) = known.into_iter().find(|n| place == Some(*n)) {
            is(name, true);
        }
        is("eva", p.locomotion == Locomotion::Eva);
        is("crime_stat", p.crime_stat > 0);
        let operator = match p.operator_mode {
            Some(OperatorMode::Flight) => Some("operator_flight"),
            Some(OperatorMode::Combat) => Some("operator_combat"),
            Some(OperatorMode::Turret) => Some("operator_turret"),
            Some(OperatorMode::Missile) => Some("operator_missile"),
            Some(OperatorMode::Scanning) => Some("operator_scanning"),
            Some(OperatorMode::Mining) => Some("operator_mining"),
            Some(OperatorMode::Salvage) => Some("operator_salvage"),
            Some(OperatorMode::Refuel) => Some("operator_refuel"),
            Some(OperatorMode::QuantumNavigation) => Some("operator_quantum_navigation"),
            Some(OperatorMode::Unknown | OperatorMode::Inactive) | None => None,
        };
        if let Some(name) = operator {
            is(name, true);
        }
    }
    let health = view.player_vitals().data.and_then(|v| v.health);
    is(
        "dead",
        health.is_some_and(|h| h.max > 0.0 && h.current <= 0.0),
    );
    let location = view.player_location().data;
    is("armistice", location.is_some_and(|l| l.armistice_zone));
    is("contract", view.contract().data.is_some());

    match view.quantum().data.map(|q| q.state) {
        Some(QuantumState::Aligning) => is("quantum_aligning", true),
        Some(QuantumState::Traveling) => is("quantum_traveling", true),
        Some(QuantumState::Cooldown) => is("quantum_cooldown", true),
        _ => {}
    }
    match view.master_mode().data.map(|m| m.mode) {
        Some(MasterModeKind::Nav) => is("mode_nav", true),
        Some(MasterModeKind::Scm) => is("mode_scm", true),
        Some(MasterModeKind::Stealth) => is("mode_stealth", true),
        _ => {}
    }
    if let Some(p) = view.power().data {
        is("engines_on", p.engines);
        is("engines_off", !p.engines);
    }
    if let Some(g) = view.landing_gear().data {
        let out = |d: Option<Deployment>| d.and_then(Deployment::is_out) == Some(true);
        is("gear_out", out(g.gear));
        is("vtol", out(g.vtol));
        is("transformed", out(g.transformation));
    }
    let landed = view.vehicle().data.and_then(|v| v.is_landed);
    is("landed", landed == Some(true));
    if let Some(w) = view.warnings().data {
        let lit = |l: WarningLevel| l.is_major() || l.is_minor();
        is("missile", lit(w.misl));
        is("hit", lit(w.hit));
        is("radar_lock", lit(w.radr));
    }
    if let Some(s) = view.session().data {
        is("main_menu", s.state == GameState::FrontEnd);
        is("loading", s.state == GameState::Loading);
        is("in_world", s.state == GameState::InGame);
        is("menu_open", s.menu_open);
    }
    on
}

pub async fn run(hub: Arc<Hub>) {
    let mut looked: Option<(Instant, u64)> = None;
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let changes = hub.screens.changes();
        if looked.is_none_or(|(at, seen)| seen != changes || at.elapsed() > LOOK) {
            let from = hub.clone();
            // The disk may be slow.
            if let Ok(list) = tokio::task::spawn_blocking(move || from.screens.list()).await {
                hub.stage.screens(list);
            }
            looked = Some((Instant::now(), changes));
        }
        let view = View::new(&hub);
        let telemetry = view.status.status == LinkStatus::Green;
        let running = view.status.game_running || hub.game_alive.load(Ordering::Relaxed);
        let state = view.session().data.map(|s| s.state).unwrap_or_default();
        let copilot = hub.dashboards.window(crate::now_ms());
        let going = |g: Going| g.next(telemetry, running, state, copilot);
        // Somebody has to show it; one that runs goes on as it is.
        if hub.stage.step(going, &states(&view)) {
            crate::tray::start_copilot(&["--screens"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(file: &str, run_at: RunAt, activate: &[&[&str]]) -> ScreenEntry {
        let layout = |on: &&[&str]| ScreenLayout {
            activate: on.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        ScreenEntry {
            file: file.into(),
            screen: Some(ScreenProfile {
                run_at,
                close_at: run_at.close_at(),
                layouts: activate.iter().map(layout).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn open(s: &State) -> Vec<String> {
        s.now().open.into_iter().map(|o| o.file).collect()
    }

    const GAME: Going = Going {
        game: true,
        world: false,
        copilot: false,
    };

    #[test]
    fn a_window_that_opens_needs_copilot() {
        let s = State::default();
        let none = BTreeSet::new();
        let mut window = screen("Window", RunAt::GameStart, &[&[]]);
        let tab = screen("Tab", RunAt::GameStart, &[&[]]);
        s.screens(vec![tab.clone()]);
        assert!(!s.step(|_| GAME, &none));
        window.screen.as_mut().unwrap().source = ScreenSource::Window;
        s.screens(vec![tab, window]);
        assert!(s.step(|_| GAME, &none) && !s.step(|_| GAME, &none));
        // Closed by hand, and Co-Pilot perhaps too: not before the next game.
        s.by_hand("Window", false);
        assert!(!s.step(|_| GAME, &none));
        assert!(!s.step(|_| Going::default(), &none) && s.step(|_| GAME, &none));
    }

    #[test]
    fn screens_open_and_close_with_their_events() {
        let s = State::default();
        let none = BTreeSet::new();
        let go = |g: Going| _ = s.step(|_| g, &none);
        s.screens(vec![
            screen("Game", RunAt::GameStart, &[&[]]),
            screen("Hand", RunAt::Manual, &[&[]]),
            screen("Tab", RunAt::CoPilotStart, &[&[]]),
            screen("World", RunAt::WorldEnter, &[&[]]),
        ]);
        go(Going::default());
        assert!(open(&s).is_empty());
        go(GAME);
        assert_eq!(open(&s), ["Game"]);
        let world = Going {
            world: true,
            copilot: true,
            ..GAME
        };
        go(world);
        assert_eq!(open(&s), ["Game", "Tab", "World"]);
        // Closed by hand it stays closed until the next game.
        assert!(s.by_hand("Game", false).is_some() && s.by_hand("Hand", true).is_some());
        assert!(s.by_hand("Nope", true).is_none());
        go(world);
        assert_eq!(open(&s), ["Hand", "Tab", "World"]);
        // Their files cannot be read for a moment.
        let good = s.0.lock().unwrap().list.clone();
        let mut bad = good.clone();
        bad.iter_mut().for_each(|e| e.screen = None);
        s.screens(bad.clone());
        go(world);
        assert!(open(&s).is_empty() && s.by_hand("Hand", false).is_none());
        s.screens(good.clone());
        go(world);
        assert_eq!(open(&s), ["Hand", "Tab", "World"]);
        // What ends and begins meanwhile counts once they can be read.
        s.screens(bad.clone());
        go(Going::default());
        s.screens(good.clone());
        go(Going::default());
        assert_eq!(open(&s), ["Hand"]);
        s.screens(bad);
        go(GAME);
        s.screens(good);
        go(GAME);
        assert_eq!(open(&s), ["Game", "Hand"]);
        go(Going::default());
        assert_eq!(open(&s), ["Hand"]);
        go(GAME);
        assert_eq!(open(&s), ["Game", "Hand"]);
    }

    #[test]
    fn a_new_screen_opens_with_what_goes_on() {
        let s = State::default();
        let none = BTreeSet::new();
        s.step(|_| GAME, &none);
        let a = screen("A", RunAt::GameStart, &[&[]]);
        let phone = |mut e: ScreenEntry| {
            e.screen.as_mut().unwrap().source = ScreenSource::Application;
            e
        };
        s.screens(vec![a, phone(screen("P", RunAt::ScMonStart, &[&[]]))]);
        let before = s.now().revision;
        s.step(|g| g, &none);
        assert_eq!(open(&s), ["A"], "a phone's is no window here");
        assert_ne!(s.now().revision, before);
        // Opened by hand with another game closing: only its own event closes it.
        let mut mixed = screen("M", RunAt::GameStart, &[&[]]);
        mixed.screen.as_mut().unwrap().close_at = CloseAt::CoPilotExit;
        s.screens(vec![mixed]);
        s.step(|g| Going { copilot: true, ..g }, &none);
        s.step(
            |_| Going {
                copilot: true,
                ..Going::default()
            },
            &none,
        );
        assert_eq!(open(&s), ["M"]);
        s.step(|_| Going::default(), &none);
        assert!(open(&s).is_empty());
    }

    #[test]
    fn a_game_goes_on_through_a_loading_screen() {
        use GameState::*;
        let g = Going::default().next(false, true, Unknown, false);
        assert!(!g.game, "no data yet");
        let g = g.next(true, true, InGame, false);
        assert!(g.game && g.world);
        let g = g.next(false, true, Unknown, false);
        assert!(g.game && g.world, "another server");
        let g = g.next(true, true, Loading, false);
        assert!(g.world);
        assert!(!g.next(true, true, FrontEnd, false).world);
        assert_eq!(g.next(false, false, Unknown, false), Going::default());
    }

    #[test]
    fn states_settle() {
        let mut s = Settle::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let set = |l: &[&'static str]| l.iter().copied().collect::<BTreeSet<_>>();
        s.update(&set(&["ship_pilot", "mode_scm"]), false, t);
        assert_eq!(s.told, set(&["ship_pilot", "mode_scm"]), "at once");
        // A flicker of 100 ms is none.
        s.update(&set(&["ship_pilot", "mode_scm", "hit"]), false, at(100));
        s.update(&set(&["ship_pilot", "mode_scm"]), false, at(200));
        s.update(&set(&["ship_pilot", "mode_scm", "hit"]), false, at(300));
        s.update(&set(&["ship_pilot", "mode_scm", "hit"]), false, at(500));
        assert!(!s.told.contains("hit"));
        // One mode takes over from the other without a gap.
        s.update(&set(&["ship_pilot", "mode_nav"]), false, at(1000));
        assert!(s.told.contains("mode_scm"));
        s.update(&set(&["ship_pilot", "mode_nav"]), false, at(1300));
        assert_eq!(s.told, set(&["ship_pilot", "mode_nav"]));
        s.update(&set(&["on_foot"]), false, at(1400));
        assert!(s.told.contains("on_foot") && !s.told.contains("ship_pilot"));
        // A menu of the game says nothing of the place, and it is none of the world.
        s.update(&set(&["menu_open"]), true, at(2000));
        s.update(&set(&["menu_open"]), true, at(9000));
        assert_eq!(s.told, set(&["menu_open", "on_foot"]));
        // Nor does it end the EVA.
        s.update(&set(&["eva", "on_foot"]), true, at(9010));
        s.update(&set(&["eva", "on_foot"]), true, at(9020 + 300));
        s.update(&set(&["menu_open"]), true, at(9400));
        s.update(&set(&["menu_open"]), true, at(9800));
        assert!(s.told.contains("eva"));
        s.update(&set(&["main_menu"]), false, at(9900));
        s.update(&set(&["main_menu"]), false, at(10300));
        assert_eq!(s.told, set(&["main_menu"]));
    }

    #[test]
    fn the_layout_follows_the_states() {
        let s = State::default();
        let on = |l: &[&'static str]| l.iter().copied().collect::<BTreeSet<_>>();
        let list = [&["on_foot"][..], &["ship_pilot"], &["quantum_traveling"]];
        s.screens(vec![screen("A", RunAt::ScMonStart, &list)]);
        let layout = || s.now().open[0].layout;
        s.step(|g| g, &on(&["ship_pilot"]));
        assert_eq!(layout(), 1);
        s.step(|g| g, &on(&["on_foot"]));
        assert_eq!(layout(), 0);
        s.0.lock().unwrap().settle = Settle::default();
        s.step(|g| g, &on(&["ship_pilot", "quantum_traveling"]));
        assert_eq!(layout(), 2);
        assert_eq!(s.now().states, ["quantum_traveling", "ship_pilot"]);
    }

    /// Whatever the game can say is in the list a player chooses from.
    #[test]
    fn a_state_of_the_game_is_a_known_one() {
        use crate::pb;
        let hub = Hub::new(Settings::default());
        hub.push_frame(pb::TelemetryStreamResponse {
            actor: Some(pb::ActorFrame {
                state: Some(pb::ActorState {
                    player_name: "Pilot".into(),
                    locomotion: pb::ActorLocomotionState::Eva as i32,
                    ..Default::default()
                }),
                vitals: Some(pb::ActorVitals {
                    health: Some(pb::Gauge {
                        current: 0.0,
                        max: 100.0,
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        let now = states(&View::new(&hub));
        let expected: BTreeSet<&str> = ["dead", "eva", "on_foot"].into();
        assert_eq!(now, expected);
        // Names in the code above, all of them.
        let text = include_str!("stage.rs");
        let text = text.split("fn states(view").nth(1).unwrap();
        let text = text.split("pub async fn run").next().unwrap();
        for (_, names) in GAME_STATES.iter().filter(|(g, _)| *g != "place") {
            for n in *names {
                assert!(text.contains(&format!("\"{n}\"")), "{n} is never told");
            }
        }
    }
}
