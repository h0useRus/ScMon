//! The screens of the player: each is a file of SC Monitor's (`screens/*.xml`) that says where it is
//! shown, when it opens and closes, and holds one or several layouts that take turns. Places and
//! sizes are fractions of what the thing lies on: the screen, or a panel.

use serde::{Deserialize, Serialize};

/// An enum with the names it has in the files.
macro_rules! named {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $v:ident),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($(#[$vdoc])* $v),+ }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$v),+];

            /// As the files have it.
            pub fn name(self) -> &'static str {
                match self { $(Self::$v => stringify!($v)),+ }
            }

            pub fn by_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.name() == name)
            }
        }
    };
}

named! {
    /// Where a screen is shown.
    ScreenSource {
        /// A tab in the window of SC Co-Pilot.
        #[default]
        Tab,
        /// A window anywhere on the computer SC Monitor runs on.
        Window,
        /// A display of that computer.
        Monitor,
        /// The app on a phone or tablet.
        Application,
        /// A display of another computer; kept for later, nothing shows it yet.
        Remote,
    }
}

named! {
    /// How the window of a screen looks; only for a window and a monitor.
    ScreenMode {
        #[default]
        Windowed,
        Borderless,
        /// As large as the display.
        BorderlessFullscreen,
    }
}

named! {
    /// What opens a screen. One closed by hand opens with the next such event.
    RunAt {
        /// The game sends its data.
        GameStart,
        /// The player's character is in the world.
        WorldEnter,
        /// SC Co-Pilot's window opens.
        #[default]
        CoPilotStart,
        ScMonStart,
        Manual,
    }
}

named! {
    /// What closes a screen, besides the player.
    CloseAt {
        /// The game is left.
        GameFinish,
        /// The player is back in the menu.
        WorldLeave,
        /// SC Co-Pilot's window closes.
        #[default]
        CoPilotExit,
        ScMonExit,
        Manual,
    }
}

impl ScreenSource {
    /// When such a screen opens if nobody chose.
    pub fn run_at(self) -> RunAt {
        match self {
            Self::Tab | Self::Application => RunAt::CoPilotStart,
            Self::Window | Self::Monitor | Self::Remote => RunAt::GameStart,
        }
    }
}

impl RunAt {
    /// What closes a screen opened so if nobody chose.
    pub fn close_at(self) -> CloseAt {
        match self {
            Self::GameStart => CloseAt::GameFinish,
            Self::WorldEnter => CloseAt::WorldLeave,
            Self::CoPilotStart => CloseAt::CoPilotExit,
            Self::ScMonStart => CloseAt::ScMonExit,
            Self::Manual => CloseAt::Manual,
        }
    }
}

/// A place on a parent, as fractions of its width and height.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    /// `rect` (x, y, width, height) as a part of `on`, in the same units.
    pub fn of(rect: [f32; 4], on: [f32; 4]) -> Self {
        let part = |v: f32, whole: f32| if whole > 0.0 { v / whole } else { 0.0 };
        Self {
            x: part(rect[0] - on[0], on[2]),
            y: part(rect[1] - on[1], on[3]),
            w: part(rect[2], on[2]),
            h: part(rect[3], on[3]),
        }
    }

    /// Where it is when its parent is at `on`.
    pub fn on(&self, on: [f32; 4]) -> [f32; 4] {
        [
            on[0] + self.x * on[2],
            on[1] + self.y * on[3],
            self.w * on[2],
            self.h * on[3],
        ]
    }

    /// Not empty, and all of it on its parent (but for rounding).
    fn good(&self) -> bool {
        const OFF: f32 = 0.001;
        let along = |at: f32, len: f32| {
            at.is_finite() && len.is_finite() && at >= -OFF && len > 0.0 && at + len <= 1.0 + OFF
        };
        along(self.x, self.w) && along(self.y, self.h)
    }
}

/// One thing to see or press: a button, a gauge, a display.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ScreenElement {
    /// What it is, e.g. `ship.gear`, `mfd`. SC Monitor does not check it: a dashboard leaves out what
    /// it does not know.
    pub kind: String,
    /// The page an MFD starts on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// The page it starts on when the player is on foot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foot_page: Option<String>,
    pub area: Area,
}

/// A group of elements with a name. There are no panels on panels.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ScreenPanel {
    /// Empty: none is shown.
    pub title: String,
    /// The title is only the panel's name in an editor: it is not shown.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_title: bool,
    /// An editor scales the elements with the panel.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub group: bool,
    pub area: Area,
    /// Their areas are parts of the panel.
    pub elements: Vec<ScreenElement>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScreenItem {
    Panel(ScreenPanel),
    Element(ScreenElement),
}

/// What a screen shows at a time.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ScreenLayout {
    pub name: String,
    /// The states of the game it is for, e.g. `on_foot`.
    pub activate: Vec<String>,
    /// From the back to the front.
    pub items: Vec<ScreenItem>,
}

/// The phone or tablet a screen is for.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ScreenDevice {
    /// As in `/dashboards`.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ScreenProfile {
    /// What the player reads on its tab or in the list; the file may be named otherwise.
    pub name: String,
    pub source: ScreenSource,
    /// The display of a monitor's screen: x, y, width, height in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitor: Option<[i32; 4]>,
    /// The device of an application's screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<ScreenDevice>,
    /// How large it is at first. Elsewhere its elements are larger or smaller with it.
    pub width: f32,
    pub height: f32,
    /// How large letters, icons and lines are at that size; none: 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    pub mode: ScreenMode,
    /// Its window above all others; none: as set in SC Co-Pilot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub always_on_top: Option<bool>,
    pub run_at: RunAt,
    pub close_at: CloseAt,
    /// The first one is the default; of several that are for the present state the last one is
    /// shown.
    pub layouts: Vec<ScreenLayout>,
}

