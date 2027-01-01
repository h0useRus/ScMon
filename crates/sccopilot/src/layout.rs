//! The user's screens: which blocks (cards) sit where. A screen is columns of rows of blocks;
//! blocks move between screens, hide in a tray, and screens open in their own windows. Saved
//! in the settings; the defaults are three 4:3 panels: MFD, INTERACTION, TELEMETRY.

use scmon_model::Travel;
use serde::{Deserialize, Serialize};

use crate::canvas::{Canvas, Edit};

/// Every block: its id (saved in the settings) and the i18n key of its name.
pub const BLOCKS: &[(&str, &str)] = &[
    ("mfd-1", "block-mfd-1"),
    ("mfd-2", "block-mfd-2"),
    ("warning-lamps", "block-warning-lamps"),
    ("main-actions", "block-main-actions"),
    ("session-info", "block-session-info"),
    ("live-charts", "block-live-charts"),
    ("shard-stats", "block-shard-stats"),
    ("character-actions", "block-character-actions"),
    ("emotes", "block-emotes"),
];

/// The built-in screens of earlier versions, gone with their blocks.
const RETIRED: [&str; 4] = ["character", "flight", "ship", "session"];

/// The width : height a screen keeps, if any: the built-in panels are shaped like an iPad in
/// landscape (4:3), for a tablet beside the joystick. A phone or tablet itself
/// is filled.
pub fn screen_aspect(id: &str) -> Option<f32> {
    (matches!(id, "mfds" | "telemetry" | "interaction") && !crate::MOBILE).then_some(4.0 / 3.0)
}

/// A block's share of its row's width against the others' (1.0): the warning lamps between
/// two MFDs are a narrow column.
pub fn block_weight(id: &str) -> f32 {
    match id {
        "warning-lamps" => 0.28,
        _ => 1.0,
    }
}

pub fn is_block(id: &str) -> bool {
    BLOCKS.iter().any(|(b, _)| *b == id)
}

/// The i18n key of a block's name.
pub fn block_key(id: &str) -> &'static str {
    BLOCKS
        .iter()
        .find(|(b, _)| *b == id)
        .map_or("block-unknown", |(_, k)| k)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Share of the column's height.
    pub height: f32,
    /// Side by side, equal widths.
    pub blocks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    /// Share of the screen's width.
    pub width: f32,
    pub rows: Vec<Row>,
}

/// Where a screen is shown, by the names ScMon sends; none: everywhere. The profile has them,
/// so a place of a later ScMon needs no other SC Co-Pilot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedPlaces")]
pub struct Places(Vec<Travel>);

/// As a list, or as before with a switch for each of three.
#[derive(Deserialize)]
#[serde(untagged)]
enum SavedPlaces {
    List(Vec<Travel>),
    Switches(std::collections::BTreeMap<String, bool>),
}

impl From<SavedPlaces> for Places {
    fn from(saved: SavedPlaces) -> Self {
        match saved {
            SavedPlaces::List(list) => Self::of(list, &[]),
            SavedPlaces::Switches(on) => {
                let on = |name: &str| on.get(name) != Some(&false);
                let there = |t: &Travel| match t {
                    t if *t == Travel::FOOT => on("foot"),
                    t if t.name().starts_with("ship") => on("ship"),
                    _ => on("ground"),
                };
                Self::of(
                    Travel::ALL.into_iter().filter(there).collect(),
                    &Travel::ALL,
                )
            }
        }
    }
}

/// The name of no place: a screen with only this one is shown nowhere.
const NOWHERE: &str = "nowhere";

impl Places {
    pub fn only(places: &[Travel]) -> Self {
        Self(places.to_vec())
    }

    /// All that are known are the same as everywhere.
    fn of(mut list: Vec<Travel>, known: &[Travel]) -> Self {
        let mut seen = std::collections::HashSet::new();
        list.retain(|t| !t.name().is_empty() && seen.insert(t.clone()));
        if !known.is_empty() && known.iter().all(|t| list.contains(t)) {
            list.clear();
        }
        Self(list)
    }

    /// Everywhere, as a screen begins.
    pub fn all(&self) -> bool {
        self.0.is_empty()
    }

    pub fn has(&self, t: &Travel) -> bool {
        self.all() || self.0.contains(t)
    }

    /// Shown nowhere: the last tick was taken away.
    pub fn none(&self) -> bool {
        !self.all() && self.names().next().is_none()
    }

    /// The names it has.
    pub fn names(&self) -> impl Iterator<Item = &Travel> {
        self.0.iter().filter(|t| t.name() != NOWHERE)
    }

    /// With `t` on or off, where there are the `known`; without any it is shown nowhere.
    pub fn with(&self, t: &Travel, on: bool, known: &[Travel]) -> Self {
        let mut list = if self.all() {
            known.to_vec()
        } else {
            self.0.clone()
        };
        list.retain(|x| x != t && x.name() != NOWHERE);
        if on {
            list.push(t.clone());
        }
        if list.is_empty() {
            return Self::nowhere();
        }
        Self::of(list, known)
    }

    pub fn nowhere() -> Self {
        Self(vec![Travel::new(NOWHERE)])
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Screen {
    /// `mfds`, `telemetry`, `interaction` or `screen-N` for the user's own.
    pub id: String,
    /// The user's name for it; empty: the built-in name.
    pub name: String,
    pub columns: Vec<Column>,
    /// Shown in its own window.
    pub detached: bool,
    /// That window: x, y, width, height.
    pub window: Option<[f32; 4]>,
    /// That window above all others; `None`: as the settings' always on top.
    pub on_top: Option<bool>,
    /// The display that window fills: x, y, width, height in pixels. Points alone do not lead back
    /// to it where the displays have different scales.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<[f32; 4]>,
    /// Its window is shown when ScMon starts the app with the game, and only the windows of such
    /// screens then ([crate::presence]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub with_game: bool,
    /// The first one on the display it fills, and wherever no other one there is ticked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    /// Shown only while the player is there.
    #[serde(skip_serializing_if = "Places::all")]
    pub places: Places,
    /// Elements placed freely instead of the columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvas: Option<Canvas>,
}

/// A block shown in its own window; its place on the screen waits for it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Floating {
    pub id: String,
    /// The window: x, y, width, height.
    pub window: Option<[f32; 4]>,
    /// Above all other windows; `None`: as the settings' always on top.
    pub on_top: Option<bool>,
}

impl Screen {
    /// The i18n key of a built-in screen's name.
    pub fn builtin_key(&self) -> Option<&'static str> {
        match self.id.as_str() {
            "mfds" => Some("page-mfds"),
            "telemetry" => Some("page-telemetry"),
            "interaction" => Some("page-interaction"),
            _ => None,
        }
    }

    /// Whether its window can ever be seen: ticked somewhere, or its display's default.
    pub fn can_show(&self) -> bool {
        !self.places.none() || self.default && self.display.is_some()
    }

    pub fn is_builtin(&self) -> bool {
        self.builtin_key().is_some()
    }

    pub fn blocks(&self) -> impl Iterator<Item = &String> {
        self.columns
            .iter()
            .flat_map(|c| c.rows.iter().flat_map(|r| r.blocks.iter()))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub screens: Vec<Screen>,
    /// Blocks on no screen (the tray of the layout editor).
    pub hidden: Vec<String>,
    /// Blocks in their own windows.
    pub floating: Vec<Floating>,
    /// Made for this phone or tablet: only canvases, designed here and shown there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
}

/// The phone or tablet a layout is for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    /// As ScMon knows it; empty for none in particular.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub phone: bool,
    /// The room on it.
    pub size: [f32; 2],
}

