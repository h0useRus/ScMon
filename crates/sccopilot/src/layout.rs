//! The layouts as they were kept in profiles here, before ScMon had the screens
//! ([crate::boards]): they are only read, and given to it once ([crate::import]).

use scmon_model::Travel;
use serde::{Deserialize, Serialize};

use crate::canvas::{BUILT_IN, Canvas};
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

    /// The names it has.
    pub fn names(&self) -> impl Iterator<Item = &Travel> {
        self.0.iter().filter(|t| t.name() != NOWHERE)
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

    /// `name`, or with a number when a screen has it.
    pub(crate) fn free_name(&self, name: &str) -> String {
        let taken = |n: &String| self.screens.iter().any(|s| s.name == *n);
        std::iter::once(name.to_string())
            .chain((2..).map(|i| format!("{name} {i}")))
            .find(|n| !taken(n))
            .unwrap_or_default()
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
    fn places_are_names() {
        let read = |text: &str| toml::from_str::<Screen>(text).unwrap().places;
        // As saved before.
        let before = read("places = { foot = false, ship = true, ground = true }");
        assert!(!before.has(&Travel::FOOT) && before.names().count() == Travel::ALL.len() - 1);
        assert!(read("places = { foot = true }").all());
        // One that this version does not know: kept, and shown there.
        let l = read("places = [\"station\"]");
        assert!(l.has(&Travel::new("station")) && !l.has(&Travel::FOOT));
        // Shown nowhere.
        let l = read("places = [\"nowhere\"]");
        assert!(!l.all() && l.names().count() == 0);
    }

    #[test]
    fn loaded_again_it_is_the_same() {
        let mut l = Layout::default();
        l.normalize();
        assert_eq!(l, Layout::default(), "the default is already normal");
        // Two that fill one display, as saved by an earlier version: one is the default.
        for s in &mut l.screens[1..] {
            (s.detached, s.display) = (true, Some([0.0, 0.0, 1920.0, 720.0]));
            s.name = "Wide".into();
        }
        l.screens[1].places = Places::only(&[Travel::FOOT]);
        l.normalize();
        assert_eq!(l.screens[2].name, "Wide 2");
        assert!(l.same_display(1, 2) && !l.screens[1].default && l.screens[2].default);
        let back: Layout = toml::from_str(&toml::to_string_pretty(&l).unwrap()).unwrap();
        assert_eq!(back, l);
    }
}
