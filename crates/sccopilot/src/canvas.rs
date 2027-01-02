//! A canvas: what every screen is, a tab of the app, a window on another display or a phone's.
//! Elements lie on it freely and as often as wanted; a [PANEL] is a frame with a name under
//! others. Places are in the canvas's own points; the window shows it scaled.

use serde::{Deserialize, Serialize};

use crate::app::MfdPage;
use crate::guides::{self, Guide, Hold};
use crate::ship::MFD_BAR;

/// The distance the template and the snapping leave between elements.
pub const GAP: f32 = 10.0;
/// The smallest and largest side of a canvas.
/// Far over any display: in a very different shape the elements need that much.
pub const SIDES: (f32, f32) = (300.0, 60_000.0);

/// On a phone or tablet the button for the controls lies over the middle of the top edge.
pub const HANDLE: [f32; 2] = [72.0, 24.0];

/// A display.
pub const MFD: &str = "mfd";

/// A frame with a name of the user's, always under the other elements; what lies on it goes with
/// it.
pub const PANEL: &str = "panel";
/// The name of a new one.
const PANEL_TITLE: &str = "PANEL";
/// The room a panel's name takes at its top, and the edge the presets leave inside.
const PANEL_HEAD: f32 = 32.0;

/// The built-in screens, in the shape of a tablet beside the joystick.
pub const BUILT_IN: [&str; 3] = ["mfds", "interaction", "telemetry"];
pub const BUILT_IN_SIZE: [f32; 2] = [1200.0, 900.0];

/// Larger elements of several parts, with their least and first size.
const BLOCKS: [(&str, [f32; 2], [f32; 2]); 7] = [
    ("warning-lamps", [100.0, 70.0], [190.0, 480.0]),
    ("main-actions", [140.0, 100.0], [300.0, 480.0]),
    ("character-actions", [300.0, 90.0], [640.0, 150.0]),
    ("emotes", [420.0, 300.0], [660.0, 480.0]),
    ("session-info", [420.0, 70.0], [760.0, 90.0]),
    ("live-charts", [560.0, 260.0], [760.0, 340.0]),
    ("shard-stats", [640.0, 240.0], [800.0, 340.0]),
];

/// The ship's switches as single buttons: the element's kind and its caption. The last
/// [EMERGENCIES] are the emergency actions: a second tap sends them, and the player allows them in
/// ScMon.
pub const SHIP: [(&str, &str); 16] = [
    ("ship.flight-ready", "FLIGHT READY"),
    ("ship.power", "POWER"),
    ("ship.engines", "ENGINES"),
    ("ship.shields", "SHIELDS"),
    ("ship.weapons", "WEAPONS"),
    ("ship.gear", "GEAR"),
    ("ship.landing", "REQUEST LANDING"),
    ("ship.docking", "REQUEST DOCKING"),
    ("ship.lights", "LIGHTS"),
    ("ship.quantum", "QUANTUM"),
    ("ship.loading", "REQUEST LOADING"),
    ("ship.doors", "DOORS"),
    ("ship.locks", "DOOR LOCKS"),
    ("ship.emergency-exit", "EMERGENCY EXIT"),
    ("ship.eject", "EJECT"),
    ("ship.self-destruct", "SELF DESTRUCT"),
];
const EMERGENCIES: usize = 3;

pub fn is_emergency(kind: &str) -> bool {
    let last = &SHIP[SHIP.len() - EMERGENCIES..];
    last.iter().any(|(id, _)| *id == kind)
}

/// The ship's main systems, each a switch that is its warning lamp too, in the order of `ship.rs`'s
/// `systems`: the first ones show a fault by the color of their text, the other [SYSTEM_KINDS] on
/// a lamp of their own.
pub const SYSTEMS: [(&str, &str); 2 * SYSTEM_KINDS] = [
    ("system.power", "POWER"),
    ("system.engines", "ENGINES"),
    ("system.shields", "SHIELDS"),
    ("system.weapons", "WEAPONS"),
    ("system-lamp.power", "POWER + PWR"),
    ("system-lamp.engines", "ENGINES + THR"),
    ("system-lamp.shields", "SHIELDS + SHLD"),
    ("system-lamp.weapons", "WEAPONS + WPN"),
];
pub const SYSTEM_KINDS: usize = 4;

/// Kinds that are one warning lamp or one live value with its chart: `lamp.<name>`,
/// `chart.<name>`, in the order of `ship.rs`'s lamps and [crate::telemetry::METRICS].
pub const LAMPS: [(&str, &str); 12] = [
    ("lamp.misl", "MISL"),
    ("lamp.hit", "HIT"),
    ("lamp.prox", "PROX"),
    ("lamp.pwr", "PWR"),
    ("lamp.thr", "THR"),
    ("lamp.shld", "SHLD"),
    ("lamp.wpn", "WPN"),
    ("lamp.cool", "COOL"),
    ("lamp.radr", "RADR"),
    ("lamp.qdrv", "QDRV"),
    ("lamp.fuel", "FUEL"),
    ("lamp.boost", "BOOST"),
];
pub const CHARTS: [(&str, &str); 22] = [
    ("chart.fps", "FPS"),
    ("chart.frame", "FRAME"),
    ("chart.ping", "PING"),
    ("chart.server-fps", "SERVER FPS"),
    ("chart.inbound", "INBOUND"),
    ("chart.outbound", "OUTBOUND"),
    ("chart.loss", "PACKET LOSS"),
    ("chart.vram", "VRAM"),
    ("chart.main-thread", "MAIN THREAD"),
    ("chart.render-thread", "RENDER THREAD"),
    ("chart.gpu-time", "GPU TIME"),
    ("chart.server-frame", "SERVER FRAME"),
    ("chart.pc-cpu", "CPU"),
    ("chart.game-cpu", "GAME CPU"),
    ("chart.pc-ram", "RAM"),
    ("chart.game-ram", "GAME RAM"),
    ("chart.pc-gpu", "GPU"),
    ("chart.game-gpu", "GAME GPU"),
    ("chart.gpu-temp", "GPU TEMP"),
    ("chart.gpu-power", "GPU POWER"),
    ("chart.gpu-memory", "GPU MEMORY"),
    ("chart.gpu-fan", "GPU FAN"),
];
/// The same values as numbers only, without the moving chart, in the same order.
pub const NUMBERS: [(&str, &str); 22] = [
    ("number.fps", "FPS"),
    ("number.frame", "FRAME"),
    ("number.ping", "PING"),
    ("number.server-fps", "SERVER FPS"),
    ("number.inbound", "INBOUND"),
    ("number.outbound", "OUTBOUND"),
    ("number.loss", "PACKET LOSS"),
    ("number.vram", "VRAM"),
    ("number.main-thread", "MAIN THREAD"),
    ("number.render-thread", "RENDER THREAD"),
    ("number.gpu-time", "GPU TIME"),
    ("number.server-frame", "SERVER FRAME"),
    ("number.pc-cpu", "CPU"),
    ("number.game-cpu", "GAME CPU"),
    ("number.pc-ram", "RAM"),
    ("number.game-ram", "GAME RAM"),
    ("number.pc-gpu", "GPU"),
    ("number.game-gpu", "GAME GPU"),
    ("number.gpu-temp", "GPU TEMP"),
    ("number.gpu-power", "GPU POWER"),
    ("number.gpu-memory", "GPU MEMORY"),
    ("number.gpu-fan", "GPU FAN"),
];
/// The vehicle's instruments as numbers, in the order of `flight_value` (telemetry.rs).
pub const FLIGHT: [(&str, &str); 12] = [
    ("flight.speed", "SPEED"),
    ("flight.altitude", "ALTITUDE"),
    ("flight.radar-altitude", "RADAR ALT"),
    ("flight.climb", "CLIMB"),
    ("flight.heading", "HEADING"),
    ("flight.g", "G LOAD"),
    ("flight.air", "AIR DENSITY"),
    ("flight.hydrogen", "HYDROGEN"),
    ("flight.quantum-fuel", "QUANTUM FUEL"),
    ("flight.boost", "BOOST"),
    ("flight.shields", "SHIELDS"),
    ("flight.hull", "HULL"),
];
/// More times beside [CLOCK], in the order of `one_time` (telemetry.rs).
pub const TIMES: [(&str, &str); 4] = [
    ("time.utc", "UTC TIME"),
    ("time.universe", "UNIVERSE TIME"),
    ("time.game", "GAME RUNNING"),
    ("time.pc", "PC RUNNING"),
];
/// The clock, and the cards of the session strip one by one, in its order.
pub const CLOCK: &str = "info.time";
pub const INFO: [(&str, &str); 7] = [
    (CLOCK, "TIME"),
    ("info.game", "GAME"),
    ("info.shard", "SHARD"),
    ("info.mode", "MODE"),
    ("info.player", "PLAYER"),
    ("info.telemetry", "TELEMETRY"),
    ("info.scmon", "SC MONITOR"),
];
/// The parts of the biometrics display one by one, in the order of [crate::bio::part].
pub const BIO: [(&str, &str); 14] = [
    ("bio.figure", "BODY"),
    ("bio.health", "HEALTH"),
    ("bio.pulse", "PULSE"),
    ("bio.hydration", "HYDRATION"),
    ("bio.nutrition", "NUTRITION"),
    ("bio.temperature", "BODY TEMP"),
    ("bio.oxygen", "OXYGEN"),
    ("bio.radiation", "RADIATION"),
    ("bio.intoxication", "INTOXICATION"),
    ("bio.outside", "OUTSIDE TEMP"),
    ("bio.gravity", "GRAVITY"),
    ("bio.pressure", "PRESSURE"),
    ("bio.locomotion", "ON FOOT / EVA / SEATED"),
    ("bio.air", "AIR QUALITY"),
];
/// The parts of the PLAYER page one by one, in the order of [crate::playerview::part].
pub const PLAYER: [(&str, &str); 6] = [
    ("player.name", "NAME"),
    ("player.crimestat", "CRIMESTAT"),
    ("player.wallet", "WALLET"),
    ("player.location", "LOCATION"),
    ("player.contract", "CONTRACT"),
    ("player.journal", "JOURNAL"),
];
/// The parts of the WEAPONS page one by one: its settings in the order of
/// [crate::weaponsview::SETTINGS], then the rest in the order of `one_weapons`.
pub const WEAPONS: [(&str, &str); 13] = [
    ("weapons.gimbal-lock", "GIMBAL LOCK"),
    ("weapons.stagger", "STAGGER"),
    ("weapons.lag-pips", "LAG PIPS"),
    ("weapons.single-pips", "SINGLE PIPS"),
    ("weapons.fade-pips", "FADE PIPS"),
    ("weapons.precision-lines", "PREC LINES"),
    ("weapons.magnified-ui", "MAG UI"),
    ("weapons.convergence", "CONVERGE"),
    ("weapons.mode", "MASTER MODE"),
    ("weapons.decoy", "DECOY"),
    ("weapons.noise", "NOISE"),
    ("weapons.preset", "PRESET"),
    ("weapons.list", "WEAPONS LIST"),
];

