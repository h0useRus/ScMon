//! When the main window is there, and when the app goes by itself. ScMon starts the app for the
//! screens that open in windows of their own, or with the game: then these windows are all there
//! is until the user calls the main one, and the app closes once nothing is left to show.

use std::time::{Duration, Instant};

use eframe::egui;
use scmon_model::{RunAt, SystemStatus};

use crate::app::CoPilot;

/// So long a ScMon that has just answered may say that no game runs: it looks for it first.
const LOOKS: Duration = Duration::from_secs(5);
/// So long ScMon itself may be: it restarts after an update.
const NO_SCMON: Duration = Duration::from_secs(60);
/// So long nothing is shown at the start while there is no answer from ScMon.
const WAIT: Duration = Duration::from_secs(8);
/// So long the app stays with nothing to show.
const IDLE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Presence {
    /// Started by ScMon.
    pub with_game: bool,
    /// There was a game since.
    game: bool,
    /// The windows of the screens are enough: started by ScMon, or the main window was closed while
    /// they were there.
    behind: bool,
    /// The user closed the main window in this game.
    closed: bool,
    /// The user wants the main window now, though the setting is off for it.
    pub called: bool,
    /// The main window is hidden now.
    pub hidden: bool,
    /// The user quits: closing the main window is no hiding.
    pub quit: bool,
    /// The screens go out since then; after that the app closes.
    pub ends: Option<Instant>,
    /// Since when the app runs.
    began: Option<Instant>,
    /// Without a game since then, and whether ScMon says so.
    lost: Option<(Instant, bool)>,
    /// This ScMon has seen the game.
    seen: bool,
    /// Without an answer from ScMon since then.
    silent: Option<Instant>,
    /// Nothing is shown since then.
    idle: Option<Instant>,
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
    #[cfg(not(target_os = "android"))]
    pub fn start_by_scmon(&mut self, screens: bool) {
        self.presence.with_game = true;
        // With the game, or only for screens in windows of their own, perhaps without any.
        self.presence.game = !screens;
        self.presence.behind = screens;
    }

    /// It ran already for a screen when the game began with which the player wants it.
    fn game_began(&mut self) {
        self.presence.game = true;
        // One closed by hand does not come back when the game changes servers.
        self.presence.behind &= self.presence.closed;
    }

    /// Whether some screen has a window of its own, now or as soon as the player is in the world.
    fn own_windows(&self) -> bool {
        let soon = |b: usize| {
            let at = self.boards.list[b].body.run_at;
            self.presence.with_game && matches!(at, RunAt::GameStart | RunAt::WorldEnter)
        };
        (0..self.boards.list.len()).any(|b| self.has_window(b) && (self.boards.open(b) || soon(b)))
    }

    /// Whether some such window is there now.
    fn some_open(&self) -> bool {
        (0..self.boards.list.len()).any(|b| self.has_window(b) && self.boards.open(b))
    }

    /// Whether the main window is to be there. `silent`: so long without an answer.
    fn main_wanted(&self, silent: Duration) -> bool {
        if self.presence.ends.is_some() {
            return false;
        }
        let always = !(self.settings.without_main || self.presence.behind);
        if always || self.presence.called || self.editing || self.refused || silent > WAIT {
            return true;
        }
        // Come only for a screen whose display is off, it waits for that one.
        let waits = self.presence.with_game
            && (0..self.boards.list.len()).any(|b| self.boards.open(b) && self.display_missing(b));
        // Not before it is known which screens there are.
        self.boards.have.is_some() && !self.own_windows() && !waits
    }

    /// The main window was asked to close: whether it only goes away, and the app stays.
    fn hides_instead(&mut self, silent: Duration) -> bool {
        if self.presence.quit || !self.may_hide() {
            return false;
        }
        self.presence.behind = true;
        self.presence.closed = true;
        self.presence.called = false;
        self.editing = false;
        self.show_settings = false;
        // Something else still needs it (no answer from ScMon, no access): then it is the end.
        !self.main_wanted(silent)
    }

    /// The app can go on without the main window.
    pub fn may_hide(&self) -> bool {
        crate::platform::HIDES_MAIN && self.some_open()
    }

    /// Once a frame, also while nothing is drawn.
    pub(crate) fn keep_presence(&mut self, ctx: &egui::Context) {
        if crate::MOBILE {
            return;
        }
        let now = Instant::now();
        let began = *self.presence.began.get_or_insert(now);
        if crate::platform::main_called() {
            self.presence.called = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            crate::platform::front(crate::APP_NAME);
        }
        if crate::platform::with_game_called() {
            self.game_began();
        }
        // Connected, but without the screens, is as silent.
        let silent = match self.live.connected && self.boards.have.is_some() {
            true => {
                self.presence.silent = None;
                Duration::ZERO
            }
            false => now.duration_since(*self.presence.silent.get_or_insert(now)),
        };
        if ctx.input(|i| i.viewport().close_requested()) {
            let asks = self.editing && self.leave_asked(crate::editor::Leave::Close);
            if asks || self.hides_instead(silent) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        if self
            .presence
            .ends
            .is_some_and(|t| now.duration_since(t) > crate::crt::OFF)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.presence.ends.is_some() {
            ctx.request_repaint();
        } else if self.nothing_left(now) && now.duration_since(began) > IDLE {
            self.presence.quit = true;
            self.presence.ends = Some(now);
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

    /// Whether the app goes: the game it came with is left, or the main window is away, and no
    /// screen is open any more.
    fn nothing_left(&mut self, now: Instant) -> bool {
        // Without access nothing is known of the telemetry: the player may be about to allow it.
        if self.live.denied.is_some() || self.auth.is_some() {
            (self.presence.lost, self.presence.idle) = (None, None);
            return false;
        }
        let status = self.live.data::<SystemStatus>("system/status");
        let running = status
            .filter(|_| self.live.connected)
            .map(|s| s.game_running);
        self.presence.game |= running == Some(true);
        self.presence.closed &= running != Some(false);
        // Without a game there was none to leave, and the main window may be in use.
        let gone = self.presence.with_game
            && self.presence.gone(running, now)
            && (self.presence.game || self.presence.hidden);
        if self.editing || self.some_open() || self.windows.any() {
            self.presence.idle = None;
            return false;
        }
        if gone {
            return true;
        }
        // While the game runs the next screen may open at any time.
        if !self.presence.hidden || running != Some(false) {
            self.presence.idle = None;
            return false;
        }
        now.duration_since(*self.presence.idle.get_or_insert(now)) > IDLE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::tests::{body, now_open, with_boards};
    use crate::canvas::Canvas;
    use scmon_model::ScreenSource;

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

    fn app() -> CoPilot {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = CoPilot::new(&cc, Default::default());
        let c = Canvas::new([800.0, 600.0]);
        let tab = body("Tab", std::slice::from_ref(&c));
        let mut window = body("Window", &[c]);
        window.show_on(ScreenSource::Window, None);
        with_boards(&mut app, &[tab, window]);
        app
    }

    #[test]
    fn the_main_window_is_there_when_it_is_needed() {
        let mut app = app();
        let none = Duration::ZERO;
        now_open(&mut app, &["Tab"]);
        assert!(app.main_wanted(none));
        app.settings.without_main = true;
        assert!(app.main_wanted(none), "nothing else would be shown");
        now_open(&mut app, &["Tab", "Window"]);
        assert!(!app.main_wanted(none));
        assert!(app.main_wanted(WAIT * 2), "ScMon does not answer");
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

    #[test]
    fn started_by_scmon_the_windows_are_enough() {
        let mut app = app();
        let none = Duration::ZERO;
        app.start_by_scmon(false);
        now_open(&mut app, &["Window"]);
        assert!(app.main_wanted(none), "the player wants it with the game");
        app.start_by_scmon(true);
        app.game_began();
        assert!(app.main_wanted(none), "the game came after a screen");
        if crate::platform::HIDES_MAIN {
            assert!(app.hides_instead(none));
            app.game_began();
            assert!(!app.main_wanted(none), "closed by hand");
        }
        app.presence = Presence::default();
        app.start_by_scmon(true);
        // Nothing is known yet: no window that goes away again.
        let have = app.boards.have.take();
        assert!(!app.main_wanted(none));
        app.boards.have = have;
        // The window comes as soon as the game sends something.
        now_open(&mut app, &["Tab"]);
        assert!(!app.main_wanted(none));
        // Its display is off: nothing comes over the game instead.
        if !crate::platform::monitors().is_empty() {
            let b = app.boards.find("Window").unwrap();
            let far = Some([90_000, 0, 800, 600]);
            app.boards.list[b].body.show_on(ScreenSource::Monitor, far);
            now_open(&mut app, &["Window"]);
            assert!(!app.main_wanted(none));
        }
        // Only tabs: the main window has them.
        let b = app.boards.find("Window").unwrap();
        app.boards.list[b].body.show_on(ScreenSource::Tab, None);
        assert!(app.main_wanted(none));
    }

    #[test]
    fn it_goes_when_nothing_is_left() {
        let mut app = app();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let game = |app: &mut CoPilot, game_running: bool| {
            let status = SystemStatus {
                game_running,
                ..Default::default()
            };
            let status = serde_json::json!({"data": status, "meta": scmon_model::Meta::default()});
            app.live.connected = true;
            app.live.values.insert("system/status".into(), status);
        };
        // The main window was closed while a screen was open: it goes with the last one.
        app.presence.hidden = true;
        game(&mut app, true);
        now_open(&mut app, &["Window"]);
        assert!(!app.nothing_left(at(0)));
        now_open(&mut app, &[]);
        assert!(!app.nothing_left(at(20)), "the game may open one");
        game(&mut app, false);
        assert!(!app.nothing_left(at(21)) && app.nothing_left(at(27)));
        // With the main window it stays.
        app.presence.hidden = false;
        assert!(!app.nothing_left(at(40)) && !app.nothing_left(at(60)));
        // Come with the game it goes with it, but not before a screen that stays open.
        app.start_by_scmon(false);
        game(&mut app, true);
        assert!(!app.nothing_left(at(70)));
        game(&mut app, false);
        now_open(&mut app, &["Window"]);
        assert!(!app.nothing_left(at(71)));
        now_open(&mut app, &[]);
        assert!(app.nothing_left(at(72)));
        // Come for a screen without a game: the main window, once called, stays.
        app.presence = Presence::default();
        app.start_by_scmon(true);
        assert!(!app.nothing_left(at(80)) && !app.nothing_left(at(90)));
        app.presence.hidden = true;
        assert!(app.nothing_left(at(91)));
    }
}