/// Every block of the panels.
fn all_blocks() -> Vec<String> {
    let screens = Layout::default().screens;
    screens.iter().flat_map(|s| s.blocks().cloned()).collect()
}

fn row(height: f32, blocks: &[&str]) -> Row {
    Row {
        height,
        blocks: blocks.iter().map(|b| b.to_string()).collect(),
    }
}

fn col(width: f32, rows: Vec<Row>) -> Column {
    Column { width, rows }
}

fn screen(id: &str, columns: Vec<Column>) -> Screen {
    Screen {
        id: id.into(),
        columns,
        ..Default::default()
    }
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            screens: vec![
                screen(
                    "mfds",
                    vec![
                        // The lamps between the MFDs, the buttons along the bottom.
                        col(
                            1.0,
                            vec![
                                row(0.78, &["mfd-1", "warning-lamps", "mfd-2"]),
                                row(0.22, &["main-actions"]),
                            ],
                        ),
                    ],
                ),
                screen(
                    "interaction",
                    vec![col(
                        1.0,
                        vec![row(0.17, &["character-actions"]), row(0.83, &["emotes"])],
                    )],
                ),
                screen(
                    "telemetry",
                    vec![col(
                        1.0,
                        vec![
                            row(0.125, &["session-info"]),
                            row(0.41, &["live-charts"]),
                            row(0.465, &["shard-stats"]),
                        ],
                    )],
                ),
            ],
            hidden: Vec::new(),
            floating: Vec::new(),
            device: None,
        }
    }
}

/// Where a dragged block goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// Trade places with this block.
    Swap(String),
    /// Into this block's row, before or after it.
    Beside(String, bool),
    /// A new row above or below this block's row.
    Around(String, bool),
    /// A new row at the bottom of a column (screen, column).
    Column(usize, usize),
    /// Somewhere on a screen: a new row in its column with the fewest rows.
    Screen(usize),
    /// A new column at the right of a screen.
    NewColumn(usize),
    /// A new screen of the user's, with this block alone.
    NewScreen,
    /// Off every screen, into the tray.
    Tray,
}

/// A change made in the layout editor.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Move(String, Target),
    /// Column `c` of screen `s`: change its width share by `d` (taken from the next column).
    ResizeColumn(usize, usize, f32),
    /// Row `r` of column `c` of screen `s`: change its height share by `d` (from the next row).
    ResizeRow(usize, usize, usize, f32),
    AddColumn(usize),
    /// Removes an empty column.
    RemoveColumn(usize, usize),
    /// A new screen of the user's, with three empty columns.
    AddScreen(String),
    /// Removes a screen of the user's; its blocks go to the tray.
    RemoveScreen(usize),
    Rename(usize, String),
    Detach(usize, bool),
    /// A block in its own window, or back in its place.
    Float(String, bool),
    /// Screen `s`'s own window above all others.
    ScreenOnTop(usize, bool),
    /// A block's own window above all others.
    BlockOnTop(String, bool),
    /// A new canvas of the user's.
    /// The screen it is made beside: it goes to that one's display, for what is free there.
    AddCanvas(String, Canvas, Option<usize>),
    /// The phone or tablet the layout is for: all its canvases get its size.
    Device(Device),
    /// A change on canvas `s`.
    Canvas(usize, Edit),
    /// Screen `s` in its own window that fills a display, above all others: its place in points
    /// and in pixels.
    Fill(usize, [f32; 4], [f32; 4]),
    /// Screen `s`'s window moved or resized by hand: it no longer fills a display.
    Free(usize),
    /// The screen's window is one of those shown when the app starts with the game, or not.
    WithGame(usize, bool),
    /// The screen is the default one of the display it fills, instead of another.
    Default(usize),
    /// Shows a screen at a place or not, of the places known; on a display that others fill too
    /// the tick goes over from them.
    Show(usize, Travel, bool, Vec<Travel>),
}

/// Where a block is: screen, column, row, position in the row.
type Place = (usize, usize, usize, usize);

impl Layout {
    /// Drops unknown blocks and duplicates, puts blocks missing everywhere (new in this version)
    /// where the default layout has them (or in the tray), gives every screen a column.
    pub fn normalize(&mut self) {
        // Two of the same name cannot be told apart in the editor.
        for i in 1..self.screens.len() {
            let name = self.screens[i].name.clone();
            if !name.is_empty() && self.screens[..i].iter().any(|s| s.name == name) {
                self.screens[i].name = self.free_name(&name);
            }
        }
        if self.device.is_some() {
            return self.normalize_device();
        }
        // The classic screens of earlier versions are gone (their blocks with them).
        self.screens.retain(|s| !RETIRED.contains(&s.id.as_str()));
        // Built-in screens new in this version, when none of their blocks is placed yet.
        for d in Layout::default().screens {
            let placed = |b: &String| self.find(b).is_some() || self.hidden.contains(b);
            if !self.screens.iter().any(|s| s.id == d.id) && !d.blocks().any(placed) {
                self.screens.push(d);
            }
        }
        // The MFD screen as first released (two MFDs alone) takes the lamps between them and
        // the buttons under them.
        let first = [
            col(0.5, vec![row(1.0, &["mfd-1"])]),
            col(0.5, vec![row(1.0, &["mfd-2"])]),
        ];
        let fresh = self.find("warning-lamps").is_none()
            && self.find("main-actions").is_none()
            && !self
                .hidden
                .iter()
                .any(|b| b == "warning-lamps" || b == "main-actions");
        if fresh
            && let Some(s) = self.screens.iter_mut().find(|s| s.id == "mfds")
            && s.columns == first
            && let Some(d) = Layout::default()
                .screens
                .into_iter()
                .find(|s| s.id == "mfds")
        {
            s.columns = d.columns;
        }
        let mut seen = std::collections::HashSet::new();
        for s in &mut self.screens {
            for c in &mut s.columns {
                for r in &mut c.rows {
                    r.blocks.retain(|b| is_block(b) && seen.insert(b.clone()));
                }
                c.rows.retain(|r| !r.blocks.is_empty());
                c.width = sane(c.width);
                for r in &mut c.rows {
                    r.height = sane(r.height);
                }
            }
            if s.columns.is_empty() {
                s.columns.push(col(1.0, Vec::new()));
            }
            if let Some(c) = &mut s.canvas {
                c.normalize();
            }
        }
        self.hidden
            .retain(|b| is_block(b) && seen.insert(b.clone()));
        // Blocks new in this version: where the default layout has them when that screen and
        // column still exist, else in the tray.
        let default = Layout::default();
        for (b, _) in BLOCKS {
            if seen.insert(b.to_string()) {
                let spot = default.find(b).and_then(|(si, ci, ri, _)| {
                    let id = &default.screens[si].id;
                    let s = self.screens.iter().position(|s| &s.id == id)?;
                    (ci < self.screens[s].columns.len()).then_some((s, ci, ri, si))
                });
                match spot {
                    Some((s, c, r, ds)) => {
                        let dcol = &default.screens[ds].columns[c];
                        insert_row(&mut self.screens[s].columns[c].rows, r, b, dcol);
                    }
                    None => self.hidden.push(b.to_string()),
                }
            }
        }
        if self.screens.is_empty() {
            *self = Layout::default();
        }
        // Saved by an earlier version: TELEMETRY came before INTERACTION (the editor cannot
        // reorder screens, so this is never the user's own order).
        let at = |id: &str| self.screens.iter().position(|s| s.id == id);
        if let (Some(t), Some(i)) = (at("telemetry"), at("interaction"))
            && t < i
        {
            self.screens.swap(t, i);
        }
        // Only blocks on a screen float, each once.
        let mut once = std::collections::HashSet::new();
        let floating = std::mem::take(&mut self.floating);
        self.floating = floating
            .into_iter()
            .filter(|f| self.find(&f.id).is_some() && once.insert(f.id.clone()))
            .collect();
        self.one_default();
    }

