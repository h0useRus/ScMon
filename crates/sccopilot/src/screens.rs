//! The screens that are open in windows of their own. They go on and off like an old television
//! ([crt]); from one layer to another they fade.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Align2, CursorIcon, FontId, Id, Sense, Stroke, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};
use scmon_model::{ScreenMode, ScreenSource};

use crate::app::CoPilot;
use crate::crt;
use crate::fade::{self, Fade};
use crate::platform::Monitor;
use crate::settings;
use crate::ship::Do;

/// The windows, by the keys of their screens.
#[derive(Default)]
pub struct Windows {
    open: HashMap<String, Window>,
    last: u64,
}

struct Window {
    /// Its viewport.
    n: u64,
    /// So often it was drawn, and since when it is to be seen.
    drawn: u8,
    seen: Option<Instant>,
    /// It goes off since.
    ends: Option<Instant>,
    fade: Fade,
    /// As it was made.
    mode: Option<ScreenMode>,
}

impl Windows {
    /// `open`: the screens that are to be seen. The others go off, and then are gone.
    fn update(&mut self, open: &[String], now: Instant) {
        for (key, w) in &mut self.open {
            match open.contains(key) {
                true if w.ends.take().is_some() => w.seen = Some(now),
                true => {}
                false => _ = w.ends.get_or_insert(now),
            }
        }
        self.open
            .retain(|_, w| w.ends.is_none_or(|t| now.duration_since(t) < crt::OFF));
        for key in open {
            if !self.open.contains_key(key) {
                self.last += 1;
                let w = Window {
                    n: self.last,
                    drawn: 0,
                    seen: None,
                    ends: None,
                    fade: Fade::default(),
                    mode: None,
                };
                self.open.insert(key.clone(), w);
            }
        }
    }

    /// Whether one is there, or still goes off.
    pub fn any(&self) -> bool {
        !self.open.is_empty()
    }

    /// The window of a screen is made anew: the system takes the place of a new one only.
    pub fn renew(&mut self, key: &str) {
        self.open.remove(key);
    }

    /// A window with a title bar that is to have none, or the other way round, is made anew: one
    /// changed while it is there keeps the size of before.
    fn has_mode(&mut self, key: &str, mode: ScreenMode) -> bool {
        let same = (self.open.get_mut(key))
            .is_some_and(|w| w.ends.is_some() || *w.mode.get_or_insert(mode) == mode);
        if !same {
            self.renew(key);
        }
        same
    }

    /// Before it is drawn again: whether it may be seen. A new window is white until its first
    /// picture is there, so it comes only with that.
    fn ready(&mut self, key: &str, now: Instant) -> bool {
        let Some(w) = self.open.get_mut(key) else {
            return false;
        };
        w.drawn = w.drawn.saturating_add(1);
        if w.seen.is_none() && (w.drawn > 2 || !crate::platform::HIDES_MAIN) {
            w.seen = Some(now);
        }
        w.seen.is_some()
    }

    /// The window of a screen.
    pub fn of(&self, key: &str) -> Option<egui::ViewportId> {
        let n = self.open.get(key)?.n;
        Some(egui::ViewportId::from_hash_of(("sccopilot-screen", n)))
    }

    /// How far it is with going on, or off, also when the app `ends`; `None`: it is just there.
    fn phase(&self, key: &str, ends: Option<Instant>, now: Instant) -> Option<crt::Phase> {
        let part =
            |t: Instant, whole: Duration| now.duration_since(t).as_secs_f32() / whole.as_secs_f32();
        let w = self.open.get(key)?;
        if let Some(t) = w.ends.or(ends) {
            return Some(crt::Phase::Off(part(t, crt::OFF).min(1.0)));
        }
        let k = w.seen.map_or(0.0, |t| part(t, crt::ON));
        (k < 1.0).then_some(crt::Phase::On(k))
    }
}

/// A display and how large a window on it is, in points and there in pixels.
fn on_display(m: &Monitor, mode: ScreenMode, size: [f32; 2], zoom: f32) -> [f32; 4] {
    let k = zoom * m.scale;
    let [x, y, w, h] = m.rect;
    if mode == ScreenMode::BorderlessFullscreen {
        return m.rect.map(|v| v / k);
    }
    // In its middle, not larger than it.
    let by = (w / size[0]).min(h / size[1]).min(1.0);
    let [sw, sh] = size.map(|v| v * by);
    [x + (w - sw) / 2.0, y + (h - sh) / 2.0, sw, sh].map(|v| v / k)
}