/// Kinds that send one of the player's actions: `tap.<the game's action>`.
pub const TAP: &str = "tap.";

/// The larger elements.
pub fn blocks() -> impl Iterator<Item = &'static str> {
    BLOCKS.iter().map(|(id, ..)| *id)
}

/// The least and the first size of an element; `None` for a kind there is not.
pub fn sizes(kind: &str) -> Option<([f32; 2], [f32; 2])> {
    if kind == MFD {
        return Some((
            [200.0, 200.0 * (1.0 + MFD_BAR)],
            [480.0, 480.0 * (1.0 + MFD_BAR)],
        ));
    }
    if kind == PANEL {
        return Some(([80.0, 50.0], [420.0, 240.0]));
    }
    if let Some((_, least, first)) = BLOCKS.iter().find(|(id, ..)| *id == kind) {
        return Some((*least, *first));
    }
    if SHIP.iter().any(|(id, _)| *id == kind) {
        return Some(([70.0, 40.0], [160.0, 80.0]));
    }
    match SYSTEMS.iter().position(|(id, _)| *id == kind) {
        Some(i) if i < SYSTEM_KINDS => return Some(([70.0, 40.0], [160.0, 80.0])),
        Some(_) => return Some(([70.0, 56.0], [160.0, 100.0])),
        None => {}
    }
    if LAMPS.iter().any(|(id, _)| *id == kind) {
        return Some(([60.0, 34.0], [120.0, 60.0]));
    }
    if CHARTS.iter().any(|(id, _)| *id == kind) {
        return Some(([120.0, 60.0], [300.0, 160.0]));
    }
    if NUMBERS.iter().chain(&FLIGHT).any(|(id, _)| *id == kind) {
        return Some(([60.0, 34.0], [140.0, 70.0]));
    }
    if INFO.iter().chain(&TIMES).any(|(id, _)| *id == kind) {
        return Some(([90.0, 44.0], [200.0, 70.0]));
    }
    match BIO.iter().position(|(id, _)| *id == kind) {
        Some(0) => return Some(([110.0, 170.0], [240.0, 360.0])),
        Some(1..=8) => return Some(([70.0, 70.0], [140.0, 140.0])),
        Some(_) => return Some(([80.0, 36.0], [150.0, 60.0])),
        None => {}
    }
    match PLAYER.iter().position(|(id, _)| *id == kind) {
        Some(0..=2) => return Some(([100.0, 40.0], [260.0, 70.0])),
        Some(3 | 4) => return Some(([140.0, 80.0], [300.0, 150.0])),
        Some(_) => return Some(([240.0, 120.0], [420.0, 300.0])),
        None => {}
    }
    match WEAPONS.iter().position(|(id, _)| *id == kind) {
        Some(0..=8) => return Some(([70.0, 40.0], [160.0, 80.0])),
        Some(9 | 10) => return Some(([60.0, 50.0], [110.0, 100.0])),
        Some(11) => return Some(([120.0, 44.0], [260.0, 80.0])),
        Some(_) => return Some(([200.0, 90.0], [420.0, 240.0])),
        None => {}
    }
    let action = kind.strip_prefix(TAP)?;
    crate::interaction::item(action).map(|_| ([60.0, 50.0], [110.0, 100.0]))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Element {
    /// Its number on this canvas.
    pub id: u32,
    /// [MFD], [PANEL], one of the larger ones, one of [SHIP], [SYSTEMS], [LAMPS], [CHARTS], [NUMBERS], [FLIGHT], [INFO], [TIMES], [BIO], [PLAYER]
    /// or [WEAPONS], or [TAP] with an action.
    pub kind: String,
    /// The page an MFD starts on ([page_id]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// The page it starts on when the player is on foot; empty: the one that goes with `page`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub foot_page: String,
    /// A panel's name; empty: none is shown.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The name is kept and not shown.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_title: bool,
    /// What lies on the panel is scaled with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    /// The panel it lies on and goes with; 0: none.
    #[serde(skip_serializing_if = "none")]
    pub on: u32,
    /// x, y, width, height.
    pub rect: [f32; 4],
    #[serde(skip)]
    pub(crate) slot: Slot,
}

/// The place an MFD has in a group that was pulled out of its shape: the MFD is square in the
/// middle of it, and as large as before once the panel has its old shape again. Kept only while
/// the editor runs, and no difference between two elements.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Slot(Option<[f32; 4]>);

impl PartialEq for Slot {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Canvas {
    pub size: [f32; 2],
    /// From the back to the front.
    pub elements: Vec<Element>,
}

fn none(on: &u32) -> bool {
    *on == 0
}

/// A change made in the editor.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// A new element of this kind, its middle here (or where there is room).
    Add(String, Option<[f32; 2]>),
    Place(u32, [f32; 4]),
    /// The same with the pointer: a panel takes what it is put under.
    Drop(u32, [f32; 4]),
    Page(u32, MfdPage),
    FootPage(u32, MfdPage),
    /// A panel's name.
    Title(u32, String),
    /// Whether it is not shown.
    HideTitle(u32, bool),
    /// Whether what lies on a panel is scaled with it.
    Group(u32, bool),
    Copy(u32),
    Front(u32),
    Remove(u32),
    /// An element, a panel with what lies on it ([Canvas::clip]).
    Paste(Vec<Element>),
}

/// An MFD page as it is saved.
pub fn page_id(p: MfdPage) -> &'static str {
    match p {
        MfdPage::Navigation => "navigation",
        MfdPage::Status => "status",
        MfdPage::Weapons => "weapons",
        MfdPage::Ship => "ship",
        MfdPage::Biometrics => "biometrics",
        MfdPage::Player => "player",
        MfdPage::Server => "server",
    }
}

impl Element {
    /// The place it has in its group.
    fn slot(&self) -> [f32; 4] {
        self.slot.0.unwrap_or(self.rect)
    }

    /// At `r` by itself.
    fn put(&mut self, r: [f32; 4]) {
        self.rect = r;
        self.slot = Slot::default();
    }

    /// A panel's name as far as it is shown.
    pub fn shown_title(&self) -> &str {
        if self.hide_title { "" } else { &self.title }
    }

    /// The page an MFD starts on.
    pub fn page(&self) -> MfdPage {
        MfdPage::ALL
            .into_iter()
            .find(|p| page_id(*p) == self.page)
            .unwrap_or(MfdPage::Navigation)
    }

    /// The page chosen for when the player is on foot.
    pub fn foot_page(&self) -> Option<MfdPage> {
        MfdPage::ON_FOOT
            .into_iter()
            .find(|p| page_id(*p) == self.foot_page)
    }
}

/// `rect` as an element of this kind may have it: not under its least size, on the canvas, an
/// MFD always the square display with the bar under it.
pub fn fit(kind: &str, rect: [f32; 4], canvas: [f32; 2]) -> [f32; 4] {
    let least = sizes(kind).map_or([40.0, 40.0], |s| s.0);
    let [x, y, w, h] = rect.map(|v| if v.is_finite() { v } else { 0.0 });
    let (w, h) = if kind == MFD {
        let tall = 1.0 + MFD_BAR;
        let w = w.max(least[0]).min(canvas[0]).min(canvas[1] / tall);
        (w, w * tall)
    } else {
        (
            w.max(least[0]).min(canvas[0]),
            h.max(least[1]).min(canvas[1]),
        )
    };
    // An MFD's height may come out a hair over the canvas's.
    let x = x.clamp(0.0, (canvas[0] - w).max(0.0));
    let y = y.clamp(0.0, (canvas[1] - h).max(0.0));
    [x, y, w, h]
}