    /// The default layout; the user's canvases stay, they hold none of its blocks.
    /// Only canvases, none in a window of its own; the panels' blocks wait, so that they do not
    /// come back by themselves.
    fn normalize_device(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.screens
            .retain(|s| s.canvas.is_some() && !s.id.is_empty() && seen.insert(s.id.clone()));
        for s in &mut self.screens {
            s.detached = false;
            s.columns = vec![col(1.0, Vec::new())];
            if let Some(c) = &mut s.canvas {
                c.normalize();
            }
        }
        if self.screens.is_empty() {
            let device = self.device.take().unwrap_or_default();
            *self = Self::for_device(device);
            return;
        }
        self.floating.clear();
        self.hidden = all_blocks();
    }

    /// The first layout for a phone or tablet: one screen for the seat, one on foot.
    pub fn for_device(device: Device) -> Self {
        let canvas = |id: &str, name: &str, foot: bool| Screen {
            id: id.into(),
            name: name.into(),
            columns: vec![col(1.0, Vec::new())],
            places: if foot {
                Places::only(&Travel::FREE)
            } else {
                Places::only(&Travel::AT_CONTROLS)
            },
            canvas: Some(Canvas::device(device.size, device.phone, foot)),
            ..Default::default()
        };
        Self {
            screens: vec![
                canvas("screen-1", "Ship", false),
                canvas("screen-2", "On foot", true),
            ],
            hidden: all_blocks(),
            floating: Vec::new(),
            device: Some(device),
        }
    }

    pub fn reset(&mut self) {
        if let Some(device) = self.device.take() {
            *self = Self::for_device(device);
            return;
        }
        let mut old = std::mem::take(self).screens;
        old.retain(|s| s.canvas.is_some());
        self.screens.append(&mut old);
    }

    pub fn floating(&self, id: &str) -> bool {
        self.floating.iter().any(|f| f.id == id)
    }

    pub fn find(&self, id: &str) -> Option<Place> {
        for (si, s) in self.screens.iter().enumerate() {
            for (ci, c) in s.columns.iter().enumerate() {
                for (ri, r) in c.rows.iter().enumerate() {
                    if let Some(pi) = r.blocks.iter().position(|b| b == id) {
                        return Some((si, ci, ri, pi));
                    }
                }
            }
        }
        None
    }

    /// Takes a block off its screen (or out of the tray); an emptied row goes away.
    fn take(&mut self, id: &str) {
        if let Some((s, c, r, p)) = self.find(id) {
            let rows = &mut self.screens[s].columns[c].rows;
            rows[r].blocks.remove(p);
            if rows[r].blocks.is_empty() {
                rows.remove(r);
            }
        }
        self.hidden.retain(|b| b != id);
    }

    fn new_row_height(rows: &[Row]) -> f32 {
        if rows.is_empty() {
            1.0
        } else {
            rows.iter().map(|r| r.height).sum::<f32>() / rows.len() as f32
        }
    }

    /// Which screens are to be seen where the player is (`None`: not known, all). The main
    /// window is never left empty: with none of its screens for that place it has all of them.
    /// The default screen of a display counts where its window is open.
    pub fn seen(&self, travel: Option<&Travel>) -> Vec<bool> {
        let fits = |s: &Screen| travel.is_none_or(|t| s.places.has(t));
        let any = self.screens.iter().any(|s| !s.detached && fits(s));
        self.screens
            .iter()
            .zip(self.windows(travel, None))
            .map(|(s, open)| fits(s) || open || !s.detached && !any)
            .collect()
    }

    /// Which screens in windows of their own are open. A display that a window fills shows one of
    /// its screens: the one `edited`, else one made for the place before one for everywhere.
    pub fn windows(&self, travel: Option<&Travel>, edited: Option<usize>) -> Vec<bool> {
        self.windows_of(travel, edited.as_slice(), |_| true)
    }

    /// The same of some of them, as if the others were not there; `first` come before all others.
    pub fn windows_of(
        &self,
        travel: Option<&Travel>,
        first: &[usize],
        counts: impl Fn(&Screen) -> bool,
    ) -> Vec<bool> {
        self.pick(travel, first, counts, true)
    }

    /// `default`: whether the default one of a display steps in: before anything is known of the
    /// player, and where none is ticked.
    fn pick(
        &self,
        travel: Option<&Travel>,
        edited: &[usize],
        counts: impl Fn(&Screen) -> bool,
        default: bool,
    ) -> Vec<bool> {
        let rank = |si: usize| {
            let s = &self.screens[si];
            let there = travel.is_none_or(|t| s.places.has(t));
            let default = default && s.default && s.display.is_some();
            match edited.contains(&si) {
                _ if !s.detached || !counts(s) => None,
                true => Some(0),
                false if default && travel.is_none() => Some(1),
                false if there => Some(if s.places.all() { 3 } else { 2 }),
                false => default.then_some(4),
            }
        };
        let ranks: Vec<Option<u8>> = (0..self.screens.len()).map(rank).collect();
        let first = |si: usize| {
            let same = |o: &usize| self.same_display(si, *o) && ranks[*o].is_some();
            let best = (0..ranks.len()).filter(same).min_by_key(|o| ranks[*o]);
            best.is_none_or(|b| b == si)
        };
        (0..ranks.len())
            .map(|si| ranks[si].is_some() && first(si))
            .collect()
    }

    /// Every display that windows fill has one default screen, always: the first that is marked,
    /// else one for everywhere, else the first.
    fn one_default(&mut self) {
        let default = |s: usize| {
            let on = || (0..self.screens.len()).filter(|o| self.same_display(s, *o));
            let one = on()
                .find(|o| self.screens[*o].default)
                .or_else(|| on().find(|o| self.screens[*o].places.all()))
                .or_else(|| on().next());
            self.screens[s].detached && self.screens[s].display.is_some() && one == Some(s)
        };
        let chosen: Vec<bool> = (0..self.screens.len()).map(default).collect();
        for (s, on) in self.screens.iter_mut().zip(chosen) {
            s.default = on;
        }
    }

    /// Whether both fill the same display (or are the same screen).
    pub(crate) fn same_display(&self, a: usize, b: usize) -> bool {
        let (x, y) = (&self.screens[a], &self.screens[b]);
        a == b || x.detached && y.detached && x.display.is_some() && x.display == y.display
    }

    /// Whether screen `si` is to be seen at `travel` by its ticks.
    pub fn shown_at(&self, si: usize, travel: &Travel) -> bool {
        match self.screens[si].detached {
            true => self.pick(Some(travel), &[], |_| true, false)[si],
            false => self.screens[si].places.has(travel),
        }
    }

    /// The others on the display of screen `s` are not shown at `places` any more.
    fn take_place(&mut self, s: usize, places: &[Travel], known: &[Travel]) {
        for o in 0..self.screens.len() {
            if o == s || !self.same_display(s, o) {
                continue;
            }
            for t in places {
                self.screens[o].places = self.screens[o].places.with(t, false, known);
            }
        }
    }

    /// Screen `s` was put somewhere by the player. Shown nowhere until then, it gets the events
    /// that are free there, else all of them; on a display that it fills the others give way.
    fn settle(&mut self, s: usize) {
        if s >= self.screens.len() {
            return;
        }
        let all = Travel::ALL;
        if self.screens[s].places.none() {
            let others = |o: &usize| *o != s && self.same_display(s, *o);
            let others: Vec<usize> = (0..self.screens.len()).filter(others).collect();
            let free = |t: &Travel| !others.iter().any(|o| self.screens[*o].places.has(t));
            let free: Vec<Travel> = all.iter().filter(|t| free(t)).cloned().collect();
            // None free is an empty list: everywhere.
            self.screens[s].places = Places::of(free, &all);
        }
        let own = &self.screens[s].places;
        let own: Vec<Travel> = all.iter().filter(|t| own.has(t)).cloned().collect();
        self.take_place(s, &own, &all);
    }