/// The smallest and largest side of a screen.
pub const SCREEN_SIDES: (f32, f32) = (100.0, 60_000.0);
/// The smallest and largest scale of what is on a screen.
pub const SCREEN_SCALES: (f32, f32) = (0.05, 20.0);
const LAYOUTS: usize = 50;
const ITEMS: usize = 1000;
const TEXT: usize = 120;

impl ScreenProfile {
    /// Which layout is for these states; 0, the default one, when none is.
    pub fn layout_for(&self, states: &[impl AsRef<str>]) -> usize {
        let now = |l: &ScreenLayout| {
            let on = |a: &String| states.iter().any(|s| s.as_ref() == a);
            l.activate.iter().any(on)
        };
        self.layouts.iter().rposition(now).unwrap_or(0)
    }

    /// Why it cannot be kept, in English.
    pub fn check(&self) -> Result<(), String> {
        let text = |what: &str, t: &str| match t {
            t if t.chars().any(char::is_control) => Err(format!("{what} has control characters")),
            t if t.chars().count() > TEXT => Err(format!("{what} is longer than {TEXT}")),
            _ => Ok(()),
        };
        let sides = SCREEN_SIDES.0..=SCREEN_SIDES.1;
        if !sides.contains(&self.width) || !sides.contains(&self.height) {
            return Err(format!(
                "width and height are {} to {}",
                SCREEN_SIDES.0, SCREEN_SIDES.1
            ));
        }
        let scales = SCREEN_SCALES.0..=SCREEN_SCALES.1;
        if self.scale.is_some_and(|s| !scales.contains(&s)) {
            return Err(format!(
                "scale is {} to {}",
                SCREEN_SCALES.0, SCREEN_SCALES.1
            ));
        }
        if self.name.trim().is_empty() {
            return Err("the screen has no name".into());
        }
        text("the name", &self.name)?;
        if let Some(d) = &self.device {
            text("the device", &d.id)?;
            text("the device", &d.name)?;
        }
        if !(1..=LAYOUTS).contains(&self.layouts.len()) {
            return Err(format!("a screen has 1 to {LAYOUTS} layouts"));
        }
        let element = |e: &ScreenElement| {
            if e.kind.is_empty() {
                return Err("an element has no kind".to_string());
            }
            text("an element's kind", &e.kind)?;
            for page in e.page.iter().chain(&e.foot_page) {
                text("an element's page", page)?;
            }
            match e.area.good() {
                true => Ok(()),
                false => Err(format!("{} lies outside of its parent", e.kind)),
            }
        };
        for l in &self.layouts {
            text("a layout's name", &l.name)?;
            for a in &l.activate {
                let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
                if a.is_empty() || a.len() > 60 || !a.chars().all(good) {
                    return Err(format!("{a:?} is no name of a state"));
                }
            }
            let mut count = 0;
            for i in &l.items {
                count += 1;
                match i {
                    ScreenItem::Element(e) => element(e)?,
                    ScreenItem::Panel(p) => {
                        text("a panel's title", &p.title)?;
                        if !p.area.good() {
                            return Err(format!("the panel {:?} lies outside", p.title));
                        }
                        count += p.elements.len();
                        p.elements.iter().try_for_each(element)?;
                    }
                }
            }
            if count > ITEMS {
                return Err(format!("a layout has at most {ITEMS} elements"));
            }
        }
        Ok(())
    }
}

/// A name as a screen's file can have it on any system; `None`: nothing is left of it.
pub fn screen_file(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '@' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(60)
        .collect();
    let name = name.trim_matches([' ', '.']).to_string();
    // Names of devices on Windows, also with an ending.
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    (!name.is_empty() && !device).then_some(name)
}

/// A screen as SC Monitor lists it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ScreenEntry {
    /// The file's name without its ending; one of SC Monitor's own begins with `@`.
    pub file: String,
    /// It comes with SC Monitor: it can be copied, not changed or removed.
    pub built_in: bool,
    /// Another one each time the file changes.
    pub revision: String,
    /// Why it cannot be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<ScreenProfile>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_layout_for_the_state_is_shown() {
        let layout = |on: &[&str]| ScreenLayout {
            activate: on.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let s = ScreenProfile {
            layouts: vec![
                layout(&[]),
                layout(&["ship_pilot", "ship_gunner"]),
                layout(&["quantum_traveling"]),
            ],
            ..Default::default()
        };
        assert_eq!(s.layout_for(&["on_foot"]), 0);
        assert_eq!(s.layout_for(&["ship_pilot"]), 1);
        assert_eq!(s.layout_for(&["quantum_traveling", "ship_pilot"]), 2);
        assert_eq!(s.layout_for(&[] as &[&str]), 0);
        assert_eq!(ScreenProfile::default().layout_for(&["x"]), 0);
    }

    #[test]
    fn an_area_goes_with_its_parent() {
        let a = Area::of([30.0, 50.0, 10.0, 20.0], [10.0, 10.0, 100.0, 80.0]);
        assert_eq!((a.x, a.y, a.w, a.h), (0.2, 0.5, 0.1, 0.25));
        assert_eq!(a.on([0.0, 0.0, 200.0, 80.0]), [40.0, 40.0, 20.0, 20.0]);
        assert!(a.good());
        for (x, w) in [(0.5, 0.6), (-0.1, 0.5), (0.1, 0.0), (f32::NAN, 0.5)] {
            assert!(!Area { x, w, ..a }.good(), "{x} {w}");
        }
    }
}
