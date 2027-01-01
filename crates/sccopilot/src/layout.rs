//! The user's screens: each a canvas ([crate::canvas]), as a tab of the app, in a window of its
//! own or on a phone. Saved in the profiles; the built-in ones are MFD, INTERACTION and TELEMETRY,
//! canvases like any other.

use scmon_model::Travel;
use serde::{Deserialize, Serialize};

use crate::canvas::{BUILT_IN, Canvas, Edit};
use crate::legacy::{Column, Floating};

/// The elements of several parts: the id and the i18n key of the name.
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

/// The i18n key of a block's name.
pub fn block_key(id: &str) -> &'static str {
    BLOCKS
        .iter()
        .find(|(b, _)| *b == id)
        .map_or("block-unknown", |(_, k)| k)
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
    /// Only read, from a layout of before ([crate::legacy]).
    #[serde(skip_serializing)]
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
    /// What is on it.
    pub canvas: Canvas,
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub screens: Vec<Screen>,
    /// Only read, as the columns: blocks on no screen, and blocks in windows of their own.
    #[serde(skip_serializing)]
    pub hidden: Vec<String>,
    #[serde(skip_serializing)]
    pub floating: Vec<Floating>,
    /// Made for this phone or tablet: designed here and shown there.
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

/// The built-in screens as they come.
fn built_in() -> Vec<Screen> {
    let screen = |id: &str| Screen {
        id: id.into(),
        canvas: Canvas::built_in(id).unwrap_or_default(),
        ..Default::default()
    };
    BUILT_IN.map(screen).into()
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            screens: built_in(),
            hidden: Vec::new(),
            floating: Vec::new(),
            device: None,
        }
    }
}

/// A change made in the layout editor.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Removes a screen; the last one stays.
    RemoveScreen(usize),
    Rename(usize, String),
    Detach(usize, bool),
    /// Screen `s`'s own window above all others.
    ScreenOnTop(usize, bool),
    /// A new screen with this name and canvas; the screen it is made beside: it goes to that one's display, for what is free there.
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

impl Layout {
    /// As loaded: one of before becomes canvases, names and ids are made the only ones, every
    /// canvas is put in order.
    pub fn normalize(&mut self) {
        // Two of the same name cannot be told apart in the editor.
        for i in 1..self.screens.len() {
            let name = self.screens[i].name.clone();
            if !name.is_empty() && self.screens[..i].iter().any(|s| s.name == name) {
                self.screens[i].name = self.free_name(&name);
            }
        }
        let mut seen = std::collections::HashSet::new();
        self.screens
            .retain(|s| !s.id.is_empty() && seen.insert(s.id.clone()));
        self.modernize();
        for s in &mut self.screens {
            s.canvas.normalize();
            // None in a window of its own there.
            s.detached &= self.device.is_none();
        }
        if self.screens.is_empty() {
            *self = match self.device.take() {
                Some(device) => Self::for_device(device),
                None => Self::default(),
            };
        }
        self.one_default();
    }

    /// The first layout for a phone or tablet: one screen for the seat, one on foot.
    pub fn for_device(device: Device) -> Self {
        let canvas = |id: &str, name: &str, foot: bool| Screen {
            id: id.into(),
            name: name.into(),
            places: if foot {
                Places::only(&Travel::FREE)
            } else {
                Places::only(&Travel::AT_CONTROLS)
            },
            canvas: Canvas::device(device.size, device.phone, foot),
            ..Default::default()
        };
        Self {
            screens: vec![
                canvas("screen-1", "Ship", false),
                canvas("screen-2", "On foot", true),
            ],
            hidden: Vec::new(),
            floating: Vec::new(),
            device: Some(device),
        }
    }

    /// The built-in screens as they came, also those that were removed; the others stay.
    pub fn reset(&mut self) {
        self.screens.retain(|s| s.builtin_key().is_none());
        self.screens.splice(0..0, built_in());
        self.one_default();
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
    pub(crate) fn free_name(&self, name: &str) -> String {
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
            Op::RemoveScreen(s) => {
                // Nothing else would be there to show.
                if s < self.screens.len() && self.screens.len() > 1 {
                    self.screens.remove(s);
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
            Op::ScreenOnTop(s, on) => {
                if let Some(sc) = self.screens.get_mut(s) {
                    sc.on_top = Some(on);
                    // With its title bar it does not fill it any more.
                    sc.display = sc.display.filter(|_| on);
                }
                self.settle(s);
            }
            Op::AddCanvas(name, canvas, beside) => {
                let mut new = Screen {
                    id: self.free_id(),
                    name: self.free_name(&name),
                    canvas,
                    ..Default::default()
                };
                let beside = beside.and_then(|s| self.screens.get(s));
                if let Some(old) = beside {
                    if old.detached && old.display.is_some() {
                        new.detached = true;
                        (new.on_top, new.window, new.display) =
                            (old.on_top, old.window, old.display);
                        new.with_game = old.with_game;
                    }
                    let there = |s: &&Screen| {
                        // One in the main window may still have the display of before.
                        s.detached == new.detached && (!new.detached || s.display == new.display)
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
                self.screens.push(new);
            }
            Op::Device(device) => {
                for s in &mut self.screens {
                    s.canvas.apply(Edit::Size(device.size));
                }
                self.device = Some(device);
            }
            Op::Canvas(s, edit) => {
                if let Some(s) = self.screens.get_mut(s) {
                    s.canvas.apply(edit);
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
        *self != before
    }

    /// The id of a new screen: `screen-N`, the first N that is free.
    pub(crate) fn free_id(&self) -> String {
        let taken = |id: &String| self.screens.iter().any(|s| s.id == *id);
        let ids = (1..).map(|n| format!("screen-{n}"));
        ids.into_iter().find(|id| !taken(id)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        l.apply(Op::AddCanvas(
            "Foot".into(),
            Canvas::new([800.0, 600.0]),
            None,
        ));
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
        assert_eq!(l.screens[..], Layout::for_device(phone).screens[..1]);
    }

    #[test]
    fn every_screen_is_a_canvas_like_the_others() {
        let mut l = Layout::default();
        let before = l.clone();
        l.normalize();
        assert_eq!(l, before, "the default is already normal");
        let wide = Canvas::wide([2608.0, 720.0]);
        assert!(l.apply(Op::AddCanvas("Wide".into(), wide, None)));
        let s = l.screens.len() - 1;
        assert_eq!(l.screens[s].id, "screen-1");
        let at = [545.0, 1440.0, 2608.0, 720.0];
        for s in [0, s] {
            let mut l = l.clone();
            assert!(l.apply(Op::Canvas(s, Edit::Add("emotes".into(), None))));
            assert!(l.apply(Op::Canvas(s, Edit::Size([2000.0, 1000.0]))));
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
            let back: Layout = toml::from_str(&toml::to_string_pretty(&l).unwrap()).unwrap();
            assert_eq!(back, l);
        }
        // A built-in one that is removed stays away, until all are wanted as they came.
        let whole = l.clone();
        assert!(l.apply(Op::RemoveScreen(1)) && l.apply(Op::RemoveScreen(0)));
        l.normalize();
        let ids: Vec<&str> = l.screens.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["telemetry", "screen-1"]);
        assert!(l.apply(Op::RemoveScreen(0)));
        assert!(!l.apply(Op::RemoveScreen(0)), "nothing would be shown");
        l.reset();
        assert_eq!(l, whole);
    }
}