    /// `name`, or with a number when a screen has it.
    fn free_name(&self, name: &str) -> String {
        let taken = |n: &String| self.screens.iter().any(|s| s.name == *n);
        std::iter::once(name.to_string())
            .chain((2..).map(|i| format!("{name} {i}")))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// The screen the main window turns to when the player comes to `travel`: the one last used
    /// there, else the first made for it. With none made for it: it stays (`now`) if it is one for
    /// everywhere, else the first of those, the default; `None`, the last one stays, without any.
    pub fn turn_to(&self, travel: &Travel, last: Option<&str>, now: usize) -> Option<usize> {
        // Nobody chose places: nothing turns by itself.
        if self.screens.iter().all(|s| s.detached || s.places.all()) {
            return Some(now);
        }
        let ok = |s: &Screen| !s.detached && s.places.has(travel);
        let first = |f: &dyn Fn(&Screen) -> bool| self.screens.iter().position(|s| ok(s) && f(s));
        first(&|s| last == Some(s.id.as_str()))
            .or_else(|| first(&|s| !s.places.all()))
            .or_else(|| self.screens.get(now).is_some_and(ok).then_some(now))
            .or_else(|| first(&|_| true))
    }

    /// Applies an editor change; returns whether anything changed.
    pub fn apply(&mut self, op: Op) -> bool {
        let before = self.clone();
        match op {
            Op::Move(id, target) => self.move_block(&id, target),
            Op::ResizeColumn(s, c, d) => {
                if let Some(cols) = self.screens.get_mut(s).map(|s| &mut s.columns)
                    && c + 1 < cols.len()
                {
                    let total = cols[c].width + cols[c + 1].width;
                    let min = total * 0.08;
                    let w = (cols[c].width + d).clamp(min, total - min);
                    cols[c].width = w;
                    cols[c + 1].width = total - w;
                }
            }
            Op::ResizeRow(s, c, r, d) => {
                if let Some(rows) = self
                    .screens
                    .get_mut(s)
                    .and_then(|s| s.columns.get_mut(c))
                    .map(|c| &mut c.rows)
                    && r + 1 < rows.len()
                {
                    let total = rows[r].height + rows[r + 1].height;
                    let min = total * 0.08;
                    let h = (rows[r].height + d).clamp(min, total - min);
                    rows[r].height = h;
                    rows[r + 1].height = total - h;
                }
            }
            Op::AddColumn(s) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    let w = sc.columns.iter().map(|c| c.width).sum::<f32>()
                        / sc.columns.len().max(1) as f32;
                    sc.columns.push(col(sane(w), Vec::new()));
                }
            }
            Op::RemoveColumn(s, c) => {
                if let Some(sc) = self.screens.get_mut(s)
                    && sc.columns.len() > 1
                    && sc.columns.get(c).is_some_and(|c| c.rows.is_empty())
                {
                    sc.columns.remove(c);
                }
            }
            Op::AddScreen(name) => {
                let columns = vec![
                    col(1.0, Vec::new()),
                    col(1.0, Vec::new()),
                    col(1.0, Vec::new()),
                ];
                self.add_screen(name, columns);
            }
            Op::RemoveScreen(s) => {
                // A phone's layout has nothing else to show.
                let last = self.device.is_some() && self.screens.len() == 1;
                if !last && self.screens.get(s).is_some_and(|s| !s.is_builtin()) {
                    let gone = self.screens.remove(s);
                    self.hidden.extend(gone.blocks().cloned());
                }
            }
            Op::Rename(s, name) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    sc.name = name.trim().to_string();
                }
            }
            Op::Detach(s, on) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    sc.detached = on;
                }
                self.settle(s);
            }
            Op::Float(id, on) => {
                if !on {
                    self.floating.retain(|f| f.id != id);
                } else if self.find(&id).is_some() && !self.floating(&id) {
                    self.floating.push(Floating {
                        id,
                        ..Default::default()
                    });
                }
            }
            Op::ScreenOnTop(s, on) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    sc.on_top = Some(on);
                    // With its title bar it does not fill it any more.
                    sc.display = sc.display.filter(|_| on);
                }
                self.settle(s);
            }
            Op::BlockOnTop(id, on) => {
                if let Some(f) = self.floating.iter_mut().find(|f| f.id == id) {
                    f.on_top = Some(on);
                }
            }
            Op::AddCanvas(name, canvas, beside) => {
                let mut new = Screen {
                    name: self.free_name(&name),
                    canvas: Some(canvas),
                    ..Default::default()
                };
                let beside = beside.and_then(|s| self.screens.get(s));
                if let Some(old) = beside.filter(|s| s.canvas.is_some()) {
                    if old.detached && old.display.is_some() {
                        new.detached = true;
                        (new.on_top, new.window, new.display) =
                            (old.on_top, old.window, old.display);
                        new.with_game = old.with_game;
                    }
                    let there = |s: &&Screen| {
                        // One in the main window may still have the display of before.
                        s.canvas.is_some()
                            && s.detached == new.detached
                            && (!new.detached || s.display == new.display)
                    };
                    let there: Vec<&Screen> = self.screens.iter().filter(there).collect();
                    let free = |t: &Travel| !there.iter().any(|s| s.places.has(t));
                    let free: Vec<Travel> = Travel::ALL.into_iter().filter(free).collect();
                    if !free.is_empty() {
                        new.places = Places::of(free, &Travel::ALL);
                    } else if new.detached {
                        new.places = Places::nowhere();
                    }
                }
                self.add_screen(String::new(), vec![col(1.0, Vec::new())]);
                if let Some(s) = self.screens.last_mut() {
                    (new.id, new.columns) =
                        (std::mem::take(&mut s.id), std::mem::take(&mut s.columns));
                    *s = new;
                }
            }
            Op::Device(device) => {
                for c in self.screens.iter_mut().filter_map(|s| s.canvas.as_mut()) {
                    c.apply(Edit::Size(device.size));
                }
                self.device = Some(device);
            }
            Op::Canvas(s, edit) => {
                if let Some(c) = self.screens.get_mut(s).and_then(|s| s.canvas.as_mut()) {
                    c.apply(edit);
                }
            }
            Op::Show(s, travel, on, known) => {
                if s < self.screens.len() {
                    // From what is to be seen there, not from what another one hides.
                    let named = self.screens[s].places.names().cloned();
                    let mut list: Vec<Travel> = known.iter().cloned().chain(named).collect();
                    list.retain(|t| self.shown_at(s, t));
                    let now = match list.is_empty() {
                        true => Places::nowhere(),
                        false => Places::of(list, &known),
                    };
                    self.screens[s].places = now.with(&travel, on, &known);
                    if on {
                        self.take_place(s, &[travel], &known);
                    }
                }
            }
            Op::WithGame(s, on) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    sc.with_game = on;
                }
            }
            Op::Default(s) => {
                for o in 0..self.screens.len() {
                    if self.same_display(s, o) {
                        self.screens[o].default = o == s;
                    }
                }
            }
            Op::Free(s) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    sc.display = None;
                }
                self.settle(s);
            }
            Op::Fill(s, at, pixels) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    sc.detached = true;
                    sc.on_top = Some(true);
                    sc.window = Some(at);
                    sc.display = Some(pixels);
                }
                // What was shown there gives way to it, but the default one stays that.
                let other = |o: usize| o != s && self.same_display(o, s) && self.screens[o].default;
                if (0..self.screens.len()).any(other) {
                    self.screens[s].default = false;
                }
                self.settle(s);
            }
        }
        self.one_default();
        // A block that left every screen (its screen removed, swapped out to the tray) stops
        // floating.
        let placed: Vec<bool> = self
            .floating
            .iter()
            .map(|f| self.find(&f.id).is_some())
            .collect();
        let mut placed = placed.into_iter();
        self.floating.retain(|_| placed.next().unwrap_or(false));
        *self != before
    }

    /// A new screen of the user's (`screen-N`, the first N free) at the end.
    fn add_screen(&mut self, name: String, columns: Vec<Column>) {
        let n = (1..)
            .find(|n| !self.screens.iter().any(|s| s.id == format!("screen-{n}")))
            .unwrap_or(1);
        self.screens.push(Screen {
            id: format!("screen-{n}"),
            name,
            columns,
            ..Default::default()
        });
    }

    fn move_block(&mut self, id: &str, target: Target) {
        if !is_block(id) {
            return;
        }
        match target {
            Target::Swap(other) => {
                if other == id {
                    return;
                }
                match (self.find(id), self.find(&other)) {
                    (Some(a), Some(b)) => {
                        self.screens[a.0].columns[a.1].rows[a.2].blocks[a.3] = other.clone();
                        self.screens[b.0].columns[b.1].rows[b.2].blocks[b.3] = id.to_string();
                    }
                    // From the tray: the other block goes to the tray.
                    (None, Some(b)) => {
                        self.hidden.retain(|h| h != id);
                        self.screens[b.0].columns[b.1].rows[b.2].blocks[b.3] = id.to_string();
                        self.hidden.push(other);
                    }
                    _ => {}
                }
            }
            Target::Beside(other, after) => {
                if other == id {
                    return;
                }
                self.take(id);
                if let Some((s, c, r, p)) = self.find(&other) {
                    let at = if after { p + 1 } else { p };
                    self.screens[s].columns[c].rows[r]
                        .blocks
                        .insert(at, id.to_string());
                } else {
                    self.hidden.push(id.to_string());
                }
            }
            Target::Around(other, below) => {
                if other == id {
                    return;
                }
                self.take(id);
                if let Some((s, c, r, _)) = self.find(&other) {
                    let rows = &mut self.screens[s].columns[c].rows;
                    let h = Self::new_row_height(rows);
                    let at = if below { r + 1 } else { r };
                    rows.insert(at, row(h, &[id]));
                } else {
                    self.hidden.push(id.to_string());
                }
            }
            Target::Column(s, c) => {
                if self
                    .screens
                    .get(s)
                    .and_then(|sc| sc.columns.get(c))
                    .is_none()
                {
                    return;
                }
                self.take(id);
                let rows = &mut self.screens[s].columns[c].rows;
                let h = Self::new_row_height(rows);
                rows.push(row(h, &[id]));
            }
            Target::Screen(s) => {
                // A canvas takes its elements from its own list.
                let Some(c) = self.screens.get(s).and_then(|sc| {
                    if sc.canvas.is_some() {
                        return None;
                    }
                    sc.columns
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, c)| c.rows.len())
                        .map(|(i, _)| i)
                }) else {
                    return;
                };
                if self.find(id).is_some_and(|p| p.0 == s) {
                    return; // already on that screen
                }
                self.move_block(id, Target::Column(s, c));
            }
            Target::NewColumn(s) => {
                let Some(sc) = self.screens.get(s) else {
                    return;
                };
                let w = sc.columns.iter().map(|c| c.width).sum::<f32>()
                    / sc.columns.len().max(1) as f32;
                self.take(id);
                self.screens[s]
                    .columns
                    .push(col(sane(w), vec![row(1.0, &[id])]));
            }
            Target::NewScreen => {
                self.take(id);
                self.add_screen(String::new(), vec![col(1.0, vec![row(1.0, &[id])])]);
            }
            Target::Tray => {
                self.take(id);
                self.hidden.push(id.to_string());
                self.floating.retain(|f| f.id != id);
            }
        }
    }
}