impl CoPilot {
    /// The display of a screen that is on one; `None`: it is not connected.
    fn display_of(&self, b: usize) -> Option<Monitor> {
        let wanted = self.boards.list.get(b)?.body.monitor;
        let all = crate::platform::monitors();
        // Where the displays are not known the screen's word counts.
        if all.is_empty() {
            let rect = wanted.unwrap_or([0, 0, 1920, 1080]).map(|v| v as f32);
            return Some(Monitor { rect, scale: 1.0 });
        }
        let is = |m: &Monitor| match wanted {
            Some(w) => m.rect.map(|v| v.round() as i32) == w,
            None => m.rect[0] == 0.0 && m.rect[1] == 0.0,
        };
        all.into_iter().find(is)
    }

    /// The display with the main window, or where it was last: a window of no display opens there,
    /// not wherever the system likes it, which is over the game.
    fn main_display(&self, zoom: f32) -> Option<Monitor> {
        let [x, y, w, h] = self.settings.window?;
        let middle = [x + w / 2.0, y + h / 2.0];
        let has = |m: &Monitor| {
            let k = zoom * m.scale;
            (0..2).all(|i| (m.rect[i]..m.rect[i] + m.rect[i + 2]).contains(&(middle[i] * k)))
        };
        crate::platform::monitors().into_iter().find(has)
    }

    /// A screen for a display that is not connected now.
    pub(crate) fn display_missing(&self, b: usize) -> bool {
        let on_one = |b: &crate::boards::Board| b.body.source == ScreenSource::Monitor;
        self.boards.here
            && self.boards.list.get(b).is_some_and(on_one)
            && self.display_of(b).is_none()
    }

    /// Whether a screen's window can be there.
    pub(crate) fn has_window(&self, b: usize) -> bool {
        self.boards.here
            && self.boards.list.get(b).is_some_and(|b| b.in_window())
            && !self.display_missing(b)
    }

    pub fn block_name(&self, id: &str) -> String {
        self.tr(crate::layout::block_key(id))
    }

    /// Draws one block.
    pub(crate) fn block(&mut self, id: &str, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        match id {
            "warning-lamps" => self.warning_lamps(ui),
            "main-actions" => self.main_actions(ui, todo),
            "session-info" => self.session_info(ui),
            "live-charts" => self.live_charts(ui),
            "shard-stats" => self.shard_stats(ui),
            "character-actions" => self.character_actions(ui, todo),
            "emotes" => self.emotes(ui, todo),
            _ => {}
        }
    }

