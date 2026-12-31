//! When the main window is there, and when the app goes by itself: without a main window only the
//! screens in windows of their own are shown, until something needs it or the user calls it;
//! started by ScMon with the game, the app closes once the player has left the game.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use eframe::egui;
use scmon_model::SystemStatus;

use crate::app::CoPilot;
use crate::layout::Screen;

/// So long a ScMon that has just answered may say that no game runs: it looks for it first.
const LOOKS: Duration = Duration::from_secs(5);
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
    /// Besides them, the screens and blocks whose windows the player opened since.
    pub extra: HashSet<String>,
    /// The user wants the main window now, though the setting is off for it.
    pub called: bool,
    /// The main window is hidden now.
    pub hidden: bool,
    /// The user quits: closing the main window is no hiding.
    pub quit: bool,
    /// The screens go out since then; after that the app closes.
    pub ends: Option<Instant>,
    /// Without a game since then, and whether ScMon says so.
    lost: Option<(Instant, bool)>,
    /// This ScMon has seen the game.
    seen: bool,
    /// Without an answer from ScMon since then.
    silent: Option<Instant>,
}

impl Presence {
    /// Whether the player has left the game. `running`: what ScMon says, `None` without one. The
    /// telemetry alone may be away: the game loads, or is in its menu.
    fn gone(&mut self, running: Option<bool>, now: Instant) -> bool {
        self.seen = running.is_some() && (self.seen || running == Some(true));
        if running == Some(true) {
            self.lost = None;
            return false;
        }
        let told = running.is_some();
        if told && self.seen {
            return true;
        }
        // The time without ScMon does not count for the game's.
        let (since, _) = *self.lost.get_or_insert((now, told));
        if self.lost.is_some_and(|(_, t)| t != told) {
            self.lost = Some((now, told));
            return false;
        }
        now.duration_since(since) >= if told { LOOKS } else { NO_SCMON }
    }
}

impl CoPilot {
    /// Whether some screen or block has a window of its own, for wherever the player is.
    fn own_windows(&self) -> bool {
        let l = &self.settings.layout;
        let screen = |s: &Screen| s.detached && s.can_show() && self.screen_comes(s);
        l.floating.iter().any(|f| self.block_comes(&f.id)) || l.screens.iter().any(screen)
    }

    /// Whether a screen's window may be there: with the game only those chosen for it, and what
    /// the player opened since. The main window changes nothing of that, there or not.
    pub fn screen_comes(&self, s: &Screen) -> bool {
        !self.chosen_only() || s.with_game || self.presence.extra.contains(&s.id)
    }

    /// The same of a block in a window of its own: it comes with its screen.
    pub fn block_comes(&self, block: &str) -> bool {
        let l = &self.settings.layout;
        let screen = l.find(block).map(|at| &l.screens[at.0]);
        !self.chosen_only()
            || self.presence.extra.contains(block)
            || screen.is_some_and(|s| s.with_game)
    }

    /// The player opens a screen's or a block's window from the main one: it is to be seen,
    /// whatever was chosen for the game, and the main window stays.
    pub fn open_too(&mut self, id: String) {
        if self.chosen_only() {
            self.presence.extra.insert(id);
            self.presence.called = true;
        }
    }

    /// Whether some screen chosen for the game can be there.
    fn some_chosen(&self) -> bool {
        let chosen = |s: &Screen| s.with_game && s.detached && s.can_show();
        self.settings.layout.screens.iter().any(chosen)
    }

    /// ScMon started the app with the game. What is chosen later counts from the next time on, or
    /// once the main window is closed: nothing goes away while the player sets it up.
    pub fn start_with_game(&mut self) {
        self.presence.with_game = true;
        self.presence.chosen = self.some_chosen();
    }

    /// Only the windows of the screens chosen for the game, and no main window. Not in another
    /// profile without any; but still when the last of them was closed (it is in the main window
    /// then).
    fn chosen_only(&self) -> bool {
        crate::platform::HIDES_MAIN
            && self.presence.chosen
            && self.settings.layout.screens.iter().any(|s| s.with_game)
    }

    /// The game runs, as ScMon says.
    fn game_runs(&self) -> bool {
        let status = self.live.data::<SystemStatus>("system/status");
        self.live.connected && status.is_some_and(|s| s.game_running)
    }