/// Puts block `b`, new in this version, at row `at` of the user's column `rows` with the share
/// of the column the default layout `dcol` gives it, taken first from the rows that have more
/// than their default share (the room the default made for it), so the others keep their size.
fn insert_row(rows: &mut Vec<Row>, at: usize, b: &str, dcol: &Column) {
    let total = rows.iter().map(|r| r.height).sum::<f32>();
    let dtotal = dcol.rows.iter().map(|r| r.height).sum::<f32>().max(1e-3);
    let dshare = |id: &str| {
        dcol.rows
            .iter()
            .find(|r| r.blocks.iter().any(|x| x == id))
            .map(|r| r.height / dtotal)
    };
    if rows.is_empty() || total <= 1e-3 {
        rows.insert(at.min(rows.len()), row(1.0, &[b]));
        return;
    }
    let want = dshare(b).unwrap_or(1.0 / (rows.len() + 1) as f32) * total;
    let excess: Vec<f32> = rows
        .iter()
        .map(|r| {
            r.blocks
                .first()
                .and_then(|id| dshare(id))
                .map_or(0.0, |d| (r.height - d * total).max(0.0))
        })
        .collect();
    let spare: f32 = excess.iter().sum();
    if spare > 1e-4 {
        let take = want.min(spare);
        for (r, e) in rows.iter_mut().zip(&excess) {
            r.height = sane(r.height - e / spare * take);
        }
    }
    rows.insert(at.min(rows.len()), row(want.max(0.05), &[b]));
}

