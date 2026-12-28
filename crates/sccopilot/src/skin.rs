//! Which skin (sc-ui's skin.rs) the dashboard wears: the one of the manufacturer of the vehicle
//! the player sits in, or the one forced in the settings. On foot, in EVA and for an unknown
//! manufacturer the default.

use sc_ui::skin::{self, DEFAULT, Skin};
use scmon_client::Live;
use scmon_model::{Locomotion, Player, Vehicle};

/// The setting that follows the vehicle.
pub const AUTO: &str = "auto";

/// Seconds a change of skin takes.
const FADE_S: f64 = 0.5;
/// Without telemetry the last skin stays this long, so a short dropout does not flicker.
const HOLD_S: f64 = 10.0;

/// Skin id, the code that starts the game's class names, and words that name the manufacturer.
const MAKERS: &[(&str, &[&str], &[&str])] = &[
    ("aegis", &["AEGS"], &["aegis"]),
    ("anvil", &["ANVL"], &["anvil"]),
    ("aopoa", &["AOPOA", "XIAN", "XNAA"], &["aopoa"]),
    ("argo", &["ARGO"], &["argo"]),
    ("banu", &["BANU"], &["banu"]),
    ("outland", &["CNOU"], &["consolidated", "outland"]),
    ("crusader", &["CRUS"], &["crusader"]),
    ("drake", &["DRAK"], &["drake"]),
    ("esperia", &["ESPR"], &["esperia"]),
    ("gatac", &["GAMA"], &["gatac"]),
    ("greycat", &["GRIN"], &["greycat"]),
    ("greys", &["GLSN"], &["grey"]),
    ("kruger", &["KRIG"], &["kruger"]),
    ("mirai", &["MRAI"], &["mirai"]),
    ("misc", &["MISC"], &["musashi"]),
    ("origin", &["ORIG"], &["origin"]),
    ("rsi", &["RSI"], &["roberts"]),
    ("tumbril", &["TMBL"], &["tumbril"]),
    ("vanduul", &["VNCL"], &["vanduul"]),
];

/// The skin of a vehicle: by its manufacturer's name or code, else by its class name; the
/// default when neither is known.
pub fn of_vehicle(maker: &str, class: &str) -> &'static Skin {
    let by_code = |word: &str| {
        MAKERS
            .iter()
            .find(|(_, codes, _)| codes.iter().any(|c| c.eq_ignore_ascii_case(word)))
    };
    let words = || {
        maker
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
    };
    words()
        .find_map(|w| {
            by_code(w).or_else(|| {
                MAKERS
                    .iter()
                    .find(|(_, _, names)| names.iter().any(|n| n.eq_ignore_ascii_case(w)))
            })
        })
        .or_else(|| by_code(class.split('_').next().unwrap_or_default()))
        .and_then(|(id, ..)| skin::by_id(id))
        .unwrap_or(&DEFAULT)
}

/// Whether the ship is not human-made, or a replica of such a one (Esperia builds nothing else).
pub fn alien(maker: &str, class: &str) -> bool {
    matches!(
        of_vehicle(maker, class).id,
        "aopoa" | "banu" | "esperia" | "gatac" | "vanduul"
    )
}

/// Where the player is, as far as the skin cares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seat {
    /// In a vehicle, with its skin.
    Vehicle(&'static Skin),
    /// On foot or in EVA.
    OnFoot,
    /// No telemetry, or none of the vehicle.
    Unknown,
}

pub fn seat(live: &Live) -> Seat {
    let player = live.get::<Player>("player");
    if !live.connected || player.meta.stale {
        return Seat::Unknown;
    }
    if player
        .data
        .is_some_and(|p| matches!(p.locomotion, Locomotion::OnFoot | Locomotion::Eva))
    {
        return Seat::OnFoot;
    }
    let vehicle = live.get::<Vehicle>("vehicle");
    match vehicle.data {
        Some(v) if !vehicle.meta.stale => Seat::Vehicle(of_vehicle(&v.manufacturer, &v.class_name)),
        _ => Seat::Unknown,
    }
}

/// Follows the seat and fades from one skin to the next.
pub struct Switcher {
    /// What the fade started from.
    from: Skin,
    to: &'static Skin,
    since: f64,
    /// The skin of the last known seat, and when it was last known.
    auto: &'static Skin,
    known: f64,
    /// The fade ended and its last frame is applied.
    done: bool,
}

impl Default for Switcher {
    fn default() -> Self {
        Self {
            from: DEFAULT,
            to: &DEFAULT,
            since: 0.0,
            auto: &DEFAULT,
            known: f64::NEG_INFINITY,
            done: true,
        }
    }
}

