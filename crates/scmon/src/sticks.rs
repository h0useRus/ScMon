//! The pilot's stick: how far the axes bound to pitch, roll and yaw are pushed. The telemetry
//! has no rotation of the ship, and in space not even a changing heading; dashboards turn their
//! horizon with this instead (setting `game.joystick`). Joystick Gobloon's output is read the
//! same way: it is the vJoy device the game is bound to. Only these three axes are read, and only while the player sits in
//! a vehicle; the bindings come from the game's own `actionmaps.xml`, which lists
//! only what the player bound: the game's default bindings are not known here.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use regex::Regex;
use scmon_model::Controls;

/// The bindings and the connected sticks are looked at again this often.
const RECHECK: Duration = Duration::from_secs(5);
/// Around the middle a stick counts as released.
const DEAD_ZONE: f32 = 0.05;
/// Where the game keeps the player's bindings, in the channel's folder.
const BINDINGS: &str = "user/client/0/Profiles/default/actionmaps.xml";

/// The axes whose number is the same for the game and the system on every stick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
    RotZ,
}

/// A connected stick: its number in the system and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stick {
    pub id: u32,
    pub vendor: u16,
    pub product: u16,
}

/// One flight axis: the game's joystick number and the axis on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Binding {
    instance: u32,
    axis: Axis,
    inverted: bool,
}

/// What `actionmaps.xml` says about the flight axes.
#[derive(Debug, Default, PartialEq, Eq)]
struct Bindings {
    pitch: Option<Binding>,
    roll: Option<Binding>,
    yaw: Option<Binding>,
    /// The game's joystick numbers with their vendor and product.
    devices: Vec<(u32, u16, u16)>,
}

