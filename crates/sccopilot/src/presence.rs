//! When the main window is there, and when the app goes by itself: without a main window only the
//! screens in windows of their own are shown, until something needs it or the user calls it;
//! started by ScMon with the game, the app closes once the telemetry is gone.

use std::time::{Duration, Instant};

use eframe::egui;
use scmon_model::SystemStatus;

use crate::app::CoPilot;

/// So long the telemetry may be away: the game changes servers, or loads.
const LOST: Duration = Duration::from_secs(20);
/// So long ScMon itself may be: it restarts after an update.
const NO_SCMON: Duration = Duration::from_secs(60);
/// So long nothing is shown at the start while there is no answer from ScMon.
const WAIT: Duration = Duration::from_secs(8);

#[derive(Default)]
pub struct Presence {
    /// Started by ScMon as the telemetry came.
    pub with_game: bool,
    /// And the player had chosen screens for that: only their windows.
    chosen: bool,
    /// The user wants the main window now, though the setting is off for it.
    pub called: bool,
    /// The main window is hidden now.
    pub hidden: bool,
    /// The user quits: closing the main window is no hiding.
    pub quit: bool,
    /// Without telemetry since then, and whether ScMon says so.
    lost: Option<(Instant, bool)>,
    /// Without an answer from ScMon since then.
    silent: Option<Instant>,
}

impl Presence {
    /// Whether the telemetry is gone for good. `telemetry`: what ScMon says, `None` without one.
    fn gone(&mut self, telemetry: Option<bool>, now: Instant) -> bool {
        if telemetry == Some(true) {
            self.lost = None;
            return false;
        }
        let told = telemetry.is_some();
        // The time without ScMon does not count for the game's.
        let (since, _) = *self.lost.get_or_insert((now, told));
        if self.lost.is_some_and(|(_, t)| t != told) {
            self.lost = Some((now, told));
            return false;
        }
        now.duration_since(since) >= if told { LOST } else { NO_SCMON }
    }
}

impl CoPilot {
    /// Whether some screen or block has a window of its own, for wherever the player is.
    fn own_windows(&self) -> bool {
        let l = &self.settings.layout;
        let only = self.chosen_only();
        l.floating
            .iter()
            .any(|f| !only || self.floats_with_game(&f.id))
            || l.screens
                .iter()
                .any(|s| s.detached && !s.places.none() && (!only || s.with_game))
    }

    /// Whether a block in a window of its own belongs to a screen chosen for the game.
    pub fn floats_with_game(&self, block: &str) -> bool {
        let l = &self.settings.layout;
        l.find(block).is_some_and(|at| l.screens[at.0].with_game)
    }

    /// ScMon started the app with the game. What is chosen later counts from the next time on:
    /// nothing goes away while the player sets it up.
    pub fn start_with_game(&mut self) {
        self.presence.with_game = true;
        let screens = &self.settings.layout.screens;
        self.presence.chosen = screens
            .iter()
            .any(|s| s.with_game && s.detached && !s.places.none());
    }

    /// Started with the game, and the player chose screens for that: without the main window, and
    /// only their windows. Not in another profile without any; but still when the last of them
    /// was closed (it is in the main window then).
    fn chosen_only(&self) -> bool {
        crate::platform::HIDES_MAIN
            && self.presence.chosen
            && self.settings.layout.screens.iter().any(|s| s.with_game)
    }

    /// Whether only the windows chosen for the game are shown now: until the player opens the
    /// main window.
    pub fn only_with_game(&self) -> bool {
        self.chosen_only() && !self.presence.called && !self.editing
    }

    /// Whether the main window is to be there.
    fn main_wanted(&self, silent: Duration) -> bool {
        !(self.settings.without_main || self.chosen_only())
            || self.presence.called
            || self.editing
            || self.refused
            || !self.own_windows()
            || silent > WAIT
    }

    /// The main window was asked to close: whether it only goes away, and the app stays.
    fn hides_instead(&mut self, silent: Duration) -> bool {
        if self.presence.quit || !self.may_hide() {
            return false;
        }
        self.presence.called = false;
        self.editing = false;
        self.show_settings = false;
        // Something else still needs it (no answer from ScMon, no access): then it is the end.
        !self.main_wanted(silent)
    }

    /// Without a main window the one asked for can go again.
    pub fn may_hide(&self) -> bool {
        let without = self.settings.without_main || self.chosen_only();
        crate::platform::HIDES_MAIN && without && self.own_windows()
    }

