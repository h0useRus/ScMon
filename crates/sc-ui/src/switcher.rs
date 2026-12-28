//! Which skin to wear: the one of the manufacturer of the vehicle the player sits in, or the one
//! forced in the settings. On foot, in EVA and for an unknown manufacturer the default. For
//! ScCoPilot and ScMon's overlay.

use crate::skin::{self, DEFAULT, Skin};

/// The setting that follows the vehicle.
pub const AUTO: &str = "auto";

/// Seconds a change of skin takes.
const FADE_S: f64 = 0.5;
/// Without telemetry the last skin stays this long, so a short dropout does not flicker.
const HOLD_S: f64 = 10.0;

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
    pub fn step(&mut self, choice: &str, seat: Seat, now: f64) -> Option<Skin> {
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

    /// The skin to draw at `now`, in the middle of a change or not.
    pub fn shown(&self, now: f64) -> Skin {
        self.from
            .blend(self.to, ((now - self.since) / FADE_S) as f32)
    }

    /// Once per frame, before anything is drawn.
    pub fn update(&mut self, ctx: &egui::Context, choice: &str, seat: Seat) {
        if let Some(s) = self.step(choice, seat, ctx.input(|i| i.time)) {
            crate::apply(ctx, &s);
            ctx.request_repaint();
        }
    }
}

/// The setting: automatic, or one skin for every vehicle.
pub fn choice(ui: &mut egui::Ui, value: &mut String, auto: &str, default: &str) -> egui::Response {
    let label = |id: &str| match skin::by_id(id) {
        Some(s) if !s.name.is_empty() => s.name,
        Some(_) => default,
        None => auto,
    };
    egui::ComboBox::from_id_salt("skin")
        .selected_text(label(value))
        .show_ui(ui, |ui| {
            for id in std::iter::once(AUTO).chain(skin::SKINS.iter().map(|s| s.id)) {
                ui.selectable_value(value, id.into(), label(id));
            }
        })
        .response
}

#[cfg(test)]
mod tests {
    use super::*;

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