impl Bindings {
    fn parse(xml: &str) -> Self {
        let re = |s: &str| Regex::new(s).expect("a valid pattern");
        // `Product="Name  {PPPPVVVV-0000-...}"`: product, then vendor.
        let devices = re(
            r#"<options type="joystick" instance="(\d+)" Product="[^"]*\{([0-9A-Fa-f]{4})([0-9A-Fa-f]{4})-"#,
        )
        .captures_iter(xml)
        .filter_map(|c| {
            let hex = |i: usize| u16::from_str_radix(&c[i], 16).ok();
            Some((c[1].parse().ok()?, hex(3)?, hex(2)?))
        })
        .collect();
        // The same actions exist for ground vehicles and turrets.
        let map = re(r#"(?s)<actionmap name="spaceship_movement">(.*?)</actionmap>"#)
            .captures(xml)
            .map_or("", |c| c.get(1).map_or("", |m| m.as_str()));
        let binding = |name: &str| {
            let action =
                re(&format!(r#"(?s)<action name="v_{name}">(.*?)</action>"#)).captures(map)?;
            let c = re(r#"input="js(\d+)_(x|y|z|rotz)""#).captures(action.get(1)?.as_str())?;
            let instance = c[1].parse().ok()?;
            let inverted = re(&format!(
                r#"(?s)<options type="joystick" instance="{instance}"[^>]*[^/]>(.*?)</options>"#
            ))
            .captures(xml)
            .is_some_and(|o| {
                re(&format!(r#"<flight_move_{name}\b[^>]*\binvert="1""#)).is_match(&o[1])
            });
            Some(Binding {
                instance,
                axis: match &c[2] {
                    "x" => Axis::X,
                    "y" => Axis::Y,
                    "z" => Axis::Z,
                    _ => Axis::RotZ,
                },
                inverted,
            })
        };
        Self {
            pitch: binding("pitch"),
            roll: binding("roll"),
            yaw: binding("yaw"),
            devices,
        }
    }

    /// The connected stick that is the game's joystick `instance`. Several of one kind (vJoy)
    /// are numbered in the same order by both.
    fn stick(&self, instance: u32, sticks: &[Stick]) -> Option<u32> {
        let (_, vendor, product) = *self.devices.iter().find(|d| d.0 == instance)?;
        let same = |v: u16, p: u16| v == vendor && p == product;
        let nth = self
            .devices
            .iter()
            .filter(|d| same(d.1, d.2) && d.0 < instance)
            .count();
        sticks
            .iter()
            .filter(|s| same(s.vendor, s.product))
            .nth(nth)
            .map(|s| s.id)
    }
}

/// An axis (-1..1) without the dead zone round its middle.
fn deflection(v: f32, inverted: bool) -> f32 {
    let v = v.clamp(-1.0, 1.0);
    let out = ((v.abs() - DEAD_ZONE).max(0.0) / (1.0 - DEAD_ZONE)).copysign(v);
    if inverted { -out } else { out }
}

/// Reads the sticks for one game client.
#[derive(Default)]
pub struct Sticks {
    file: PathBuf,
    modified: Option<SystemTime>,
    bindings: Bindings,
    checked: Option<Instant>,
    /// Pitch, roll and yaw: the system's stick, the axis, inverted.
    axes: [Option<(u32, Axis, bool)>; 3],
}

impl Sticks {
    /// The stick now; `None` when none of the three axes is on a connected stick.
    pub fn read(&mut self, channel_dir: Option<&Path>) -> Option<Controls> {
        #[cfg(debug_assertions)]
        if std::env::var_os("SCMON_FAKE_STICK").is_some() {
            return Some(fake());
        }
        if self.checked.is_none_or(|t| t.elapsed() >= RECHECK) {
            self.checked = Some(Instant::now());
            self.look(channel_dir?);
        }
        let mut found = false;
        let [pitch, roll, yaw] = self.axes.map(|a| {
            let (id, axis, inverted) = a?;
            let v = crate::platform::stick_axis(id, axis)?;
            found = true;
            Some(deflection(v, inverted))
        });
        found.then(|| Controls {
            // Pulled back (nose up) is the axis' high end.
            pitch: pitch.unwrap_or(0.0),
            roll: roll.unwrap_or(0.0),
            yaw: yaw.unwrap_or(0.0),
        })
    }

    fn look(&mut self, channel_dir: &Path) {
        let file = channel_dir.join(BINDINGS);
        let modified = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if file != self.file || modified != self.modified {
            self.bindings = std::fs::read_to_string(&file)
                .map(|xml| Bindings::parse(&xml))
                .unwrap_or_default();
            self.file = file;
            self.modified = modified;
        }
        let b = &self.bindings;
        let sticks = if b.pitch.or(b.roll).or(b.yaw).is_some() {
            crate::platform::sticks()
        } else {
            Vec::new()
        };
        self.axes = [b.pitch, b.roll, b.yaw].map(|a| {
            let a = a?;
            Some((b.stick(a.instance, &sticks)?, a.axis, a.inverted))
        });
    }
}

/// `SCMON_FAKE_STICK` (debug builds): a stick that moves by itself, to try dashboards.
#[cfg(debug_assertions)]
fn fake() -> Controls {
    let t = (crate::now_ms() % 60_000) as f32 / 1000.0;
    let turn = |from: f32| {
        if (t % 12.0 - from).abs() < 1.5 {
            0.6
        } else {
            0.0
        }
    };
    Controls {
        pitch: turn(2.0),
        roll: turn(6.0),
        yaw: turn(10.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<ActionMaps>
  <options type="keyboard" instance="1" Product="Keyboard  {6F1D2B61-D5A0-11CF-BFC7-444553540000}"/>
  <options type="joystick" instance="1" Product="vJoy Device  {BEAD1234-0000-0000-0000-504944564944}"/>
  <options type="joystick" instance="2" Product="vJoy Device  {BEAD1234-0000-0000-0000-504944564944}">
   <flight_move_roll invert="1"/>
  </options>
  <options type="joystick" instance="3"/>
  <actionmap name="turret_movement">
   <action name="v_pitch"><rebind input="js3_y"/></action>
  </actionmap>
  <actionmap name="spaceship_movement">
   <action name="v_pitch">
    <rebind input="js2_y"/>
   </action>
   <action name="v_pitch_down"><rebind input="js1_button3"/></action>
   <action name="v_roll"><rebind input="js2_z"/></action>
   <action name="v_yaw"><rebind input="js1_ "/></action>
  </actionmap>
</ActionMaps>"#;

    #[test]
    fn reads_the_ship_bindings() {
        let b = Bindings::parse(XML);
        let bound = |axis, inverted| {
            Some(Binding {
                instance: 2,
                axis,
                inverted,
            })
        };
        assert_eq!(b.pitch, bound(Axis::Y, false));
        assert_eq!(b.roll, bound(Axis::Z, true));
        // Unbound in the game.
        assert_eq!(b.yaw, None);
        assert_eq!(b.devices, [(1, 0x1234, 0xBEAD), (2, 0x1234, 0xBEAD)]);
        assert_eq!(Bindings::parse("not xml"), Bindings::default());
    }

    #[test]
    fn sticks_of_one_kind_keep_their_order() {
        let b = Bindings::parse(XML);
        let stick = |id, vendor, product| Stick {
            id,
            vendor,
            product,
        };
        let on = [
            stick(0, 0x046D, 0xC215),
            stick(2, 0x1234, 0xBEAD),
            stick(3, 0x1234, 0xBEAD),
        ];
        assert_eq!(b.stick(1, &on), Some(2));
        assert_eq!(b.stick(2, &on), Some(3));
        assert_eq!(b.stick(2, &on[..2]), None);
        assert_eq!(b.stick(3, &on), None);
    }

    /// Prints this computer's stick for 5 s: `SCMON_GAME_DIR` = the channel's folder.
    #[test]
    #[ignore = "needs the game's bindings and a stick"]
    fn this_computers_stick() {
        let dir = PathBuf::from(std::env::var_os("SCMON_GAME_DIR").expect("SCMON_GAME_DIR"));
        let mut sticks = Sticks::default();
        for _ in 0..10 {
            println!("{:?} {:?}", sticks.read(Some(&dir)), sticks.axes);
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    #[test]
    fn a_released_stick_is_zero() {
        assert_eq!(deflection(0.04, false), 0.0);
        assert_eq!(deflection(1.0, false), 1.0);
        assert_eq!(deflection(-1.0, true), 1.0);
        assert!((deflection(0.525, false) - 0.5).abs() < 0.001);
    }
}