/// Whether `r` is all in `on`.
fn within(r: [f32; 4], on: [f32; 4]) -> bool {
    (0..2).all(|k| r[k] >= on[k] - 0.5 && r[k] + r[k + 2] <= on[k] + on[k + 2] + 0.5)
}

/// Where an MFD goes in this place: square with its bar, in the middle.
pub fn squared([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    let wide = w.min(h / (1.0 + MFD_BAR));
    let high = wide * (1.0 + MFD_BAR);
    [x + (w - wide) / 2.0, y + (h - high) / 2.0, wide, high]
}

impl Canvas {
    pub fn new(size: [f32; 2]) -> Self {
        Self {
            size: size.map(|v| v.clamp(SIDES.0, SIDES.1)),
            elements: Vec::new(),
        }
    }

    /// A built-in screen ([BUILT_IN]) as it comes with the app.
    pub fn built_in(id: &str) -> Option<Self> {
        let mut c = Self::new(BUILT_IN_SIZE);
        let [w, h] = c.size;
        let own = |list: &[(&str, &str)]| -> Vec<String> {
            list.iter().map(|(id, _)| id.to_string()).collect()
        };
        let tap = |a: &str| format!("{TAP}{a}");
        let full = w - 2.0 * GAP;
        match id {
            "mfds" => {
                const LAMP: f32 = 110.0;
                let mfd = (w - LAMP - 4.0 * GAP) / 2.0;
                let mh = (mfd * (1.0 + MFD_BAR)).round();
                // The first two: the actions and the promo pictures know them by their numbers.
                c.push(MFD, "navigation", [GAP, GAP, mfd, mh]);
                c.push(MFD, "status", [w - GAP - mfd, GAP, mfd, mh]);
                let lamps = [2.0 * GAP + mfd, GAP, LAMP, mh];
                c.grid(&own(&LAMPS), 1, 6.0, lamps);
                let mut ship = own(&SHIP[..SHIP.len() - EMERGENCIES]);
                ship.extend(
                    [
                        "v_toggle_all_portlocks",
                        "v_light_amplification_toggle",
                        "v_invoke_ping",
                    ]
                    .map(tap),
                );
                let y = mh + 2.0 * GAP;
                c.group("ACTIONS", 8, &ship, [GAP, y, full, h - y - GAP]);
            }
            "interaction" => {
                let taps = |l: &[crate::interaction::Item]| -> Vec<String> {
                    l.iter().map(|(_, a, _)| tap(a)).collect()
                };
                let row = 166.0;
                let character = taps(&crate::interaction::CHARACTER);
                c.group("CHARACTER", 6, &character, [GAP, GAP, full, row]);
                let [greetings, feelings, fun] =
                    crate::interaction::EMOTES.map(|(t, l)| (t.to_uppercase(), taps(l)));
                let y = row + 2.0 * GAP;
                c.group(&greetings.0, 9, &greetings.1, [GAP, y, full, row]);
                let y = y + row + GAP;
                let (left, rest) = (520.0, h - y - GAP);
                c.group(&feelings.0, 4, &feelings.1, [GAP, y, left, rest]);
                let x = left + 2.0 * GAP;
                c.group(&fun.0, 5, &fun.1, [x, y, w - x - GAP, rest]);
            }
            "telemetry" => {
                let cards: Vec<String> = own(&INFO).into_iter().filter(|k| k != CLOCK).collect();
                c.group("SESSION", cards.len(), &cards, [GAP, GAP, full, 112.0]);
                let y = 112.0 + 2.0 * GAP;
                c.group("LIVE", 4, &own(&CHARTS[..8]), [GAP, y, full, 370.0]);
                let y = y + 370.0 + GAP;
                c.push("shard-stats", "", [GAP, y, full, h - y - GAP]);
            }
            _ => return None,
        }
        Some(c)
    }

    /// A panel in `rect` with elements of these kinds on it, in `columns`.
    fn group(&mut self, title: &str, columns: usize, kinds: &[String], rect: [f32; 4]) {
        let id = self.push(PANEL, "", rect);
        if let Some(e) = self.elements.iter_mut().find(|e| e.id == id) {
            e.title = title.into();
        }
        let [x, y, w, h] = rect;
        let inside = [x + GAP, y + PANEL_HEAD, w - 2.0 * GAP, h - PANEL_HEAD - GAP];
        self.grid(kinds, columns, 8.0, inside);
    }

    /// Elements of these kinds side by side in `columns`, `gap` apart, filling `rect`.
    fn grid(&mut self, kinds: &[String], columns: usize, gap: f32, [x, y, w, h]: [f32; 4]) {
        let lines = kinds.len().div_ceil(columns) as f32;
        let each = [
            (w - (columns - 1) as f32 * gap) / columns as f32,
            (h - (lines - 1.0) * gap) / lines,
        ];
        for (i, kind) in kinds.iter().enumerate() {
            let at = [(i % columns) as f32, (i / columns) as f32];
            let [ex, ey] = [0, 1].map(|k| [x, y][k] + at[k] * (each[k] + gap));
            self.push(kind, "", [ex, ey, each[0], each[1]]);
        }
    }

    /// The template for a wide display: the ship's actions, then three MFDs with the warnings
    /// after the first (fewer on a narrow one); what is left under them on a higher one takes
    /// charts, shard and emotes, where they fit side by side.
    pub fn wide(size: [f32; 2]) -> Self {
        let mut c = Self::new(size);
        let [w, h] = c.size;
        let tall = 1.0 + MFD_BAR;
        // The room beside `n` MFDs: the actions, the lamps, the gaps.
        let free = |n: usize| w - (n + 3) as f32 * GAP;
        let width = |n: usize| (free(n) - 330.0) / n as f32;
        let Some(n) = (1..=3).rev().find(|n| width(*n) >= 200.0) else {
            c.push(MFD, "navigation", [GAP, GAP, w, w * tall]);
            return c;
        };
        let mfd = ((h - 2.0 * GAP) / tall).min(width(n)).floor();
        let mh = mfd * tall;
        let sides = free(n) - n as f32 * mfd;
        let actions = (sides * 0.55).round();
        let mut x = GAP;
        for (kind, page, width) in [
            ("main-actions", "", actions),
            (MFD, "navigation", mfd),
            ("warning-lamps", "", sides - actions),
            (MFD, "status", mfd),
            (MFD, "weapons", mfd),
        ]
        .into_iter()
        .take(n + 2)
        {
            c.push(kind, page, [x, GAP, width, mh]);
            x += width + GAP;
        }
        let rest = h - mh - 3.0 * GAP;
        let lower = ["live-charts", "shard-stats", "emotes"];
        let least = lower.map(|k| sizes(k).map_or(0.0, |s| s.0[0]));
        // What each gets over its least width.
        let more = (w - 4.0 * GAP - least.iter().sum::<f32>()) / 3.0;
        if rest >= 300.0 && more >= 0.0 {
            let mut x = GAP;
            for (kind, least) in lower.into_iter().zip(least) {
                c.push(kind, "", [x, mh + 2.0 * GAP, least + more, rest]);
                x += least + more + GAP;
            }
        }
        c
    }

    /// The template for a phone or tablet, as its own layout: two MFDs at the sides, the lamps
    /// (on foot the actions) between them; the ship's buttons under those on a phone, in two rows
    /// under the MFDs on a tablet. The middle of the top edge stays free for the controls.
    pub fn device(size: [f32; 2], phone: bool, foot: bool) -> Self {
        /// The least width between the MFDs; the room between small elements.
        const MIDDLE: f32 = 170.0;
        const SMALL: f32 = 6.0;
        let mut c = Self::new(size);
        let [w, h] = c.size;
        let tall = 1.0 + MFD_BAR;
        let rows = if phone { 0.0 } else { 2.0 };
        let mfd = ((h - rows * (56.0 + SMALL)) / tall)
            .min((w - MIDDLE) / 2.0 - SMALL)
            .max(200.0)
            .floor();
        let mh = mfd * tall;
        let row = ((h - mh) / 2.0 - SMALL).clamp(56.0, 150.0);
        let used = mh + rows * (row + SMALL);
        let top = ((h - used) / 2.0).max(0.0);
        let pages = if foot {
            ["biometrics", "player"]
        } else {
            ["navigation", "status"]
        };
        c.push(MFD, pages[0], [0.0, top, mfd, mh]);
        c.push(MFD, pages[1], [w - mfd, top, mfd, mh]);
        let mut grid =
            |kinds: &[String], columns: usize, r: [f32; 4]| c.grid(kinds, columns, SMALL, r);
        let own = |list: &[(&str, &str)]| -> Vec<String> {
            list.iter().map(|(id, _)| id.to_string()).collect()
        };
        let taps = |list: &[crate::interaction::Item]| -> Vec<String> {
            list.iter().map(|(_, a, _)| format!("{TAP}{a}")).collect()
        };
        let x = mfd + SMALL;
        // Under the controls.
        let y = top.max(HANDLE[1]) + SMALL;
        // A phone's middle is as high as the display.
        let bottom = if phone { h } else { top + mh };
        let middle = [x, y, w - 2.0 * x, bottom - y];
        let emotes: Vec<_> = crate::interaction::EMOTES
            .iter()
            .flat_map(|(_, l)| l.iter().copied())
            .collect();
        match (phone, foot) {
            (true, false) => {
                let cut = (middle[3] * 0.46).round();
                grid(&own(&LAMPS), 2, [x, y, middle[2], cut]);
                let below = [x, y + cut + GAP, middle[2], middle[3] - cut - GAP];
                grid(&own(&SHIP[..8]), 2, below);
            }
            (false, false) => grid(&own(&LAMPS), 2, middle),
            (_, true) => grid(&taps(&crate::interaction::CHARACTER), 2, middle),
        }
        if !phone {
            let lines = [0.0, 1.0].map(|n| [0.0, top + mh + SMALL + n * (row + SMALL), w, row]);
            let kinds = if foot {
                taps(&emotes[..emotes.len().min(16)])
            } else {
                // No emergency action without the player's wish.
                own(&SHIP[..SHIP.len() - EMERGENCIES])
            };
            let half = kinds.len().div_ceil(2);
            for (kinds, line) in kinds.chunks(half).zip(lines) {
                grid(kinds, kinds.len(), line);
            }
        }
        c
    }

    pub(crate) fn push(&mut self, kind: &str, page: &str, rect: [f32; 4]) -> u32 {
        let title = if kind == PANEL { PANEL_TITLE } else { "" };
        let id = self.insert(Element {
            kind: kind.into(),
            page: page.into(),
            title: title.into(),
            rect: fit(kind, rect, self.size),
            ..Default::default()
        });
        self.settle(id);
        self.claim(id);
        id
    }

    /// Puts it in front with a number of its own, a panel in front of the panels.
    fn insert(&mut self, mut e: Element) -> u32 {
        let id = self.elements.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        e.id = id;
        let at = match e.kind == PANEL {
            true => self.elements.iter().take_while(|o| o.kind == PANEL).count(),
            false => self.elements.len(),
        };
        self.elements.insert(at, e);
        id
    }

    /// What lies on panel `id` and goes with it, in order.
    pub fn carried(&self, id: u32) -> Vec<u32> {
        let mut with = std::collections::HashSet::from([id]);
        // Panels on panels: until none is added.
        while self
            .elements
            .iter()
            .any(|e| with.contains(&e.on) && with.insert(e.id))
        {}
        let all = self.elements.iter().map(|e| e.id);
        all.filter(|e| *e != id && with.contains(e)).collect()
    }

    /// The height of the name of panel `p`, which is not scaled; 0 if something lies over it.
    fn head(&self, p: &Element) -> f32 {
        let under = |e: &Element| e.on != p.id || e.slot()[1] >= p.rect[1] + PANEL_HEAD - 0.5;
        if !p.shown_title().is_empty() && self.elements.iter().all(under) {
            PANEL_HEAD
        } else {
            0.0
        }
    }

    /// The least size of element `id`: a panel with a group on it gets no smaller than lets all of
    /// that keep its own least size.
    fn least(&self, id: u32) -> [f32; 2] {
        let Some(p) = self.get(id) else {
            return [40.0, 40.0];
        };
        let of = |kind: &str| sizes(kind).map_or([40.0, 40.0], |s| s.0);
        let mut least = of(&p.kind);
        if p.group {
            let head = [0.0, self.head(p)];
            let on = self.carried(id);
            for e in self.elements.iter().filter(|e| on.contains(&e.id)) {
                let own = of(&e.kind);
                for i in 0..2 {
                    let k = (own[i] / e.slot()[i + 2]).min(1.0);
                    least[i] = least[i].max(head[i] + (p.rect[i + 2] - head[i]) * k);
                }
            }
        }
        least
    }

    /// `r` as element `id` may have it.
    fn fitted(&self, id: u32, r: [f32; 4]) -> [f32; 4] {
        let kind = self.get(id).map_or("", |e| &e.kind);
        let least = self.least(id);
        let [x, y, w, h] = r;
        fit(kind, [x, y, w.max(least[0]), h.max(least[1])], self.size)
    }

    /// Where what lies on panel `id` goes when the panel is put at `to`: along with it when it is
    /// moved, scaled with it when it is sized and they are a group. An MFD is [squared] in there.
    pub fn along(&self, id: u32, to: [f32; 4]) -> Vec<(u32, [f32; 4])> {
        let Some(p) = self.get(id) else {
            return Vec::new();
        };
        let old = p.rect;
        let sized = (2..4).any(|k| (old[k] - to[k]).abs() >= 0.01);
        if sized && !p.group {
            return Vec::new();
        }
        let head = [0.0, if sized { self.head(p) } else { 0.0 }];
        let k = [0, 1].map(|i| {
            if sized {
                (to[i + 2] - head[i]) / (old[i + 2] - head[i])
            } else {
                1.0
            }
        });
        let on = self.carried(id);
        let on = self.elements.iter().filter(|e| on.contains(&e.id));
        on.map(|e| {
            let mut r = e.slot();
            for i in 0..2 {
                r[i] += to[i] - old[i] + (r[i] - old[i] - head[i]) * (k[i] - 1.0);
                r[i + 2] *= k[i];
            }
            (e.id, r)
        })
        .collect()
    }

    /// Element `id` belongs to the smallest panel it lies on as a whole; of two alike to the one
    /// it was on.
    fn settle(&mut self, id: u32) {
        let Some(i) = self.elements.iter().position(|e| e.id == id) else {
            return;
        };
        let e = &self.elements[i];
        let area = |e: &Element| e.rect[2] * e.rect[3];
        // There are no panels on panels.
        let under = |p: &&Element| e.kind != PANEL && p.kind == PANEL && within(e.rect, p.rect);
        // From the front: the first of several as small.
        let on = self.elements.iter().rev().filter(under).min_by(|a, b| {
            let by = area(a).total_cmp(&area(b));
            by.then((a.id != e.on).cmp(&(b.id != e.on)))
        });
        self.elements[i].on = on.map_or(0, |p| p.id);
    }

    /// Panel `id`, new, sized or put somewhere: it takes what lies on it and is on no other
    /// panel, and leaves what does not.
    fn claim(&mut self, id: u32) {
        let Some(p) = self.get(id).filter(|p| p.kind == PANEL).cloned() else {
            return;
        };
        let mut left = Vec::new();
        for e in self.elements.iter_mut().filter(|e| e.kind != PANEL) {
            let inside = within(e.rect, p.rect);
            // What is scaled with its panel stays on it.
            if e.on == id && !inside && !p.group {
                left.push(e.id);
            } else if e.on == 0 && inside {
                e.on = id;
            }
        }
        for e in left {
            self.settle(e);
        }
    }

    /// Panels under the rest, each followed by the panels on it.
    fn arrange(&mut self) {
        let old = std::mem::take(&mut self.elements);
        let (panels, rest): (Vec<_>, Vec<_>) = old.into_iter().partition(|e| e.kind == PANEL);
        let mut next: Vec<u32> = vec![0];
        while let Some(on) = next.pop() {
            self.elements
                .extend(panels.iter().find(|p| p.id == on).cloned());
            let there = panels.iter().rev().filter(|p| p.on == on);
            next.extend(there.map(|p| p.id));
        }
        self.elements.extend(rest);
    }

    pub fn get(&self, id: u32) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    /// As loaded: kinds there are not (any more) go, places and numbers are made good.
    pub fn normalize(&mut self) {
        let size = self
            .size
            .map(|v| if v.is_finite() { v } else { 0.0 })
            .map(|v| v.clamp(SIDES.0, SIDES.1));
        self.size = size;
        self.elements.retain(|e| sizes(&e.kind).is_some());
        self.repair();
    }

    /// Numbers and places are made good.
    fn repair(&mut self) {
        let size = self.size;
        // 0 stands for none.
        let mut seen = std::collections::HashSet::from([0]);
        let mut next = self.elements.iter().map(|e| e.id).max().unwrap_or(0);
        for e in &mut self.elements {
            if !seen.insert(e.id) {
                next = next.saturating_add(1);
                e.id = next;
                seen.insert(next);
            }
            e.rect = fit(&e.kind, e.rect, size);
        }
        // Only panels that are there, and none on itself by way of others.
        let on: std::collections::HashMap<u32, u32> = self
            .elements
            .iter()
            .filter(|e| e.kind == PANEL)
            .map(|e| (e.id, e.on))
            .collect();
        for e in &mut self.elements {
            let mut up = e.on;
            let mut steps = 0;
            while up != 0 && steps <= on.len() {
                match on.get(&up) {
                    Some(next) => up = *next,
                    None => break,
                }
                steps += 1;
            }
            if up != 0 {
                e.on = 0;
            }
        }
        self.arrange();
    }

    /// Another size, and all that is on it with it; an MFD stays square in the middle of its
    /// place.
    pub fn scale_to(&mut self, to: [f32; 2]) {
        let k = [0, 1].map(|i| to[i] / self.size[i]);
        self.size = to;
        for e in &mut self.elements {
            let [x, y, w, h] = e.rect;
            e.rect = [x * k[0], y * k[1], w * k[0], h * k[1]];
            if e.kind == MFD {
                e.rect = squared(e.rect);
            }
            e.slot = Slot::default();
        }
    }

    /// Element `id`, a panel with what lies on it, to be put on this or another canvas.
    pub fn clip(&self, id: u32) -> Option<Vec<Element>> {
        let p = self.get(id)?;
        let on = self.carried(id);
        let rest = self.elements.iter().filter(|e| on.contains(&e.id));
        Some(std::iter::once(p).chain(rest).cloned().collect())
    }

    /// Puts what was copied here, smaller when there is no room for it, a little off one of its
    /// kind in the same place; its number.
    fn paste(&mut self, clip: &[Element]) -> Option<u32> {
        let p = clip.first()?;
        let [x, y, w, h] = p.rect;
        let k = (self.size[0] / w).min(self.size[1] / h).min(1.0);
        let at = self.beside(&p.kind, [x, y, w * k, h * k]);
        let mut panel = 0;
        for e in clip {
            let mut e = e.clone();
            let [ex, ey, ew, eh] = e.rect;
            let r = [at[0] + (ex - x) * k, at[1] + (ey - y) * k, ew * k, eh * k];
            // As it will be when the file is read again.
            e.put(fit(&e.kind, r, self.size));
            e.on = panel;
            let id = self.insert(e);
            if panel == 0 {
                panel = id;
            }
        }
        // A single one may lie on a panel here.
        self.settle(panel);
        Some(panel)
    }

    /// The place for `r` on the canvas, a little off where one of its kind is already.
    fn beside(&self, kind: &str, [x, y, w, h]: [f32; 4]) -> [f32; 2] {
        let room = [self.size[0] - w, self.size[1] - h].map(|v| v.max(0.0));
        let on = |d: f32| [(x + d).clamp(0.0, room[0]), (y + d).clamp(0.0, room[1])];
        let free = |at: &[f32; 2]| {
            let there = |e: &Element| (0..2).all(|i| (e.rect[i] - at[i]).abs() < 1.0);
            !self.elements.iter().any(|e| e.kind == kind && there(e))
        };
        // Down to the right, and where the canvas ends, up to the left.
        let steps = (0..50).chain((-50..0).rev());
        let mut places = steps.map(|n| on(n as f32 * 2.0 * GAP));
        places.find(free).unwrap_or(on(0.0))
    }

    /// Where a new element of this kind goes with its middle at `at`, snapped.
    pub fn dropped(&self, kind: &str, at: [f32; 2]) -> [f32; 4] {
        let [w, h] = sizes(kind).map_or([100.0, 100.0], |s| s.1);
        let r = fit(kind, [at[0] - w / 2.0, at[1] - h / 2.0, w, h], self.size);
        self.moved(kind, None, r, Hold::default())
    }

    /// The first free place for a new element, else a little off the last one.
    fn room(&self, kind: &str) -> [f32; 4] {
        let [w, h] = sizes(kind).map_or([100.0, 100.0], |s| s.1);
        let [_, _, w, h] = fit(kind, [0.0, 0.0, w, h], self.size);
        let hits = |x: f32, y: f32| {
            self.elements.iter().any(|e| {
                let [a, b, c, d] = e.rect;
                // On a panel there is room, but not over its name.
                let head = if e.shown_title().is_empty() {
                    0.0
                } else {
                    PANEL_HEAD
                };
                let free = [a, b + head, c, d - head];
                if e.kind == PANEL && kind != PANEL && within([x, y, w, h], free) {
                    return false;
                }
                x < a + c && a < x + w && y < b + d && b < y + h
            })
        };
        let steps = |to: f32| {
            (0..)
                .map(|i| GAP + i as f32 * 2.0 * GAP)
                .take_while(move |v| *v <= to)
        };
        for x in steps(self.size[0] - w) {
            for y in steps(self.size[1] - h) {
                if !hits(x, y) {
                    return [x, y, w, h];
                }
            }
        }
        let n = (self.elements.len() % 8) as f32;
        fit(kind, [GAP + n * 30.0, GAP + n * 30.0, w, h], self.size)
    }

    /// Where the others are, without what goes with it.
    fn others(&self, but: Option<u32>) -> Vec<[f32; 4]> {
        let with = but.map(|id| self.carried(id)).unwrap_or_default();
        let other = |e: &&Element| Some(e.id) != but && !with.contains(&e.id);
        let others = self.elements.iter().filter(other);
        others.map(|e| e.rect).collect()
    }

    /// What element `id` (`None`: a new one) lines up with at `r`; `sizing`: only by the edges
    /// pulled.
    pub fn guides(&self, id: Option<u32>, r: [f32; 4], sizing: bool) -> Vec<Guide> {
        guides::of(&r, &self.others(id), self.size, sizing)
    }

    /// Element `id` (`None`: a new one) moved to `r`: snapped, or to whole points.
    pub fn moved(&self, kind: &str, id: Option<u32>, r: [f32; 4], hold: Hold) -> [f32; 4] {
        let [mut x, mut y, w, h] = r;
        if hold.snap {
            let others = self.others(id);
            x += guides::moved(&r, &others, self.size[0], 0);
            y += guides::moved(&[x, y, w, h], &others, self.size[1], 1);
        } else {
            (x, y) = (x.round(), y.round());
        }
        fit(kind, [x, y, w, h], self.size)
    }

    /// Element `id` with its lower right corner pulled so that it is `r`: snapped, its upper left
    /// corner stays. It keeps its shape (an MFD always).
    pub fn sized(&self, kind: &str, id: u32, r: [f32; 4], hold: Hold) -> [f32; 4] {
        let [x, y, w, h] = r;
        let old = self.get(id).map_or(r, |e| e.rect);
        let others = self.others(Some(id));
        // Only along the way it was pulled.
        let along = |k: usize| {
            if (r[k + 2] - old[k + 2]).abs() < 0.01 {
                0.0
            } else if hold.snap {
                guides::pulled(&r, &others, self.size[k], k)
            } else {
                r[k + 2].round() - r[k + 2]
            }
        };
        if hold.free && kind != MFD {
            let (w, h) = (w + along(0), h + along(1));
            let (right, bottom) = (self.size[0] - x, self.size[1] - y);
            return self.fitted(id, [x, y, w.min(right), h.min(bottom)]);
        }
        // The way that was pulled further leads.
        let (by_w, by_h) = (w / old[2], h / old[3]);
        let k = if (by_w - 1.0).abs() >= (by_h - 1.0).abs() {
            (w + along(0)) / old[2]
        } else {
            (h + along(1)) / old[3]
        };
        self.scaled(id, old, k)
    }

    /// Element `id` at `r`, `k` times as large, as far as its least size and the canvas let it, its upper
    /// left corner where it was.
    pub fn scaled(&self, id: u32, r: [f32; 4], k: f32) -> [f32; 4] {
        let [x, y, w, h] = r;
        let least = self.least(id);
        let from = (least[0] / w).max(least[1] / h);
        let to = ((self.size[0] - x) / w).min((self.size[1] - y) / h);
        let k = k.max(from).min(to.max(0.0));
        self.fitted(id, [x, y, w * k, h * k])
    }

    pub fn apply(&mut self, edit: Edit) {
        let size = self.size;
        match edit {
            Edit::Add(kind, at) => {
                if sizes(&kind).is_some() {
                    let r = at.map_or_else(|| self.room(&kind), |at| self.dropped(&kind, at));
                    self.push(&kind, "", r);
                }
            }
            Edit::Drop(id, r) => {
                let old = self.get(id).cloned();
                self.apply(Edit::Place(id, r));
                let sized = old.zip(self.get(id)).is_some_and(|(old, new)| {
                    (2..4).any(|k| (old.rect[k] - new.rect[k]).abs() >= 0.01)
                });
                if !(sized && self.get(id).is_some_and(|e| e.group)) {
                    self.claim(id);
                }
            }
            Edit::Place(id, r) => {
                let Some(i) = self.elements.iter().position(|e| e.id == id) else {
                    return;
                };
                let old = self.elements[i].rect;
                let new = self.fitted(id, r);
                let moved = (2..4).all(|k| (old[k] - new[k]).abs() < 0.01);
                for (id, r) in self.along(id, new) {
                    if let Some(e) = self.elements.iter_mut().find(|e| e.id == id) {
                        e.put(r);
                        if e.kind == MFD {
                            e.rect = squared(r);
                            e.slot = Slot(Some(r));
                        }
                    }
                }
                self.elements[i].put(new);
                self.settle(id);
                // A group would scale what it was only pulled over.
                if !moved && !self.elements[i].group {
                    self.claim(id);
                }
            }
            Edit::Title(id, title) => {
                if let Some(e) = self.elements.iter_mut().find(|e| e.id == id) {
                    e.title = title;
                }
            }
            Edit::HideTitle(id, hide) => {
                if let Some(e) = self.elements.iter_mut().find(|e| e.id == id) {
                    e.hide_title = hide;
                }
            }
            Edit::Group(id, group) => {
                if let Some(e) = self.elements.iter_mut().find(|e| e.id == id) {
                    e.group = group;
                }
            }
            Edit::Page(id, p) => {
                if let Some(e) = self.elements.iter_mut().find(|e| e.id == id) {
                    e.page = page_id(p).into();
                }
            }
            Edit::FootPage(id, p) => {
                if let Some(e) = self.elements.iter_mut().find(|e| e.id == id) {
                    e.foot_page = page_id(p).into();
                }
            }
            Edit::Copy(id) => {
                let with = self.carried(id);
                let Some(mut e) = self.get(id).cloned() else {
                    return;
                };
                let [x, y, w, h] = e.rect;
                let d = 2.0 * GAP;
                e.put(fit(&e.kind, [x + d, y + d, w, h], size));
                let (dx, dy) = (e.rect[0] - x, e.rect[1] - y);
                let copy = self.insert(e);
                // Each on the copy of its own panel: panels come first.
                let mut copies = std::collections::HashMap::from([(id, copy)]);
                for id in with {
                    if let Some(mut e) = self.get(id).cloned() {
                        let [x, y, w, h] = e.rect;
                        e.put([x + dx, y + dy, w, h]);
                        e.on = copies.get(&e.on).copied().unwrap_or(copy);
                        copies.insert(id, self.insert(e));
                    }
                }
                self.settle(copy);
            }
            Edit::Front(id) => {
                if let Some(i) = self.elements.iter().position(|e| e.id == id) {
                    let e = self.elements.remove(i);
                    self.elements.push(e);
                }
            }
            Edit::Remove(id) => {
                let on = self.get(id).map_or(0, |e| e.on);
                self.elements.retain(|e| e.id != id);
                let mut left = Vec::new();
                for e in self.elements.iter_mut().filter(|e| e.on == id) {
                    e.on = on;
                    left.push(e.id);
                }
                // Perhaps on another one.
                for e in left {
                    self.settle(e);
                }
            }
            Edit::Paste(clip) => {
                self.paste(&clip);
            }
        }
        self.arrange();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(c: &Canvas) {
        for e in &c.elements {
            let [x, y, w, h] = e.rect;
            assert!(x >= 0.0 && y >= 0.0, "{e:?}");
            assert!(
                x + w <= c.size[0] + 0.01 && y + h <= c.size[1] + 0.01,
                "{e:?}"
            );
            if e.kind == MFD {
                assert!((h / w - 1.0 - MFD_BAR).abs() < 1e-3, "square: {e:?}");
            }
        }
    }

    fn apart(c: &Canvas) {
        for (i, a) in c.elements.iter().enumerate() {
            for b in &c.elements[i + 1..] {
                let ([ax, ay, aw, ah], [bx, by, bw, bh]) = (a.rect, b.rect);
                let hit = ax + 0.01 < bx + bw
                    && bx + 0.01 < ax + aw
                    && ay + 0.01 < by + bh
                    && by + 0.01 < ay + ah;
                assert!(!hit, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn the_wide_template_fills_wide_displays() {
        for size in [
            [2608.0, 720.0],
            [1920.0, 480.0],
            [2560.0, 720.0],
            [3440.0, 1440.0],
        ] {
            let c = Canvas::wide(size);
            assert_eq!(c.elements.iter().filter(|e| e.kind == MFD).count(), 3);
            inside(&c);
            apart(&c);
            let mut n = c.clone();
            n.normalize();
            assert_eq!(n, c, "already normal");
        }
        assert_eq!(Canvas::wide([3440.0, 1440.0]).elements.len(), 8);
        // Any display: all on it, none over another.
        for w in (300..4000).step_by(37) {
            for h in (300..2200).step_by(41) {
                let c = Canvas::wide([w as f32, h as f32]);
                inside(&c);
                apart(&c);
            }
        }
        for size in [[1920.0, 1080.0], [1366.0, 768.0], [320.0, 1480.0]] {
            apart(&Canvas::wide(size));
        }
    }

    #[test]
    fn the_built_in_screens_fit() {
        for id in BUILT_IN {
            let c = Canvas::built_in(id).unwrap();
            let mut same = c.clone();
            same.normalize();
            assert_eq!(same, c, "{id}: nothing to repair");
            inside(&c);
            let on: Vec<u32> = c.elements.iter().flat_map(|e| c.carried(e.id)).collect();
            let (panels, rest): (Vec<_>, Vec<_>) =
                c.elements.iter().cloned().partition(|e| e.kind == PANEL);
            // None over another, and each panel has its own.
            for elements in [&panels, &rest] {
                apart(&Canvas {
                    size: c.size,
                    elements: elements.clone(),
                });
            }
            let mut once = on.clone();
            once.dedup();
            assert_eq!(once, on);
            assert!(!panels.is_empty() && on.len() >= 14, "{id}");
            for e in rest.iter().filter(|e| !on.contains(&e.id)) {
                for p in &panels {
                    let [a, b] = [e.rect, p.rect];
                    let hit = (0..2).all(|k| a[k] < b[k] + b[k + 2] && b[k] < a[k] + a[k + 2]);
                    assert!(!hit, "{id}: {e:?}");
                }
            }
            assert!(!c.elements.iter().any(|e| is_emergency(&e.kind)));
        }
        let mfds = Canvas::built_in("mfds").unwrap();
        assert!([1, 2].iter().all(|i| mfds.get(*i).unwrap().kind == MFD));
    }

    #[test]
    fn a_panel_takes_along_what_lies_on_it() {
        let mut c = Canvas::new([1000.0, 700.0]);
        c.apply(Edit::Add("ship.gear".into(), None));
        c.apply(Edit::Add("ship.power".into(), None));
        c.apply(Edit::Add(PANEL.into(), None));
        let ids = |c: &Canvas| c.elements.iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(&c), [3, 1, 2], "under the others");
        c.apply(Edit::Place(3, [100.0, 100.0, 300.0, 200.0]));
        c.apply(Edit::Place(1, [120.0, 140.0, 160.0, 80.0]));
        // Half beside it: not on it.
        c.apply(Edit::Place(2, [350.0, 140.0, 160.0, 80.0]));
        assert_eq!(c.carried(3), [1]);
        assert!(c.carried(1).is_empty());
        let at = |c: &Canvas, id| c.get(id).unwrap().rect;
        c.apply(Edit::Place(3, [200.0, 150.0, 300.0, 200.0]));
        assert_eq!(at(&c, 1), [220.0, 190.0, 160.0, 80.0]);
        assert_eq!(at(&c, 2), [350.0, 140.0, 160.0, 80.0]);
        // At the edge both stop.
        c.apply(Edit::Place(2, [0.0, 600.0, 160.0, 80.0]));
        c.apply(Edit::Place(3, [5000.0, 150.0, 300.0, 200.0]));
        assert_eq!(at(&c, 1)[0] - at(&c, 3)[0], 20.0);
        inside(&c);
        // Sized, they stay.
        let before = at(&c, 1);
        let [x, y, ..] = at(&c, 3);
        c.apply(Edit::Place(3, [x, y, 290.0, 190.0]));
        assert_eq!(at(&c, 1), before);
        // A copy has copies of them.
        c.apply(Edit::Title(3, "DOORS".into()));
        c.apply(Edit::HideTitle(3, true));
        let panel = c.get(3).unwrap();
        assert_eq!((panel.title.as_str(), panel.shown_title()), ("DOORS", ""));
        c.apply(Edit::HideTitle(3, false));
        assert_eq!(c.get(3).unwrap().shown_title(), "DOORS");
        c.apply(Edit::Copy(3));
        assert_eq!(ids(&c), [3, 4, 1, 2, 5]);
        assert_eq!(c.get(4).unwrap().title, "DOORS");
        assert!(c.carried(4).contains(&5));
        c.apply(Edit::Front(3));
        assert_eq!(ids(&c), [4, 3, 1, 2, 5]);
        c.apply(Edit::Remove(3));
        assert!(c.get(1).is_some());
        // A new one goes on a panel that has room.
        let mut c = Canvas::new([440.0, 300.0]);
        c.apply(Edit::Add(PANEL.into(), None));
        c.apply(Edit::Add("ship.gear".into(), None));
        assert_eq!(c.carried(1), [2]);
    }

    #[test]
    fn an_element_belongs_to_one_panel() {
        let at = |c: &Canvas, id| c.get(id).unwrap().rect;
        // The copy of a panel lies over what is on the first one, and leaves it there.
        let mut c = Canvas::built_in("mfds").unwrap();
        let panel = c.elements.iter().find(|e| e.kind == PANEL).unwrap().id;
        let first = c.carried(panel);
        assert_eq!(first.len(), 16);
        c.apply(Edit::Copy(panel));
        let copy = c.elements.iter().rfind(|e| e.kind == PANEL).unwrap().id;
        assert!(copy != panel && c.carried(copy).len() == 16);
        let before: Vec<_> = first.iter().map(|id| at(&c, *id)).collect();
        let [x, y, w, h] = at(&c, copy);
        c.apply(Edit::Drop(copy, [x, y - 300.0, w, h]));
        let after: Vec<_> = first.iter().map(|id| at(&c, *id)).collect();
        assert_eq!(before, after);
        assert_eq!(c.carried(panel), first);

        // With the keys it goes past a button; put over it, it takes it.
        let mut c = Canvas::new([1000.0, 700.0]);
        c.apply(Edit::Add("ship.gear".into(), None));
        c.apply(Edit::Add(PANEL.into(), None));
        c.apply(Edit::Place(1, [500.0, 300.0, 160.0, 80.0]));
        c.apply(Edit::Place(2, [0.0, 200.0, 420.0, 240.0]));
        for x in 0..50 {
            c.apply(Edit::Place(2, [x as f32 * 10.0, 200.0, 420.0, 240.0]));
        }
        assert_eq!(at(&c, 1), [500.0, 300.0, 160.0, 80.0]);
        c.apply(Edit::Drop(2, [400.0, 200.0, 420.0, 240.0]));
        assert_eq!(c.carried(2), [1]);
    }

    #[test]
    fn a_panel_lies_on_no_panel() {
        let mut c = Canvas::new([1000.0, 700.0]);
        c.apply(Edit::Add(PANEL.into(), None));
        c.apply(Edit::Place(1, [50.0, 50.0, 200.0, 150.0]));
        c.apply(Edit::Add("ship.gear".into(), None));
        c.apply(Edit::Drop(2, [60.0, 90.0, 160.0, 80.0]));
        c.apply(Edit::Add(PANEL.into(), None));
        c.apply(Edit::Drop(3, [10.0, 10.0, 600.0, 500.0]));
        assert_eq!((c.carried(1), c.carried(3)), (vec![2], vec![]));
        // Without the small one the button is on the large one.
        c.apply(Edit::Remove(1));
        assert_eq!(c.carried(3), [2]);
        // Saved wrongly: a panel on itself, one that is gone.
        c.elements[0].on = c.elements[0].id;
        c.elements.last_mut().unwrap().on = 77;
        let n = c.elements.len();
        c.normalize();
        assert!(c.elements.len() == n && c.elements[0].on == 0);
        assert_eq!(c.elements.last().unwrap().on, 0);
    }

    #[test]
    fn a_panel_goes_to_another_canvas() {
        let mut c = Canvas::new([1000.0, 700.0]);
        c.push(PANEL, "", [100.0, 100.0, 800.0, 400.0]);
        c.push("ship.gear", "", [200.0, 200.0, 160.0, 80.0]);
        let clip = c.clip(1).unwrap();
        assert_eq!(c.clip(2).unwrap().len(), 1);
        assert!(c.clip(3).is_none());
        // It fits: as it was.
        let mut to = Canvas::new([2000.0, 900.0]);
        to.push("ship.power", "", [0.0, 0.0, 160.0, 80.0]);
        to.apply(Edit::Paste(clip.clone()));
        assert_eq!(to.get(2).unwrap().rect, [100.0, 100.0, 800.0, 400.0]);
        assert_eq!(to.carried(2), [3]);
        // Too large: to scale, what is on it too.
        let mut to = Canvas::new([400.0, 400.0]);
        to.apply(Edit::Paste(clip));
        assert_eq!(to.get(1).unwrap().rect, [0.0, 100.0, 400.0, 200.0]);
        assert_eq!(to.get(2).unwrap().rect, [50.0, 150.0, 80.0, 40.0]);
    }

    #[test]
    fn what_is_copied_is_put_beside_itself() {
        let mut c = Canvas::new([1000.0, 700.0]);
        c.push(PANEL, "", [100.0, 100.0, 400.0, 300.0]);
        c.push("ship.gear", "", [150.0, 150.0, 160.0, 80.0]);
        let d = 2.0 * GAP;
        let panel = c.clip(1).unwrap();
        c.apply(Edit::Paste(panel.clone()));
        c.apply(Edit::Paste(panel));
        for (id, n) in [(3, 1.0), (5, 2.0)] {
            let at = 100.0 + n * d;
            assert_eq!(c.get(id).unwrap().rect, [at, at, 400.0, 300.0]);
            assert_eq!(c.carried(id), [id + 1]);
        }
        // One element: it belongs to the panel it comes to lie on.
        let mut c = Canvas::new([1000.0, 700.0]);
        c.push(PANEL, "", [500.0, 300.0, 500.0, 400.0]);
        c.push("ship.gear", "", [840.0, 620.0, 160.0, 80.0]);
        let gear = c.clip(2).unwrap();
        c.apply(Edit::Paste(gear));
        // In the corner there is no room further down.
        let r = [840.0 - d, 620.0 - d, 160.0, 80.0];
        assert_eq!((c.get(3).unwrap().rect, c.get(3).unwrap().on), (r, 1));
    }

    #[test]
    fn a_group_is_scaled_with_its_panel() {
        let mut c = Canvas::new([2000.0, 1500.0]);
        c.push(PANEL, "", [100.0, 100.0, 400.0, 332.0]);
        c.push("ship.gear", "", [120.0, 152.0, 160.0, 80.0]);
        c.push(MFD, "", [290.0, 140.0, 200.0, 0.0]);
        let first = c.clone();
        // No group: only the panel.
        c.apply(Edit::Drop(1, [100.0, 100.0, 800.0, 632.0]));
        assert_eq!(c.get(2), first.get(2));
        let mut c = first.clone();
        c.apply(Edit::Group(1, true));
        // Twice as large under the name, which stays as high as it is.
        c.apply(Edit::Drop(1, [100.0, 100.0, 800.0, 632.0]));
        assert_eq!(c.get(2).unwrap().rect, [140.0, 172.0, 320.0, 160.0]);
        assert!((c.get(3).unwrap().rect[2] - 400.0).abs() < 0.01);
        inside(&c);
        assert_eq!(c.carried(1), [2, 3]);
        // And back.
        c.apply(Edit::Drop(1, [100.0, 100.0, 400.0, 332.0]));
        for id in [2, 3] {
            let [a, b] = [&c, &first].map(|c| c.get(id).unwrap().rect);
            assert!((0..4).all(|i| (a[i] - b[i]).abs() < 0.01), "{a:?} {b:?}");
        }
        // No smaller than what is on it can be: the MFD is as small as it gets.
        c.apply(Edit::Drop(1, [100.0, 100.0, 90.0, 60.0]));
        let r = c.get(1).unwrap().rect;
        assert!((r[2] - 400.0).abs() < 0.1 && (r[3] - 332.0).abs() < 0.1);
        let r = c.scaled(1, r, 0.5);
        assert!((r[2] - 400.0).abs() < 0.1, "{r:?}");
        // Moved, it takes them along as they are.
        let gear = c.get(2).unwrap().rect;
        c.apply(Edit::Drop(1, [150.0, 100.0, r[2], r[3]]));
        assert!((c.get(2).unwrap().rect[0] - gear[0] - 50.0).abs() < 0.01);
    }

    #[test]
    fn an_mfd_in_a_group_gets_its_size_back() {
        let mut c = Canvas::new([2000.0, 1500.0]);
        c.push(PANEL, "", [100.0, 100.0, 800.0, 632.0]);
        c.push(MFD, "", [120.0, 150.0, 400.0, 0.0]);
        c.apply(Edit::Group(1, true));
        let first = c.clone();
        for _ in 0..5 {
            // By one side, then larger in its own shape, with the name as high as ever.
            for [w, h] in [[1600.0, 632.0], [1000.0, 790.0], [800.0, 632.0]] {
                c.apply(Edit::Drop(1, [100.0, 100.0, w, h]));
                inside(&c);
            }
        }
        let [a, b] = [&c, &first].map(|c| c.get(2).unwrap().rect);
        assert!((0..4).all(|i| (a[i] - b[i]).abs() < 0.1), "{a:?} {b:?}");
        // Put somewhere by itself, that is its place.
        c.apply(Edit::Drop(1, [100.0, 100.0, 1600.0, 632.0]));
        c.apply(Edit::Drop(2, [200.0, 150.0, 300.0, 0.0]));
        assert_eq!(c.get(2).unwrap().slot(), c.get(2).unwrap().rect);
    }

    #[test]
    fn a_group_leaves_alone_what_it_is_pulled_over() {
        let mut c = Canvas::new([2000.0, 1000.0]);
        c.push(PANEL, "", [100.0, 100.0, 400.0, 300.0]);
        c.push("ship.gear", "", [520.0, 200.0, 160.0, 80.0]);
        c.apply(Edit::Group(1, true));
        for w in [700.0, 400.0] {
            c.apply(Edit::Drop(1, [100.0, 100.0, w, 300.0]));
            let e = c.get(2).unwrap();
            assert_eq!((e.rect, e.on), ([520.0, 200.0, 160.0, 80.0], 0));
        }
        // Put over it, it takes it.
        c.apply(Edit::Drop(1, [400.0, 100.0, 400.0, 300.0]));
        assert_eq!(c.carried(1), [2]);
    }

    #[test]
    fn what_is_pasted_keeps_its_least_size() {
        let mut from = Canvas::new([2000.0, 700.0]);
        from.push("chart.fps", "", [0.0, 0.0, 1200.0, 60.0]);
        let mut c = Canvas::new([400.0, 400.0]);
        c.apply(Edit::Paste(from.clip(1).unwrap()));
        let mut read = c.clone();
        read.normalize();
        assert_eq!(read, c);
        assert_eq!(c.get(1).unwrap().rect, [0.0, 0.0, 400.0, 60.0]);
    }

    #[test]
    fn the_elements_change_with_the_size() {
        let mut c = Canvas::built_in("mfds").unwrap();
        let first = c.clone();
        c.scale_to([2400.0, 900.0]);
        inside(&c);
        let gear = |c: &Canvas| {
            let e = c.elements.iter().find(|e| e.kind == "ship.gear");
            e.unwrap().rect
        };
        let ([x, y, w, h], r) = (gear(&first), gear(&c));
        assert_eq!(r, [x * 2.0, y, w * 2.0, h]);
    }

    #[test]
    fn without_their_panel_they_lie_on_the_one_under_them() {
        let mut c = Canvas::new([1000.0, 700.0]);
        for (kind, r) in [
            (PANEL, [100.0, 100.0, 500.0, 300.0]),
            ("ship.gear", [150.0, 150.0, 160.0, 80.0]),
            (PANEL, [120.0, 120.0, 600.0, 300.0]),
        ] {
            c.push(kind, "", r);
        }
        assert_eq!((c.carried(1), c.carried(3)), (vec![2], vec![]));
        c.apply(Edit::Remove(1));
        assert_eq!(c.carried(3), [2]);
    }

    #[test]
    fn a_panel_without_a_number_gets_one() {
        let mut c: Canvas =
            toml::from_str("size = [1000.0, 700.0]\n[[elements]]\nkind = \"panel\"\n").unwrap();
        c.normalize();
        assert_eq!((c.elements.len(), c.elements[0].id), (1, 1));
    }

    #[test]
    fn an_mfd_stays_square_however_it_is_pulled() {
        let mut c = Canvas::new([2608.0, 720.0]);
        c.apply(Edit::Add(MFD.into(), None));
        let id = c.elements[0].id;
        for (w, h) in [(900.0, 100.0), (100.0, 650.0), (5000.0, 5000.0), (1.0, 1.0)] {
            let [x, y, ..] = c.elements[0].rect;
            let r = c.sized(MFD, id, [x, y, w, h], Hold::default());
            let off = (r[0] - x).abs().max((r[1] - y).abs());
            assert!(off < 0.01, "the corner stays: {r:?}");
            c.apply(Edit::Place(id, r));
            inside(&c);
        }
        c.apply(Edit::Place(id, [-50.0, 4000.0, 300.0, 9000.0]));
        inside(&c);
    }

    #[test]
    fn only_the_side_that_is_pulled_snaps() {
        let mut c = Canvas::new([2608.0, 720.0]);
        c.apply(Edit::Add("ship.gear".into(), None));
        c.apply(Edit::Place(1, [100.0, 100.0, 163.0, 83.0]));
        let free = Hold {
            snap: true,
            free: true,
        };
        let r = c.sized("ship.gear", 1, [100.0, 100.0, 163.0, 83.0], free);
        assert_eq!(r, [100.0, 100.0, 163.0, 83.0]);
        let r = c.sized("ship.gear", 1, [100.0, 100.0, 204.0, 83.0], free);
        assert_eq!(r, [100.0, 100.0, 200.0, 83.0]);
        // An MFD gets smaller too when only its width is pulled.
        c.apply(Edit::Add(MFD.into(), None));
        let [x, y, w, h] = c.elements[1].rect;
        assert!(c.sized(MFD, 2, [x, y, w - 100.0, h], free)[2] < w - 90.0);
    }

    #[test]
    fn device_templates_fit() {
        for (phone, size) in [
            (true, [1281.0, 572.0]),
            (true, [1072.0, 599.0]),
            (false, [1172.0, 729.0]),
            (false, [1172.0, 877.0]),
        ] {
            for foot in [false, true] {
                let c = Canvas::device(size, phone, foot);
                let mut same = c.clone();
                same.normalize();
                assert_eq!(same, c, "nothing to repair");
                let mut all: Vec<[f32; 4]> = c.elements.iter().map(|e| e.rect).collect();
                // The controls lie over nothing.
                let [w, h] = HANDLE;
                all.push([(size[0] - w) / 2.0, 0.0, w, h]);
                for (i, a) in all.iter().enumerate() {
                    for b in &all[i + 1..] {
                        let apart = (0..2).any(|k| {
                            a[k] + a[k + 2] <= b[k] + 0.1 || b[k] + b[k + 2] <= a[k] + 0.1
                        });
                        assert!(apart, "{size:?} {foot}: {a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn an_element_keeps_its_shape_when_pulled() {
        let mut c = Canvas::new([1000.0, 700.0]);
        c.apply(Edit::Add("ship.gear".into(), None));
        c.apply(Edit::Place(1, [100.0, 100.0, 160.0, 80.0]));
        let pull = |w, h| c.sized("ship.gear", 1, [100.0, 100.0, w, h], Hold::default());
        assert_eq!(pull(243.0, 85.0), [100.0, 100.0, 240.0, 120.0]);
        assert_eq!(pull(165.0, 158.0), [100.0, 100.0, 320.0, 160.0]);
        // Not under its least size, nor over the canvas.
        for (w, h) in [(1.0, 1.0), (5000.0, 100.0), (100.0, 5000.0)] {
            let [x, y, w, h] = pull(w, h);
            assert!((w / h - 2.0).abs() < 1e-3, "{w} {h}");
            assert!(w >= 70.0 && h >= 40.0 && x + w <= 1000.01 && y + h <= 700.01);
        }
        // Without snapping to the point.
        let alone = Hold {
            snap: false,
            free: true,
        };
        let r = c.sized("ship.gear", 1, [100.0, 100.0, 203.4, 91.0], alone);
        assert_eq!(r, [100.0, 100.0, 203.0, 91.0]);
        let r = c.moved("ship.gear", Some(1), [103.3, 98.8, 160.0, 80.0], alone);
        assert_eq!(r, [103.0, 99.0, 160.0, 80.0]);
    }

    #[test]
    fn edges_snap_to_their_neighbours() {
        let mut c = Canvas::new([1000.0, 700.0]);
        c.apply(Edit::Add("ship.gear".into(), None));
        c.apply(Edit::Place(1, [103.0, 57.0, 160.0, 80.0]));
        // The usual gap beside it, and level with it.
        let r = c.moved(
            "ship.power",
            None,
            [269.0, 61.0, 160.0, 80.0],
            Hold::default(),
        );
        assert_eq!(r, [273.0, 57.0, 160.0, 80.0]);
        // Far from all: the grid.
        let r = c.moved(
            "ship.power",
            None,
            [514.0, 404.0, 163.0, 83.0],
            Hold::default(),
        );
        assert_eq!(r, [510.0, 400.0, 163.0, 83.0]);
        // Never to itself.
        let r = c.moved(
            "ship.gear",
            Some(1),
            [106.0, 284.0, 160.0, 80.0],
            Hold::default(),
        );
        assert_eq!([r[0], r[1]], [110.0, 280.0]);
    }

    #[test]
    fn elements_can_be_there_twice() {
        let mut c = Canvas::new([2608.0, 720.0]);
        for _ in 0..4 {
            c.apply(Edit::Add(MFD.into(), None));
        }
        c.apply(Edit::Add("tap.emote_wave".into(), Some([2500.0, 700.0])));
        c.apply(Edit::Add("nonsense".into(), None));
        assert_eq!(c.elements.len(), 5);
        apart(&c);
        inside(&c);
        c.apply(Edit::Page(2, MfdPage::Weapons));
        assert_eq!(c.get(2).unwrap().foot_page(), None);
        c.apply(Edit::FootPage(2, MfdPage::Server));
        c.apply(Edit::Copy(2));
        let copy = c.elements.last().unwrap();
        assert_eq!((copy.id, copy.page()), (6, MfdPage::Weapons));
        assert_eq!(copy.foot_page(), Some(MfdPage::Server));
        c.apply(Edit::Front(1));
        assert_eq!(c.elements.last().unwrap().id, 1);
        c.apply(Edit::Remove(1));
        assert!(c.get(1).is_none());
    }

    #[test]
    fn an_mfd_as_high_as_any_canvas() {
        for h in 300..2000 {
            let size = [2600.0, h as f32];
            let r = fit(MFD, [0.0, 0.0, 5000.0, 5000.0], size);
            assert!(r[1] == 0.0 && r[3] <= size[1] + 0.01, "{h}: {r:?}");
        }
    }

    #[test]
    fn normalize_repairs() {
        let mut c = Canvas {
            size: [f32::NAN, 720.0],
            elements: vec![
                Element {
                    id: 1,
                    kind: "gone".into(),
                    ..Default::default()
                },
                Element {
                    id: 2,
                    kind: MFD.into(),
                    rect: [f32::INFINITY, 0.0, 300.0, 300.0],
                    ..Default::default()
                },
                Element {
                    id: 2,
                    kind: "tap.mobiglas".into(),
                    ..Default::default()
                },
            ],
        };
        c.normalize();
        assert_eq!(c.elements.iter().map(|e| e.id).collect::<Vec<_>>(), [2, 3]);
        inside(&c);
    }
}