    /// The screens in their own windows.
    pub fn screen_windows(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let all = 0..self.boards.list.len();
        let open: Vec<String> = all
            .filter(|b| self.boards.open(*b) && self.has_window(*b))
            .map(|b| self.boards.list[b].key.clone())
            .collect();
        self.windows.update(&open, now);
        let main = self.tr("main-window");
        let tips = [
            self.tr("window-on-top"),
            self.tr("fullscreen"),
            self.tr("screen-close"),
        ];
        // Our windows are found by their titles: another one of a name gets a number.
        let names = numbered(self.boards.list.iter().map(|b| b.body.name.clone()));
        let mut ops = Vec::new();
        let mut close = None;
        for (b, name) in names.iter().enumerate() {
            let (key, file) = (
                self.boards.list[b].key.clone(),
                self.boards.list[b].file.clone(),
            );
            let Some(vid) = self.windows.of(&key) else {
                continue;
            };
            let body = &self.boards.list[b].body;
            let (mode, size, source) = (body.mode, body.size, body.source);
            if !self.windows.has_mode(&key, mode) {
                ctx.request_repaint();
                continue;
            }
            let own = self
                .settings
                .windows
                .get(&file)
                .cloned()
                .unwrap_or_default();
            let on_top = own
                .on_top
                .or(body.on_top)
                .unwrap_or(self.settings.always_on_top);
            // Without a title bar it is moved by dragging it anywhere.
            let bare = mode != ScreenMode::Windowed;
            let display = self
                .display_of(b)
                .filter(|_| source == ScreenSource::Monitor);
            let place = own.rect.or_else(|| {
                let zoom = ctx.zoom_factor();
                let m = match source {
                    ScreenSource::Monitor => display.clone(),
                    _ => self.main_display(zoom),
                };
                Some(on_display(&m?, mode, size, zoom))
            });
            // The window that fills a display is put there, wherever Windows moves it meanwhile.
            let fills = mode == ScreenMode::BorderlessFullscreen && own.rect.is_none();
            let display = display.filter(|_| fills).map(|m| m.rect);
            let title = format!("SC Co-Pilot · {name}");
            let mut v = egui::ViewportBuilder::default()
                .with_title(title.clone())
                // It may fill a small display.
                .with_min_inner_size([100.0, 100.0])
                // One that opens because of the game leaves that the keyboard.
                .with_active(false)
                .with_icon(crate::window_icon());
            v = match place {
                Some([x, y, w, h]) => v.with_position([x, y]).with_inner_size([w, h]),
                None => v.with_inner_size(size),
            };
            // A window of no display that is to be as large as one.
            let full = fills && source == ScreenSource::Window;
            if full || self.full_windows.contains(&key) {
                v = v.with_fullscreen(true);
            }
            v = v.with_window_level(level(on_top)).with_decorations(!bare);
            let ready = self.windows.ready(&key, now);
            v = v.with_visible(ready);
            if !ready {
                ctx.request_repaint();
            }
            let phase = self.windows.phase(&key, self.presence.ends, now);
            // The one that is edited as the player will see it.
            let edited = self.edited_at().filter(|at| at.b == b);
            let want = edited.unwrap_or_else(|| self.boards.shown(b));
            let (at, veil) = match self.windows.open.get_mut(&key) {
                Some(w) => {
                    let at_once = edited.is_some() || w.fade.is_new();
                    w.fade.follow(&self.boards, want, at_once)
                }
                None => (want, 0.0),
            };
            // Moved off its display by hand, or about to be: not put back there.
            let mut held = self.by_hand.as_ref().is_some_and(|h| h.0 == key);
            ctx.show_viewport_immediate(vid, v, |root, _| {
                let page = egui::Frame::new().fill(sc_ui::col::bg());
                egui::CentralPanel::default().frame(page).show(root, |ui| {
                    if drag_window(ui, bare, ("drag-screen", &key)) {
                        self.by_hand = Some((key.clone(), None));
                    }
                    let editing = std::mem::take(&mut self.editing);
                    if self.canvas_ui(ui, at, bare, &mut ops) {
                        self.by_hand = Some((key.clone(), None));
                    }
                    self.editing = editing;
                    fade::draw(ui, veil);
                });
                if let Some(phase) = phase {
                    crt::draw(root.ctx(), root.ctx().content_rect(), phase);
                }
                let main_tip = self.presence.hidden.then_some(main.as_str());
                let did = pin(root, ("pin-screen", &key), [on_top, bare], &tips, main_tip);
                if did.pinned {
                    let w = self.settings.windows.entry(file.clone()).or_default();
                    w.on_top = Some(!on_top);
                    settings::save(&self.settings);
                }
                if did.resized {
                    self.by_hand = Some((key.clone(), None));
                }
                // Position of the outer frame, size of the inside: what the builder takes back
                // (an outer size given as the inner one grows the window by its frame each run).
                let (asked, fullscreen, f11, outer, inner, released) = root.input(|i| {
                    (
                        i.viewport().close_requested(),
                        i.viewport().fullscreen.unwrap_or(false),
                        i.key_pressed(egui::Key::F11),
                        i.viewport().outer_rect,
                        i.viewport().inner_rect,
                        i.pointer.any_released(),
                    )
                });
                if fullscreen && !full {
                    self.full_windows.insert(key.clone());
                } else {
                    self.full_windows.remove(&key);
                }
                if asked || did.closed {
                    self.full_windows.remove(&key);
                    close = Some(b);
                }
                if f11 {
                    root.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                }
                if let Some((o, r)) = outer.zip(inner) {
                    let w = [o.min.x, o.min.y, r.width(), r.height()];
                    // Not by a mere click, which starts a drag too.
                    let mut free = display.is_none();
                    if let Some((_, start)) = self.by_hand.as_mut().filter(|h| h.0 == key) {
                        let start = *start.get_or_insert(w);
                        free |= (0..4).any(|i| (w[i] - start[i]).abs() > 2.0);
                        if !root.input(|i| i.pointer.any_down()) {
                            self.by_hand = None;
                        }
                    }
                    let moved = place.is_none_or(|p| (0..4).any(|i| (w[i] - p[i]).abs() > 2.0));
                    if moved && !fullscreen && free && released {
                        let own = self.settings.windows.entry(file.clone()).or_default();
                        own.rect = Some(w);
                        settings::save(&self.settings);
                    }
                }
            });
            held |= self.by_hand.as_ref().is_some_and(|h| h.0 == key);
            self.window_border(&title, [on_top, bare], display.filter(|_| !held));
        }
        if let Some(b) = close {
            self.open_board(b, false);
        }
        self.apply_ops(ops);
    }