    /// Once a frame, also while nothing is drawn.
    pub(crate) fn keep_presence(&mut self, ctx: &egui::Context) {
        if crate::MOBILE {
            return;
        }
        let now = Instant::now();
        if crate::platform::main_called() {
            self.presence.called = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            crate::platform::front(crate::APP_NAME);
        }
        let silent = match self.live.connected {
            true => {
                self.presence.silent = None;
                Duration::ZERO
            }
            false => now.duration_since(*self.presence.silent.get_or_insert(now)),
        };
        if ctx.input(|i| i.viewport().close_requested()) && self.hides_instead(silent) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        // Without access nothing is known of the telemetry: the player may be about to allow it.
        let asking = self.live.denied.is_some() || self.auth.is_some();
        if asking {
            self.presence.lost = None;
        } else if self.presence.with_game && !self.editing {
            let status = self.live.data::<SystemStatus>("system/status");
            let telemetry = status.filter(|_| self.live.connected);
            if self
                .presence
                .gone(telemetry.map(|s| s.telemetry_connected), now)
            {
                self.presence.quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if !crate::platform::HIDES_MAIN {
            return;
        }
        let hide = !self.main_wanted(silent);
        if hide || self.presence.hidden {
            crate::platform::hide_main(crate::APP_NAME, hide);
            // In front only when the user asked for it: else it would take the keyboard from
            // the game.
            if !hide && (self.presence.called || self.editing) {
                crate::platform::front(crate::APP_NAME);
            }
        }
        self.presence.hidden = hide;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Op;

    #[test]
    fn it_goes_once_the_telemetry_is_gone() {
        let mut p = Presence::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        assert!(!p.gone(Some(true), at(0)));
        assert!(!p.gone(Some(false), at(1)));
        assert!(!p.gone(Some(false), at(15)));
        // Back in time: counted anew.
        assert!(!p.gone(Some(true), at(18)));
        assert!(!p.gone(Some(false), at(30)));
        assert!(p.gone(Some(false), at(50)));
        // ScMon restarts: longer.
        assert!(!p.gone(None, at(51)));
        assert!(!p.gone(None, at(100)));
        assert!(p.gone(None, at(111)));
    }

    #[test]
    fn with_the_game_only_the_chosen_windows() {
        if !crate::platform::HIDES_MAIN {
            return;
        }
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = CoPilot::new(&cc, Default::default());
        let none = Duration::ZERO;
        let at = [0.0, 0.0, 800.0, 600.0];
        // Two on one display, the third in a window of its own.
        for op in [
            Op::Fill(0, at, at),
            Op::Fill(1, at, at),
            Op::Detach(2, true),
        ] {
            app.settings.layout.apply(op);
        }
        app.settings.layout.screens[0].places = Default::default();
        // Nothing chosen: all as ever, also when one is chosen meanwhile.
        app.start_with_game();
        assert!(app.main_wanted(none) && app.open_windows() == [true, false, true]);
        app.settings.layout.apply(Op::WithGame(1, true));
        assert!(app.main_wanted(none) && app.open_windows() == [true, false, true]);
        // The next time.
        app.start_with_game();
        assert!(!app.main_wanted(none) && app.only_with_game());
        assert_eq!(app.open_windows(), [false, true, false]);
        // The player opens the main window: all of it; and closes it again.
        app.presence.called = true;
        assert!(app.main_wanted(none));
        assert_eq!(app.open_windows(), [true, false, true]);
        assert!(app.hides_instead(none));
        assert_eq!(app.open_windows(), [false, true, false]);
        // A block of it in a window of its own comes too, one of another screen not.
        let block = |s: usize| app.settings.layout.screens[s].blocks().next().cloned();
        let (own, other) = (block(1).unwrap(), block(0).unwrap());
        assert!(app.floats_with_game(&own) && !app.floats_with_game(&other));
        // Closed: it is in the main window, the others stay away.
        app.apply_ops(vec![Op::Detach(1, false)]);
        assert!(app.main_wanted(none) && app.open_windows() == [false; 3]);
        // Until the player opens one there.
        app.apply_ops(vec![Op::Detach(1, true)]);
        assert!(app.main_wanted(none) && app.open_windows() == [true, false, true]);
        // Started by hand.
        app.presence = Presence::default();
        assert!(app.main_wanted(none) && app.open_windows() == [true, false, true]);
    }

    #[test]
    fn the_main_window_is_there_when_it_is_needed() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = CoPilot::new(&cc, Default::default());
        let none = Duration::ZERO;
        assert!(app.main_wanted(none));
        app.settings.without_main = true;
        assert!(app.main_wanted(none), "nothing else would be shown");
        app.settings.layout.apply(Op::Detach(0, true));
        assert!(!app.main_wanted(none));
        assert!(app.main_wanted(WAIT * 2), "ScMon does not answer");
        // Its last tick taken away: that window never opens.
        app.settings.layout.screens[0].places = crate::layout::Places::nowhere();
        assert!(app.main_wanted(none));
        app.settings.layout.screens[0].places = Default::default();
        app.presence.called = true;
        assert!(app.main_wanted(none));
        app.presence.called = false;
        app.editing = true;
        assert!(app.main_wanted(none));
        // Closed: it goes, unless something else needs it, then the app ends.
        if crate::platform::HIDES_MAIN {
            assert!(app.hides_instead(none));
            assert!(!app.editing);
            assert!(!app.hides_instead(WAIT * 2));
            app.presence.quit = true;
            assert!(!app.hides_instead(none));
        }
    }
}