    /// Whether the main window is to be there.
    fn main_wanted(&self, silent: Duration) -> bool {
        if self.presence.ends.is_some() {
            return false;
        }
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
        // Started by hand, or chosen since: while the game runs the chosen screens stay, and go
        // with the game.
        if !self.settings.without_main && !self.chosen_only() {
            self.start_with_game();
        }
        self.presence.called = false;
        self.editing = false;
        self.show_settings = false;
        // Something else still needs it (no answer from ScMon, no access): then it is the end.
        !self.main_wanted(silent)
    }

    /// Without a main window the one asked for can go again.
    pub fn may_hide(&self) -> bool {
        let without = self.settings.without_main
            || self.chosen_only()
            || self.game_runs() && self.some_chosen();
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
        if self
            .presence
            .ends
            .is_some_and(|t| now.duration_since(t) > crate::crt::OFF)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.presence.ends.is_some() {
            ctx.request_repaint();
        }
        // Without access nothing is known of the telemetry: the player may be about to allow it.
        let asking = self.live.denied.is_some() || self.auth.is_some();
        if asking {
            self.presence.lost = None;
        } else if self.presence.with_game && !self.editing && !self.presence.ends.is_some() {
            let status = self.live.data::<SystemStatus>("system/status");
            let status = status.filter(|_| self.live.connected);
            if self.presence.gone(status.map(|s| s.game_running), now) {
                self.presence.quit = true;
                self.presence.ends = Some(now);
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
    fn it_goes_once_the_game_is_left() {
        let mut p = Presence::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        // At once.
        assert!(!p.gone(Some(true), at(0)));
        assert!(!p.gone(Some(true), at(500)));
        assert!(p.gone(Some(false), at(501)));
        // ScMon restarts: longer, and it looks for the game first.
        assert!(!p.gone(Some(true), at(600)));
        assert!(!p.gone(None, at(601)));
        assert!(!p.gone(None, at(650)));
        assert!(!p.gone(Some(false), at(651)));
        assert!(!p.gone(Some(true), at(652)));
        assert!(!p.gone(None, at(700)));
        assert!(p.gone(None, at(761)));
        let mut p = Presence::default();
        assert!(!p.gone(Some(false), at(0)) && !p.gone(Some(false), at(4)));
        assert!(p.gone(Some(false), at(6)));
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
        assert!(!app.main_wanted(none));
        assert_eq!(app.open_windows(), [false, true, false]);
        // The player opens the main window and closes it again: they stay as they are.
        app.presence.called = true;
        assert!(app.main_wanted(none));
        assert_eq!(app.open_windows(), [false, true, false]);
        assert!(app.hides_instead(none));
        assert!(!app.main_wanted(none));
        assert_eq!(app.open_windows(), [false, true, false]);
        // One more opened from it stays too.
        app.open_too(app.settings.layout.screens[2].id.clone());
        assert!(app.main_wanted(none) && app.hides_instead(none));
        assert_eq!(app.open_windows(), [false, true, true]);
        app.presence.extra.clear();
        // A block of it in a window of its own comes too, one of another screen not.
        let block = |s: usize| app.settings.layout.screens[s].blocks().next().cloned();
        let (own, other) = (block(1).unwrap(), block(0).unwrap());
        assert!(app.block_comes(&own) && !app.block_comes(&other));
        // Closed: it is in the main window, the others stay away.
        app.apply_ops(vec![Op::Detach(1, false)]);
        assert!(app.main_wanted(none) && app.open_windows() == [false; 3]);
        // Until the player opens one there.
        app.apply_ops(vec![Op::Detach(1, true)]);
        assert!(app.main_wanted(none), "it was there");
        assert_eq!(app.open_windows(), [false, true, false]);
        // Started by hand: the main window closes the app, but not while the game runs.
        app.presence = Presence::default();
        assert!(app.main_wanted(none) && app.open_windows() == [true, false, true]);
        assert!(!app.hides_instead(none));
        let status = SystemStatus {
            game_running: true,
            ..Default::default()
        };
        let status = serde_json::json!({"data": status, "meta": scmon_model::Meta::default()});
        app.live.connected = true;
        app.live.values.insert("system/status".into(), status);
        assert!(app.hides_instead(none) && app.presence.with_game);
        assert!(!app.main_wanted(none));
        assert_eq!(app.open_windows(), [false, true, false]);
        // It ends: without the main window.
        app.presence.called = true;
        app.presence.ends = Some(Instant::now());
        assert!(!app.main_wanted(none));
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