    /// A window without a title bar has no thin border either, which Windows draws around it
    /// (said once per change, and until the window exists); one above all others does not take the
    /// keyboard, and stays on the `display` it fills.
    fn window_border(&mut self, title: &str, [on_top, bare]: [bool; 2], display: Option<[f32; 4]>) {
        self.windows_shown.insert(title.to_string());
        if self.borderless.get(title) != Some(&bare) && crate::platform::borderless(title, bare) {
            self.borderless.insert(title.to_string(), bare);
        }
        // A click or a tap on a pinned window leaves the keyboard to the game. Said again now and
        // then: a change of the window (its place, its level) takes that back.
        let passive = on_top;
        let told = self.passive.get(title);
        if told.is_none_or(|(p, at)| *p != passive || at.elapsed().as_millis() > 500) {
            if !crate::platform::passive(title, passive) {
                return;
            }
            // One that is switched off is waited for.
            if let Some(at) = display
                && crate::platform::monitors().iter().any(|m| m.rect == at)
            {
                crate::platform::place(title, at);
            }
            self.passive
                .insert(title.to_string(), (passive, Instant::now()));
        }
    }
}

/// The names with a number after each one that was there before, so that no two are the same.
fn numbered(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let mut own = name.clone();
        let mut n = 1;
        while out.contains(&own) {
            n += 1;
            own = format!("{name} ({n})");
        }
        out.push(own);
    }
    out
}

fn level(on_top: bool) -> egui::WindowLevel {
    if on_top {
        egui::WindowLevel::AlwaysOnTop
    } else {
        egui::WindowLevel::Normal
    }
}

/// What the buttons in a window's corner were used for.
#[derive(Default)]
struct Did {
    pinned: bool,
    resized: bool,
    closed: bool,
}

/// The always-on-top pin in a window's top right corner. A window without a title bar (`bare`) has
/// its close button there too; it moves by dragging it anywhere (see [drag_window]), a grip in the
/// bottom right corner resizes it.
fn pin(
    ctx: &egui::Context,
    key: impl std::hash::Hash + std::fmt::Debug,
    [on, bare]: [bool; 2],
    [tip, full_tip, close_tip]: &[String; 3],
    main_tip: Option<&str>,
) -> Did {
    let mut did = Did::default();
    // Only while the mouse is over the window: a pinned display stays clean.
    if !ctx.input(|i| i.pointer.has_pointer()) {
        return did;
    }
    let id = Id::unique(key);
    egui::Area::new(id)
        .anchor(Align2::RIGHT_TOP, vec2(-4.0, 4.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                // A pinned window does not get the keyboard, so not F11 either.
                let full = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
                let (a, b) = (icon::CORNERS_IN, icon::CORNERS_OUT);
                if (on || bare || full) && icon_toggle(ui, a, b, full, full_tip) {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                }
                did.pinned = pin_button(ui, on, tip);
                if let Some(tip) = main_tip
                    && icon_toggle(ui, icon::HOUSE, icon::HOUSE, false, tip)
                {
                    crate::platform::ask_main();
                }
                did.closed = bare && icon_toggle(ui, icon::X, icon::X, false, close_tip);
            });
        });
    if bare {
        egui::Area::new(id.with("grip"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-2.0, -2.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::drag());
                let resp = resp.on_hover_cursor(CursorIcon::ResizeNwSe);
                if resp.drag_started() {
                    did.resized = true;
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::BeginResize(
                            egui::viewport::ResizeDirection::SouthEast,
                        ));
                }
                let c = if resp.hovered() {
                    col::text()
                } else {
                    col::muted()
                };
                for d in [4.0, 9.0, 14.0] {
                    ui.painter().line_segment(
                        [
                            pos2(r.right() - d, r.bottom()),
                            pos2(r.right(), r.bottom() - d),
                        ],
                        Stroke::new(1.0, c),
                    );
                }
            });
    }
    did
}