impl Switcher {
    /// The skin to wear at `now` for the setting `choice`.
    fn wanted(&mut self, choice: &str, seat: Seat, now: f64) -> &'static Skin {
        match seat {
            Seat::Vehicle(s) => (self.auto, self.known) = (s, now),
            Seat::OnFoot => (self.auto, self.known) = (&DEFAULT, now),
            Seat::Unknown if now - self.known > HOLD_S => self.auto = &DEFAULT,
            Seat::Unknown => {}
        }
        // `auto`, or a skin this version does not know.
        skin::by_id(choice).unwrap_or(self.auto)
    }

    /// The skin to draw at `now`; `None` when nothing changes.
    fn step(&mut self, choice: &str, seat: Seat, now: f64) -> Option<Skin> {
        let want = self.wanted(choice, seat, now);
        if want.id != self.to.id {
            self.from = self.shown(now);
            (self.to, self.since, self.done) = (want, now, false);
        }
        if self.done {
            return None;
        }
        self.done = now - self.since >= FADE_S;
        Some(self.shown(now))
    }

    fn shown(&self, now: f64) -> Skin {
        self.from
            .blend(self.to, ((now - self.since) / FADE_S) as f32)
    }

    /// Once per frame, before anything is drawn.
    pub fn update(&mut self, ctx: &egui::Context, choice: &str, seat: Seat) {
        if let Some(s) = self.step(choice, seat, ctx.input(|i| i.time)) {
            sc_ui::apply(ctx, &s);
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_maker_has_its_own_skin() {
        for (id, codes, names) in MAKERS {
            assert!(skin::by_id(id).is_some(), "{id}");
            for code in *codes {
                assert_eq!(of_vehicle("", &format!("{code}_Ship")).id, *id);
                assert_eq!(of_vehicle(code, "").id, *id);
            }
            for name in *names {
                assert_eq!(of_vehicle(name, "").id, *id);
            }
        }
        // And every skin but the default is some maker's, found by its full name.
        for s in &skin::SKINS[1..] {
            assert_eq!(of_vehicle(s.name, "").id, s.id);
        }
    }

    #[test]
    fn alien_ships() {
        assert!(alien("Gatac Manufacture", "GAMA_Syulen"));
        assert!(alien("", "XIAN_Nox"));
        assert!(alien("Esperia", "ESPR_Prowler"));
        assert!(alien("", "VNCL_Scythe"));
        assert!(alien("Banu", "BANU_Defender"));
        assert!(!alien("Drake Interplanetary", "DRAK_Corsair"));
        assert!(!alien("", ""));
    }

    #[test]
    fn unknown_makers_get_the_default() {
        for (maker, class) in [
            ("", ""),
            ("ScMon", "MOCK_Rover"),
            ("", "Cutlass"),
            ("?", "_"),
        ] {
            assert_eq!(of_vehicle(maker, class).id, "default", "{maker} {class}");
        }
        // An unknown name still finds the maker by the class.
        assert_eq!(of_vehicle("@unknown", "DRAK_Corsair").id, "drake");
    }

    #[test]
    fn follows_the_seat_and_holds_through_a_dropout() {
        let drake = Seat::Vehicle(skin::by_id("drake").unwrap());
        let mut s = Switcher::default();
        assert_eq!(s.wanted(AUTO, Seat::Unknown, 0.0).id, "default");
        assert_eq!(s.wanted(AUTO, drake, 1.0).id, "drake");
        assert_eq!(s.wanted(AUTO, Seat::Unknown, 5.0).id, "drake");
        assert_eq!(s.wanted(AUTO, Seat::Unknown, 12.0).id, "default");
        assert_eq!(s.wanted(AUTO, drake, 13.0).id, "drake");
        assert_eq!(s.wanted(AUTO, Seat::OnFoot, 14.0).id, "default");
        // Forced: whatever the seat.
        assert_eq!(s.wanted("origin", drake, 15.0).id, "origin");
        assert_eq!(s.wanted("default", drake, 16.0).id, "default");
        assert_eq!(s.wanted("gone", drake, 17.0).id, "drake");
    }

    #[test]
    fn fades_once_and_rests() {
        let mut s = Switcher::default();
        assert_eq!(s.step(AUTO, Seat::Unknown, 0.0), None);
        assert_eq!(s.step("drake", Seat::Unknown, 1.0), Some(DEFAULT));
        let mid = s.step("drake", Seat::Unknown, 1.25).unwrap();
        let drake = skin::by_id("drake").unwrap();
        assert!(mid.glow != DEFAULT.glow && mid.glow != drake.glow);
        assert_eq!(s.step("drake", Seat::Unknown, 1.6), Some(*drake));
        assert_eq!(s.step("drake", Seat::Unknown, 1.7), None);
    }
}