fn sane(v: f32) -> f32 {
    if v.is_finite() && v > 0.001 { v } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interaction_comes_before_telemetry_in_old_layouts_too() {
        let ids = |l: &Layout| l.screens.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        let mut l = Layout::default();
        assert_eq!(ids(&l), ["mfds", "interaction", "telemetry"]);
        l.screens.swap(1, 2);
        l.screens[1].detached = true;
        l.normalize();
        assert_eq!(ids(&l), ["mfds", "interaction", "telemetry"]);
        assert!(l.screens[2].detached, "each keeps its own state");
    }

    fn all_blocks(l: &Layout) -> Vec<String> {
        let mut v: Vec<String> = l.screens.iter().flat_map(|s| s.blocks().cloned()).collect();
        v.extend(l.hidden.iter().cloned());
        v.sort();
        v
    }

    fn every_block_once(l: &Layout) {
        let mut want: Vec<String> = BLOCKS.iter().map(|(b, _)| b.to_string()).collect();
        want.sort();
        assert_eq!(all_blocks(l), want);
    }

    #[test]
    fn default_has_every_block_once() {
        let mut l = Layout::default();
        every_block_once(&l);
        let before = l.clone();
        l.normalize();
        assert_eq!(l, before, "the default is already normal");
    }

    #[test]
    fn normalize_repairs() {
        let mut l = Layout::default();
        l.screens[0].columns[0].rows[0]
            .blocks
            .push("nonsense".into());
        l.screens[1].columns[0].rows[0].blocks.push("mfd-1".into()); // duplicate
        l.take("emotes"); // missing everywhere
        l.hidden.clear();
        l.normalize();
        every_block_once(&l);
        assert_eq!(l.find("emotes").unwrap().0, 1, "back on its default screen");
        assert_eq!(l.find("mfd-1").unwrap().0, 0, "the first copy stays");
    }

    #[test]
    fn screens_by_place() {
        let off = |l: &mut Layout, s: usize, t: Travel| {
            l.apply(Op::Show(s, t, false, Travel::ALL.to_vec()))
        };
        let mut l = Layout::default();
        // Nobody chose anything: all to be seen, nothing turns, nothing saved.
        assert!(l.seen(Some(&Travel::FOOT)).iter().all(|s| *s));
        assert_eq!(
            l.turn_to(&Travel::SHIP_PILOT, Some("telemetry"), 1),
            Some(1)
        );
        assert!(!toml::to_string(&l).unwrap().contains("places"));
        // Screen 0 only for a pilot, a new one only on foot.
        for t in &Travel::ALL {
            let last = *t == Travel::SHIP_PILOT;
            assert!(last || off(&mut l, 0, t.clone()));
        }
        l.apply(Op::AddScreen("Foot".into()));
        let foot = l.screens.len() - 1;
        for t in Travel::ALL.into_iter().skip(1) {
            off(&mut l, foot, t);
        }
        let id = l.screens[foot].id.clone();
        let seen = l.seen(Some(&Travel::FOOT));
        assert!(!seen[0] && seen[1] && seen[foot]);
        assert!(l.seen(None).iter().all(|s| *s));
        // To the one made for it, or the one last used there; else it stays if it can.
        assert_eq!(l.turn_to(&Travel::FOOT, None, 0), Some(foot));
        assert_eq!(l.turn_to(&Travel::SHIP_PILOT, None, foot), Some(0));
        let last = Some(l.screens[1].id.as_str());
        assert_eq!(l.turn_to(&Travel::SHIP_PILOT, last, foot), Some(1));
        assert_eq!(l.turn_to(&Travel::VEHICLE_DRIVER, Some(&id), 2), Some(2));
        assert_eq!(l.turn_to(&Travel::VEHICLE_DRIVER, None, 0), Some(1));
        // It is saved.
        let text = toml::to_string(&l).unwrap();
        assert_eq!(toml::from_str::<Layout>(&text).unwrap(), l);
        // Only that one left in the main window: shown everywhere, its own windows not.
        l.screens.truncate(2);
        l.screens[1].places = Places::default().with(&Travel::FOOT, false, &Travel::ALL);
        l.screens[1].detached = true;
        assert_eq!(l.seen(Some(&Travel::FOOT)), [true, false]);
        assert_eq!(l.seen(Some(&Travel::VEHICLE_DRIVER)), [true, true]);
    }

    #[test]
    fn a_display_shows_one_canvas_at_a_time() {
        let mut l = Layout::default();
        let at = [0.0, 1440.0, 2608.0, 720.0];
        let canvas = || Canvas::new([2608.0, 720.0]);
        let all = Travel::ALL.to_vec();
        let open = |l: &Layout, t: &Travel| l.windows(Some(t), None);
        l.apply(Op::AddCanvas("Wide".into(), canvas(), None));
        let a = l.screens.len() - 1;
        l.apply(Op::Fill(a, at, at));
        // A second one goes to the same display; all is taken there, so it waits for a tick.
        l.apply(Op::AddCanvas("Wide".into(), canvas(), Some(a)));
        let b = a + 1;
        assert_eq!(l.screens[b].name, "Wide 2");
        // As two were made before.
        l.screens[b].name = "Wide".into();
        l.normalize();
        assert_eq!(l.screens[b].name, "Wide 2");
        assert!(l.screens[b].detached && l.screens[b].display == Some(at));
        assert!(
            Travel::ALL
                .iter()
                .all(|t| l.shown_at(a, t) && !l.shown_at(b, t))
        );
        // The tick goes over from the other one.
        l.apply(Op::Show(b, Travel::FOOT, true, all.clone()));
        assert!(l.shown_at(b, &Travel::FOOT) && !l.shown_at(a, &Travel::FOOT));
        assert!(l.shown_at(a, &Travel::SHIP_PILOT) && !l.shown_at(b, &Travel::SHIP_PILOT));
        // The one that is edited is there wherever the player is, and the other is not.
        assert!(l.windows(Some(&Travel::FOOT), Some(a))[a]);
        assert!(!l.windows(Some(&Travel::FOOT), Some(a))[b]);
        assert_eq!(l.windows(None, None)[a..], [true, false]);
        // What is free there is for the next one.
        l.apply(Op::Show(a, Travel::SHIP_CREW, false, all.clone()));
        l.apply(Op::AddCanvas("Wide".into(), canvas(), Some(b)));
        let c = b + 1;
        let there: Vec<&Travel> = l.screens[c].places.names().collect();
        assert_eq!(there, [&Travel::SHIP_CREW]);
        // One for everywhere waits behind those made for a place, as saved by hand or before.
        l.screens[a].places = Places::default();
        assert!(open(&l, &Travel::FOOT)[b] && !open(&l, &Travel::FOOT)[a]);
        assert!(open(&l, &Travel::VEHICLE_DRIVER)[a]);
        // Put there: the others give way.
        l.apply(Op::Fill(a, at, at));
        assert!(Travel::ALL.iter().all(|t| l.shown_at(a, t)));
        assert_eq!(l.screens[b].places, Places::nowhere());
        assert_eq!(l.screens[b].places.names().count(), 0);
        // Without any tick it is saved so, and gets one again.
        let back: Layout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        l.apply(Op::Show(b, Travel::FOOT, true, all));
        assert_eq!(l.screens[b].places, Places::only(&[Travel::FOOT]));
    }

    #[test]
    fn a_canvas_put_somewhere_is_shown_there() {
        let (one, two) = ([0.0, 0.0, 1920.0, 720.0], [0.0, 720.0, 1920.0, 720.0]);
        let canvas = || Canvas::new([1920.0, 720.0]);
        let shown = |l: &Layout, s: usize| Travel::ALL.iter().all(|t| l.shown_at(s, t));
        let mut l = Layout::default();
        l.apply(Op::AddCanvas("A".into(), canvas(), None));
        let a = l.screens.len() - 1;
        let b = a + 1;
        // Beside one in an ordinary window: for everywhere, made for no place.
        l.apply(Op::Detach(a, true));
        l.apply(Op::AddCanvas("B".into(), canvas(), Some(a)));
        assert!(l.screens[b].places.all() && !l.screens[b].detached);
        assert_eq!(l.turn_to(&Travel::SHIP_PILOT, None, 0), Some(0));
        l.screens.pop();
        // A copy on a display where all is taken waits; on another display it is shown.
        l.apply(Op::Fill(a, one, one));
        l.apply(Op::AddCanvas("B".into(), canvas(), Some(a)));
        assert!(l.screens[b].places.none());
        let waiting = l.clone();
        l.apply(Op::Fill(b, two, two));
        assert!(shown(&l, a) && shown(&l, b));
        for op in [Op::Free(b), Op::Detach(b, false), Op::ScreenOnTop(b, false)] {
            let mut l = waiting.clone();
            l.apply(op);
            assert!(shown(&l, a) && shown(&l, b));
        }
        // Back in its window on the display that another one has filled meanwhile.
        l.apply(Op::Detach(a, false));
        l.apply(Op::Fill(b, one, one));
        assert!(shown(&l, b));
        l.apply(Op::Detach(a, true));
        assert!(shown(&l, a) && l.screens[b].places.none());
    }

    #[test]
    fn a_display_has_one_default_screen() {
        let (one, two) = ([0.0, 0.0, 1920.0, 720.0], [0.0, 720.0, 1920.0, 720.0]);
        let mut l = Layout::default();
        for s in 0..3 {
            l.apply(Op::Fill(s, one, one));
        }
        let (foot, ship) = (Travel::FOOT, Travel::SHIP_PILOT);
        l.screens[0].places = Places::only(std::slice::from_ref(&foot));
        l.screens[1].places = Places::only(std::slice::from_ref(&ship));
        l.screens[2].places = Places::nowhere();
        let at = |l: &Layout, t: Option<&Travel>| l.windows(t, None);
        assert_eq!(at(&l, None), [true, false, false]);
        assert!(l.screens[0].default, "there is always one");
        l.apply(Op::Default(1));
        assert!(!l.screens[0].default && l.screens[1].default);
        // The first one, and where no other is ticked; the ticks go before it.
        assert_eq!(at(&l, None), [false, true, false]);
        assert_eq!(at(&l, Some(&foot)), [true, false, false]);
        assert_eq!(at(&l, Some(&Travel::SHIP_CREW)), [false, true, false]);
        assert!(!l.shown_at(1, &Travel::SHIP_CREW), "no tick of its own");
        // One that is ticked nowhere.
        l.apply(Op::Default(2));
        assert_eq!(at(&l, None), [false, false, true]);
        assert_eq!(at(&l, Some(&ship)), [false, true, false]);
        let back: Layout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        // Another display has its own; one that comes from there gives way.
        l.apply(Op::Fill(0, two, two));
        assert!(l.screens[0].default && l.screens[2].default);
        l.apply(Op::Fill(0, one, one));
        assert!(!l.screens[0].default && l.screens[2].default);
        // It leaves: another one takes over.
        l.apply(Op::Detach(2, false));
        assert!(l.screens[0].default && !l.screens[1].default && !l.screens[2].default);
        // It has a tab where its window is open.
        assert!(l.seen(Some(&Travel::SHIP_CREW))[0]);
        // As saved by an earlier version: without any.
        l.screens[0].default = false;
        l.normalize();
        assert!(l.screens[0].default);
    }

    #[test]
    fn places_are_names() {
        let read = |text: &str| toml::from_str::<Screen>(text).unwrap().places;
        // As saved before.
        let before = read("places = { foot = false, ship = true, ground = true }");
        assert!(!before.has(&Travel::FOOT) && before.names().count() == Travel::ALL.len() - 1);
        assert!(read("places = { foot = true }").all());
        // One that this version does not know: kept, and shown there.
        let station = Travel::new("station");
        let l = read("places = [\"station\"]");
        assert!(l.has(&station) && !l.has(&Travel::FOOT));
        let more = l.with(&Travel::FOOT, true, &Travel::ALL);
        assert!(more.has(&station) && more.has(&Travel::FOOT) && !more.has(&Travel::SHIP_PILOT));
    }

    #[test]
    fn retired_screens_go_and_the_panels_come() {
        // A layout of the classic screens only: they go, the three panels take their place.
        let mut l = Layout {
            screens: RETIRED
                .iter()
                .map(|id| screen(id, vec![col(1.0, vec![row(1.0, &["health", "journal"])])]))
                .collect(),
            hidden: vec!["fuel".into()],
            device: None,
            floating: vec![Floating {
                id: "journal".into(),
                ..Default::default()
            }],
        };
        l.normalize();
        assert_eq!(l, Layout::default());
        // Beside the user's own screens, which stay.
        let mut l = Layout::default();
        l.screens
            .insert(0, screen("ship", vec![col(1.0, vec![row(1.0, &["mfd"])])]));
        l.apply(Op::AddScreen("Mine".into()));
        l.normalize();
        let ids: Vec<&str> = l.screens.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["mfds", "interaction", "telemetry", "screen-1"]);
        every_block_once(&l);
    }

    #[test]
    fn new_builtin_screen_added() {
        // A layout saved before the TELEMETRY screen existed.
        let mut l = Layout::default();
        l.screens.retain(|s| s.id != "telemetry");
        l.normalize();
        let s = l.screens.iter().position(|s| s.id == "telemetry").unwrap();
        assert_eq!(l.find("live-charts").unwrap().0, s);
        // Not when one of its blocks was already placed (or hidden) by the user.
        let mut l = Layout::default();
        l.screens.retain(|s| s.id != "telemetry");
        l.hidden.push("live-charts".into());
        l.normalize();
        assert!(!l.screens.iter().any(|s| s.id == "telemetry"));
        every_block_once(&l);
    }

    #[test]
    fn mfd_screen_as_first_released() {
        // The two MFDs alone: the lamps between them, the buttons under.
        let mut l = Layout::default();
        l.screens[0].columns = vec![
            col(0.5, vec![row(1.0, &["mfd-1"])]),
            col(0.5, vec![row(1.0, &["mfd-2"])]),
        ];
        l.normalize();
        assert_eq!(l, Layout::default());
        // Not when the user has placed the lamps elsewhere.
        let mut l = Layout::default();
        l.screens[0].columns = vec![
            col(0.5, vec![row(1.0, &["mfd-1"])]),
            col(0.5, vec![row(1.0, &["mfd-2"])]),
        ];
        l.hidden.push("warning-lamps".into());
        l.normalize();
        assert_eq!(l.screens[0].columns.len(), 2);
        every_block_once(&l);
    }

    #[test]
    fn new_block_goes_to_its_default_place() {
        let mut l = Layout::default();
        l.take("session-info");
        l.hidden.clear();
        l.normalize();
        assert_eq!(l.find("session-info"), Some((2, 0, 0, 0)));
        every_block_once(&l);
        // The tray when that screen is gone.
        let mut l = Layout::default();
        l.take("emotes");
        l.screens.retain(|s| s.id != "interaction");
        l.hidden = vec!["character-actions".into()];
        l.normalize();
        assert!(l.hidden.contains(&"emotes".to_string()));
        every_block_once(&l);
    }

    #[test]
    fn swap_across_screens() {
        let mut l = Layout::default();
        let a = l.find("mfd-1").unwrap();
        let b = l.find("emotes").unwrap();
        assert!(l.apply(Op::Move("mfd-1".into(), Target::Swap("emotes".into()))));
        assert_eq!(l.find("emotes").unwrap(), a);
        assert_eq!(l.find("mfd-1").unwrap(), b);
        every_block_once(&l);
    }

    #[test]
    fn beside_and_around() {
        let mut l = Layout::default();
        l.apply(Op::Move(
            "session-info".into(),
            Target::Beside("emotes".into(), true),
        ));
        let (s, c, r, p) = l.find("session-info").unwrap();
        assert_eq!(l.screens[s].id, "interaction");
        assert_eq!(l.screens[s].columns[c].rows[r].blocks[p - 1], "emotes");
        // The telemetry column lost a row.
        assert_eq!(l.screens[2].columns[0].rows.len(), 2);

        l.apply(Op::Move(
            "live-charts".into(),
            Target::Around("character-actions".into(), false),
        ));
        let (s, c, r, _) = l.find("live-charts").unwrap();
        assert_eq!(l.screens[s].id, "interaction");
        assert_eq!(r, 0);
        assert_eq!(
            l.screens[s].columns[c].rows[1].blocks,
            vec!["character-actions"]
        );
        every_block_once(&l);
    }

    #[test]
    fn tray_and_back() {
        let mut l = Layout::default();
        l.apply(Op::Move("emotes".into(), Target::Tray));
        assert!(l.find("emotes").is_none());
        assert!(l.hidden.contains(&"emotes".to_string()));
        // From the tray onto a block: they trade places.
        l.apply(Op::Move(
            "emotes".into(),
            Target::Swap("session-info".into()),
        ));
        assert!(l.find("emotes").is_some());
        assert!(l.hidden.contains(&"session-info".to_string()));
        every_block_once(&l);
    }

    #[test]
    fn screens_and_columns() {
        let mut l = Layout::default();
        l.apply(Op::AddScreen("Mine".into()));
        let s = l.screens.len() - 1;
        assert_eq!(l.screens[s].id, "screen-1");
        assert_eq!(l.screens[s].columns.len(), 3);
        l.apply(Op::Move("live-charts".into(), Target::Screen(s)));
        assert_eq!(l.find("live-charts").unwrap().0, s);
        // An empty column goes; one with blocks stays.
        let c = l.find("live-charts").unwrap().1;
        let empty = (0..3).find(|i| *i != c).unwrap();
        assert!(l.apply(Op::RemoveColumn(s, empty)));
        assert!(!l.apply(Op::RemoveColumn(s, l.find("live-charts").unwrap().1)));
        // Removing the screen sends its blocks to the tray; built-in screens stay.
        assert!(l.apply(Op::RemoveScreen(s)));
        assert!(l.hidden.contains(&"live-charts".to_string()));
        assert!(!l.apply(Op::RemoveScreen(0)));
        every_block_once(&l);
    }

    #[test]
    fn a_phones_layout_stays_one() {
        let phone = Device {
            id: "a-phone".into(),
            phone: true,
            size: [900.0, 400.0],
            ..Default::default()
        };
        let mut l = Layout::for_device(phone.clone());
        assert!(l.apply(Op::RemoveScreen(1)));
        assert!(!l.apply(Op::RemoveScreen(0)), "nothing would be shown");
        l.reset();
        assert_eq!(l, Layout::for_device(phone));
    }

    #[test]
    fn resize_keeps_totals() {
        let mut l = Layout::default();
        l.apply(Op::AddScreen("Mine".into()));
        let s = l.screens.len() - 1;
        let total: f32 = l.screens[s].columns.iter().map(|c| c.width).sum();
        l.apply(Op::ResizeColumn(s, 0, 0.1));
        l.apply(Op::ResizeColumn(s, 1, -5.0)); // clamped
        let after: f32 = l.screens[s].columns.iter().map(|c| c.width).sum();
        assert!((total - after).abs() < 1e-5);
        assert!(l.screens[s].columns.iter().all(|c| c.width > 0.0));
    }

    #[test]
    fn floating_blocks() {
        let mut l = Layout::default();
        assert!(l.apply(Op::Float("mfd-1".into(), true)));
        assert!(!l.apply(Op::Float("mfd-1".into(), true)), "once");
        assert!(l.floating("mfd-1"));
        assert!(l.find("mfd-1").is_some(), "keeps its place");
        assert!(l.apply(Op::BlockOnTop("mfd-1".into(), true)));
        assert_eq!(l.floating[0].on_top, Some(true));
        // Hidden blocks do not float.
        l.apply(Op::Move("mfd-1".into(), Target::Tray));
        assert!(!l.floating("mfd-1"));
        assert!(!l.apply(Op::Float("mfd-1".into(), true)));
        // Unknown or unplaced ones are dropped when loaded.
        l.floating.push(Floating {
            id: "nonsense".into(),
            ..Default::default()
        });
        l.normalize();
        assert!(l.floating.is_empty());
        every_block_once(&l);
        // A removed screen's blocks stop floating.
        l.apply(Op::AddScreen("Mine".into()));
        let s = l.screens.len() - 1;
        l.apply(Op::Move("emotes".into(), Target::Column(s, 0)));
        assert!(l.apply(Op::Float("emotes".into(), true)));
        assert!(l.apply(Op::RemoveScreen(s)));
        assert!(!l.floating("emotes"));
    }

    #[test]
    fn a_new_block_takes_the_room_the_default_made_for_it() {
        // The INTERACTION panel as it would be before EMOTES.
        let mut l = Layout::default();
        l.screens[1].columns[0].rows = vec![row(1.0, &["character-actions"])];
        l.normalize();
        let rows = &l.screens[1].columns[0].rows;
        let names: Vec<&str> = rows.iter().map(|r| r.blocks[0].as_str()).collect();
        assert_eq!(names, ["character-actions", "emotes"]);
        let total: f32 = rows.iter().map(|r| r.height).sum();
        for (r, w) in rows.iter().zip([0.17, 0.83]) {
            assert!((r.height / total - w).abs() < 0.01, "{:?}", rows);
        }
    }

    #[test]
    fn the_shard_comes_under_the_charts() {
        // The TELEMETRY panel up to 0.5.0-alpha.29.
        let mut l = Layout::default();
        l.screens[2].columns[0].rows =
            vec![row(0.15, &["session-info"]), row(0.85, &["live-charts"])];
        l.normalize();
        let heights: Vec<f32> = l.screens[2].columns[0]
            .rows
            .iter()
            .map(|r| r.height)
            .collect();
        assert_eq!(l.find("shard-stats"), Some((2, 0, 2, 0)));
        for (h, want) in heights.iter().zip([0.125, 0.41, 0.465]) {
            assert!((h - want).abs() < 0.01, "{heights:?}");
        }
        every_block_once(&l);
    }

    #[test]
    fn new_column_and_new_screen_from_a_block() {
        let mut l = Layout::default();
        let cols = l.screens[1].columns.len();
        assert!(l.apply(Op::Move("emotes".into(), Target::NewColumn(1))));
        assert_eq!(l.screens[1].columns.len(), cols + 1);
        assert_eq!(l.find("emotes").map(|p| (p.0, p.1)), Some((1, cols)));
        let screens = l.screens.len();
        assert!(l.apply(Op::Move("emotes".into(), Target::NewScreen)));
        assert_eq!(l.screens.len(), screens + 1);
        assert_eq!(l.find("emotes"), Some((screens, 0, 0, 0)));
        assert!(!l.screens[screens].is_builtin());
        // From the tray too.
        l.apply(Op::Move("session-info".into(), Target::Tray));
        assert!(l.apply(Op::Move("session-info".into(), Target::NewScreen)));
        assert!(l.hidden.is_empty());
        every_block_once(&l);
    }

    #[test]
    fn a_canvas_beside_the_other_screens() {
        let mut l = Layout::default();
        let wide = Canvas::wide([2608.0, 720.0]);
        assert!(l.apply(Op::AddCanvas("Wide".into(), wide, None)));
        let s = l.screens.len() - 1;
        // The blocks of the other screens stay where they are.
        every_block_once(&l);
        assert!(!l.apply(Op::Move("emotes".into(), Target::Screen(s))));
        assert!(l.apply(Op::Canvas(s, Edit::Add("emotes".into(), None))));
        let at = [545.0, 1440.0, 2608.0, 720.0];
        assert!(l.apply(Op::Fill(s, at.map(|v| v / 1.5), at)));
        assert!(l.screens[s].detached && l.screens[s].display == Some(at));
        for op in [Op::Free(s), Op::ScreenOnTop(s, false)] {
            let mut m = l.clone();
            assert!(m.apply(op) && m.screens[s].display.is_none());
        }
        // Closed and opened again it is back there.
        assert!(l.apply(Op::Detach(s, false)) && l.apply(Op::Detach(s, true)));
        assert_eq!(l.screens[s].display, Some(at));
        let before = l.clone();
        l.normalize();
        assert_eq!(l, before, "already normal");
        let mut r = l.clone();
        r.apply(Op::Move("emotes".into(), Target::Tray));
        r.reset();
        assert_eq!(r, l, "a reset leaves it");
        let back: Layout = toml::from_str(&toml::to_string_pretty(&l).unwrap()).unwrap();
        assert_eq!(back, l);
    }

    #[test]
    fn saves_and_loads() {
        #[derive(Serialize, Deserialize)]
        struct Wrap {
            layout: Layout,
        }
        let mut l = Layout::default();
        l.apply(Op::AddScreen("Mine".into()));
        l.apply(Op::Detach(1, true));
        l.apply(Op::ScreenOnTop(1, true));
        l.apply(Op::Float("emotes".into(), true));
        let text = toml::to_string_pretty(&Wrap { layout: l.clone() }).unwrap();
        let back: Wrap = toml::from_str(&text).unwrap();
        assert_eq!(back.layout, l);
    }
}