/// In a window without a title bar (`on`): dragging anywhere the content does not take moves
/// it; returns whether that begins. Call before drawing the content, so its own widgets stay on
/// top.
pub(crate) fn drag_window(
    ui: &mut egui::Ui,
    on: bool,
    key: impl std::hash::Hash + std::fmt::Debug,
) -> bool {
    if on {
        let resp = ui.interact(ui.max_rect(), Id::unique(key), Sense::drag());
        // The left button only: a right click stays a click (it turns an MFD's page). Never by a
        // finger: one that slips on a touch screen must not take the window along.
        let finger = ui.input(|i| i.any_touches());
        if resp.drag_started_by(egui::PointerButton::Primary) && !finger {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            return true;
        }
    }
    false
}

fn pin_button(ui: &mut egui::Ui, on: bool, tip: &str) -> bool {
    icon_toggle(ui, icon::PUSH_PIN, icon::PUSH_PIN_SLASH, on, tip)
}

/// A small icon button that is lit while `on`.
fn icon_toggle(ui: &mut egui::Ui, glyph_on: &str, glyph_off: &str, on: bool, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let resp = resp.on_hover_text(tip);
    let hot = resp.hovered();
    if on || hot {
        ui.painter().skin_fill(r, 3.0, col::deep());
    }
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        if on { glyph_on } else { glyph_off },
        FontId::proportional(14.0),
        if on {
            col::glow()
        } else if hot {
            col::text()
        } else {
            col::muted().gamma_multiply(0.6)
        },
    );
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_go_on_and_off_slowly() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let open = ["a".to_string(), "b".to_string()];
        let mut w = Windows::default();
        w.update(&open[..1], at(0));
        // Drawn before it is seen, and only then it goes on.
        if crate::platform::HIDES_MAIN {
            assert!(!w.ready("a", at(0)) && !w.ready("a", at(200)));
            assert_eq!(w.phase("a", None, at(200)), Some(crt::Phase::On(0.0)));
        }
        assert!(w.ready("a", at(300)));
        let on = w.phase("a", None, at(400));
        assert!(matches!(on, Some(crt::Phase::On(_))));
        assert_eq!(w.phase("a", None, at(2000)), None);
        // One more: a window of its own.
        w.update(&open, at(3000));
        assert!(w.of("a") != w.of("b") && w.phase("a", None, at(3010)).is_none());
        // Closed: it goes off, and is gone after that.
        w.update(&open[1..], at(4000));
        let off = w.phase("a", None, at(4100));
        assert!(matches!(off, Some(crt::Phase::Off(k)) if k > 0.1));
        w.update(&open[1..], at(4200));
        assert!(w.of("a").is_some());
        w.update(&open[1..], at(4500));
        assert!(w.of("a").is_none() && w.any());
        // Opened again while it goes off: the same window goes on.
        let before = w.of("b");
        w.update(&[], at(5000));
        w.update(&open[1..], at(5100));
        assert_eq!(w.of("b"), before);
        let on = w.phase("b", None, at(5200));
        assert!(matches!(on, Some(crt::Phase::On(_))));
        // All of them with the app.
        let off = w.phase("b", Some(at(9000)), at(9100));
        assert!(matches!(off, Some(crt::Phase::Off(_))));
    }

    #[test]
    fn a_window_without_a_title_bar_has_its_x() {
        let tips = ["pin", "full", "close"].map(String::from);
        for (bare, closes) in [(true, true), (false, false)] {
            let ctx = egui::Context::default();
            let at = pos2(400.0 - 15.0, 15.0);
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let moved = egui::Event::PointerMoved(at);
            let mut closed = false;
            for events in [
                vec![moved.clone()],
                vec![moved.clone()],
                vec![moved, button(true)],
                vec![button(false)],
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(400.0, 300.0),
                    )),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    closed |= pin(ui.ctx(), "w", [true, bare], &tips, None).closed;
                });
                out.textures_delta.clear();
            }
            assert_eq!(closed, closes);
        }
    }

    #[test]
    fn a_window_on_a_display() {
        let m = Monitor {
            rect: [-2000.0, 100.0, 2000.0, 1000.0],
            scale: 1.25,
        };
        let full = on_display(&m, ScreenMode::BorderlessFullscreen, [10.0, 10.0], 1.0);
        assert_eq!(full, [-1600.0, 80.0, 1600.0, 800.0]);
        let some = on_display(&m, ScreenMode::Borderless, [1000.0, 500.0], 1.0);
        assert_eq!(some, [-1200.0, 280.0, 800.0, 400.0]);
        // Too large: to scale.
        let some = on_display(&m, ScreenMode::Windowed, [4000.0, 1000.0], 1.0);
        assert_eq!(some, [-1600.0, 280.0, 1600.0, 400.0]);
    }
}
