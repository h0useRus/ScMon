//! The user's screens: their changes, the editor's bar, and those opened in windows of their own.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Align2, CursorIcon, FontId, Id, RichText, Sense, Stroke, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};

use crate::app::CoPilot;
use crate::canvas::{BUILT_IN, Canvas, Edit, is_emergency};
use crate::crt;
use crate::layout::{self, Op};
use crate::settings;
use crate::ship::Do;
use crate::undo::Changes;

/// The windows of the screens. A screen that comes in place of another on the same display takes
/// over its window: closing one and opening another flashes. With the game they go on and off
/// like an old television ([crt]).
#[derive(Default)]
pub struct Windows {
    open: HashMap<String, Window>,
    last: u64,
    /// Since the app began.
    began: Option<Instant>,
}

struct Window {
    /// Its viewport.
    n: u64,
    /// The display it fills.
    display: Option<[f32; 4]>,
    /// One of the first, opened with the game: it goes on slowly.
    slow: bool,
    /// So often it was drawn, and since when it is to be seen.
    drawn: u8,
    seen: Option<Instant>,
}

/// So long after its start the app's first windows are those that come with the game.
const BEGINS: Duration = Duration::from_secs(15);

impl Windows {
    /// `open`: the screens that are to be seen, with the display each fills. `with_game`: the
    /// game started the app, the first windows go on slowly.
    fn update<'a>(
        &mut self,
        open: impl Iterator<Item = (&'a String, Option<[f32; 4]>)>,
        with_game: bool,
        now: Instant,
    ) {
        // Not the first one much later, opened by hand.
        let began = *self.began.get_or_insert(now);
        let slow = with_game && self.last == 0 && now.duration_since(began) < BEGINS;
        let mut old = std::mem::take(&mut self.open);
        let (stay, new): (Vec<_>, Vec<_>) = open.partition(|(id, _)| old.contains_key(*id));
        for (id, display) in stay {
            if let Some(w) = old.remove(id) {
                self.open.insert(id.clone(), Window { display, ..w });
            }
        }
        for (id, display) in new {
            let gone = old
                .iter()
                .find(|(_, w)| display.is_some() && w.display == display)
                .map(|(id, _)| id.clone());
            let w = match gone.and_then(|id| old.remove(&id)) {
                Some(w) => w,
                None => {
                    self.last += 1;
                    let n = self.last;
                    Window {
                        n,
                        display,
                        slow,
                        drawn: 0,
                        seen: None,
                    }
                }
            };
            self.open.insert(id.clone(), w);
        }
    }

    /// Before it is drawn again: whether it may be seen. A new window is white until its first
    /// picture is there, so it comes only with that.
    fn ready(&mut self, id: &str, now: Instant) -> bool {
        let Some(w) = self.open.get_mut(id) else {
            return false;
        };
        w.drawn = w.drawn.saturating_add(1);
        if w.seen.is_none() && (w.drawn > 2 || !crate::platform::HIDES_MAIN) {
            w.seen = Some(now);
        }
        w.seen.is_some()
    }

    /// The window of an open screen.
    pub fn of(&self, id: &str) -> Option<egui::ViewportId> {
        let n = self.open.get(id)?.n;
        Some(egui::ViewportId::from_hash_of(("sccopilot-screen", n)))
    }

    /// How far it is with going on, or off when the app `ends`; `None`: it is just there.
    fn phase(&self, id: &str, ends: Option<Instant>, now: Instant) -> Option<crt::Phase> {
        let part =
            |t: Instant, whole: Duration| now.duration_since(t).as_secs_f32() / whole.as_secs_f32();
        if let Some(t) = ends {
            return Some(crt::Phase::Off(part(t, crt::OFF).min(1.0)));
        }
        let w = self.open.get(id).filter(|w| w.slow)?;
        let k = w.seen.map_or(0.0, |t| part(t, crt::ON));
        (k < 1.0).then_some(crt::Phase::On(k))
    }
}

impl CoPilot {
    /// A screen's display name.
    pub fn screen_name(&self, si: usize) -> String {
        let Some(s) = self.settings.layout.screens.get(si) else {
            return String::new();
        };
        if !s.name.is_empty() {
            s.name.clone()
        } else if let Some(k) = s.builtin_key() {
            self.tr(k)
        } else {
            format!(
                "{} {}",
                self.tr("screen-new"),
                &s.id["screen-".len().min(s.id.len())..]
            )
        }
    }

    /// The names of all, two of the same name with numbers.
    pub fn screen_names(&self) -> Vec<String> {
        numbered((0..self.settings.layout.screens.len()).map(|si| self.screen_name(si)))
    }

    pub fn block_name(&self, id: &str) -> String {
        self.tr(layout::block_key(id))
    }

    /// Applies layout changes and saves them.
    pub fn apply_ops(&mut self, mut ops: Vec<Op>) {
        let shown_id = self
            .settings
            .layout
            .screens
            .get(self.screen)
            .map(|s| s.id.clone());
        if ops.is_empty() {
            return;
        }
        // A built-in screen renamed to its own name keeps it translated.
        for op in &mut ops {
            if let Op::Rename(si, name) = op
                && let Some(key) = self.settings.layout.screens.get(*si)
                && let Some(key) = key.builtin_key()
                && *name == self.tr(key)
            {
                name.clear();
            }
        }
        let mut changed = false;
        let count = self.settings.layout.screens.len();
        let (before, part) = (self.settings.layout.clone(), Changes::part_of(&ops));
        // Asked for now, not when the player needs it. A phone asks for its own.
        let emergency = |op: &Op| matches!(op, Op::Canvas(_, Edit::Add(k, _)) if is_emergency(k));
        let emergency = before.device.is_none() && ops.iter().any(emergency);
        for op in ops {
            let canvas = matches!(op, Op::AddCanvas(..));
            // Chosen anew where each is shown: what was used where before no longer counts.
            if matches!(op, Op::Show(..)) {
                self.tabs.clear();
            }
            // A window opened from the main one: it is to be seen, whatever was chosen for the
            // game.
            let opened = match &op {
                Op::Detach(si, true) | Op::Fill(si, ..) => {
                    let s = self.settings.layout.screens.get(*si);
                    s.map(|s| s.id.clone())
                }
                _ => None,
            };
            if let Some(id) = opened {
                self.open_too(id);
            }
            changed |= self.settings.layout.apply(op);
            if canvas && let Some(id) = self.settings.layout.screens.last().map(|s| s.id.clone()) {
                self.forget_canvas(&id);
            }
        }
        // The request looks for it in the layout.
        if emergency && !self.may_emergency() {
            self.ask_emergency();
        }
        if self.settings.layout != before {
            self.changes.keep(before, part, std::time::Instant::now());
        }
        // A new screen: show it.
        let shown_id = if self.settings.layout.screens.len() > count {
            self.settings.layout.screens.last().map(|s| s.id.clone())
        } else {
            shown_id
        };
        if changed {
            // Removing a screen shifts the indices after it: follow the shown one by its id.
            let screens = &self.settings.layout.screens;
            match shown_id.and_then(|id| screens.iter().position(|s| s.id == id)) {
                Some(i) => self.screen = i,
                None if self.screen >= screens.len() => self.screen = 0,
                None => {}
            }
            if let Some(s) = screens.get(self.screen) {
                self.settings.page = s.id.clone();
            }
            settings::save(&self.settings);
        }
    }

    /// Draws one block.
    pub(crate) fn block(&mut self, id: &str, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        match id {
            "mfd-1" => self.mfd(ui, todo, "mfd-1"),
            "mfd-2" => self.mfd(ui, todo, "mfd-2"),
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

    /// The button that makes a screen: a copy, a built-in one, from the template for wide
    /// displays, or empty.
    fn new_screen(&self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        let text = format!("{}  {}", icon::PLUS, self.tr("canvas-new"));
        let beside = self.shown_screen();
        if let Some(d) = &self.settings.layout.device {
            if ui.button(text).clicked() {
                let canvas = Canvas::new(d.size);
                ops.push(Op::AddCanvas(self.tr("screen-new"), canvas, beside));
            }
            return;
        }
        ui.menu_button(text, |ui| {
            let mut new: Option<(String, Canvas)> = None;
            let present = beside.map(|si| &self.settings.layout.screens[si]);
            // As large as the one it goes beside on a display.
            let there = present.filter(|s| s.detached).map(|s| s.canvas.size);
            let widest = crate::platform::monitors()
                .into_iter()
                .map(|m| [m.rect[2], m.rect[3]])
                .max_by(|a, b| (a[0] / a[1]).total_cmp(&(b[0] / b[1])));
            let wide = there.or(widest).unwrap_or([1920.0, 720.0]);
            let empty = present.map_or(wide, |s| s.canvas.size);
            if ui.button(self.tr("canvas-empty")).clicked() {
                new = Some((self.tr("screen-new"), Canvas::new(empty)));
            }
            if let (Some(s), Some(si)) = (present, beside)
                && ui.button(self.tr("canvas-copy-of")).clicked()
            {
                new = Some((self.screen_name(si), s.canvas.clone()));
            }
            ui.separator();
            for id in BUILT_IN {
                let name = self.tr(&format!("page-{id}"));
                if ui.button(&name).clicked()
                    && let Some(canvas) = Canvas::built_in(id)
                {
                    new = Some((name, canvas));
                }
            }
            if ui.button(self.tr("canvas-wide")).clicked() {
                new = Some((self.tr("canvas-wide-name"), Canvas::wide(wide)));
            }
            if let Some((name, canvas)) = new {
                ops.push(Op::AddCanvas(name, canvas, beside));
                ui.close();
            }
        });
    }

    /// The editor's bar under the screen: when each is shown, and the editor's buttons.
    pub fn editor_bar(&mut self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        sc_ui::boxed(ui, 4, egui::Margin::symmetric(10, 8), |ui| {
            ui.set_width(ui.available_width());
            let hint = RichText::new(self.tr("canvas-hint"));
            ui.add(egui::Label::new(hint.color(col::muted()).size(11.0)).wrap());
            ui.add_space(4.0);
            // Wider than a small window.
            egui::ScrollArea::horizontal()
                .id_salt("place-table-wide")
                .show(ui, |ui| self.place_table(ui, ops));
            ui.add_space(4.0);
            let row = vec2(ui.available_width(), 34.0);
            let line = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(row, line, |ui| {
                let done = format!("{}  {}", icon::CHECK, self.tr("layout-done"));
                if ui.button(done).clicked() {
                    self.editing = false;
                }
                for (back, glyph, tip) in [
                    (false, icon::ARROW_U_UP_RIGHT, "redo"),
                    (true, icon::ARROW_U_UP_LEFT, "undo"),
                ] {
                    let can = self.changes.can(back);
                    let r = ui.add_enabled(can, egui::Button::new(glyph));
                    if r.on_hover_text(self.tr(tip)).clicked() {
                        self.undo(back);
                    }
                }
                // A phone's has no built-in ones.
                if self.settings.layout.device.is_none() {
                    let glyph = icon::ARROW_COUNTER_CLOCKWISE;
                    let reset = format!("{glyph}  {}", self.tr("layout-reset"));
                    let r = ui.button(reset);
                    if r.on_hover_text(self.tr("layout-reset-hint")).clicked() {
                        self.reset_layout();
                    }
                }
                self.new_screen(ui, ops);
            });
        });
    }

    /// The built-in screens as they came.
    fn reset_layout(&mut self) {
        let before = self.settings.layout.clone();
        self.settings.layout.reset();
        if self.settings.layout == before {
            return;
        }
        self.changes.keep(before, None, Instant::now());
        for id in BUILT_IN {
            self.forget_canvas(id);
        }
        self.screen = 0;
        self.settings.page = self.settings.layout.screens[0].id.clone();
        settings::save(&self.settings);
    }

    /// The screens shown in their own windows; closing one brings it back.
    pub fn detached_windows(&mut self, ctx: &egui::Context) {
        let mut ops = Vec::new();
        let mut moved: Vec<(usize, [f32; 4])> = Vec::new();
        let main = self.tr("main-window");
        // Our windows are found by their titles: another one of a name gets a number.
        let screens = 0..self.settings.layout.screens.len();
        let names = self.screen_names();
        // In the editor the one that is edited, as the player will see it: it is changed in the
        // main window.
        let open = self.open_windows();
        let all = self.settings.layout.screens.iter().zip(&open);
        let open_now = all.filter(|(_, o)| **o).map(|(s, _)| (&s.id, s.display));
        let now = Instant::now();
        self.windows.update(open_now, self.presence.with_game, now);
        for si in screens {
            let s = &self.settings.layout.screens[si];
            let Some(vid) = self.windows.of(&s.id) else {
                continue;
            };
            let title = format!("SC Co-Pilot · {}", names[si]);
            let mut b = egui::ViewportBuilder::default()
                .with_title(title.clone())
                // It may fill a small display.
                .with_min_inner_size([100.0, 100.0])
                // One that opens because the player got in or out leaves the game the keyboard.
                .with_active(false)
                .with_icon(crate::window_icon());
            b = match s.window {
                Some([x, y, w, h]) => b.with_position([x, y]).with_inner_size([w, h]),
                None => b.with_inner_size([1100.0, 720.0]),
            };
            if self.full_windows.contains(&s.id) {
                b = b.with_fullscreen(true);
            }
            let on_top = s.on_top.unwrap_or(self.settings.always_on_top);
            b = b.with_window_level(level(on_top)).with_decorations(!on_top);
            // The window that fills a display is put there, wherever Windows moves it meanwhile.
            let (saved, display, sid) = (s.window, s.display, s.id.clone());
            let ready = self.windows.ready(&sid, now);
            b = b.with_visible(ready);
            if !ready {
                ctx.request_repaint();
            }
            let phase = self.windows.phase(&sid, self.presence.ends, now);
            let pin_tip = [self.tr("window-on-top"), self.tr("fullscreen")];
            // Moved off its display by hand, or about to be: not put back there.
            let mut held = self.by_hand.as_ref().is_some_and(|h| h.0 == sid);
            ctx.show_viewport_immediate(vid, b, |root, _| {
                let page = egui::Frame::new().fill(sc_ui::col::bg());
                egui::CentralPanel::default().frame(page).show(root, |ui| {
                    if drag_window(ui, on_top, ("drag-screen", si)) {
                        self.by_hand = Some((sid.clone(), None));
                    }
                    let editing = std::mem::take(&mut self.editing);
                    self.canvas_ui(ui, si, &mut ops);
                    self.editing = editing;
                });
                if let Some(phase) = phase {
                    crt::draw(root.ctx(), root.ctx().content_rect(), phase);
                }
                let main_tip = self.presence.hidden.then_some(main.as_str());
                let (pinned, resized) = pin(root, ("pin-screen", si), on_top, &pin_tip, main_tip);
                if pinned {
                    ops.push(Op::ScreenOnTop(si, !on_top));
                }
                if resized {
                    self.by_hand = Some((sid.clone(), None));
                }
                // Position of the outer frame, size of the inside: what the builder takes back
                // (an outer size given as the inner one grows the window by its frame each run).
                let (close, fullscreen, f11, outer, inner, released) = root.input(|i| {
                    (
                        i.viewport().close_requested(),
                        i.viewport().fullscreen.unwrap_or(false),
                        i.key_pressed(egui::Key::F11),
                        i.viewport().outer_rect,
                        i.viewport().inner_rect,
                        i.pointer.any_released(),
                    )
                });
                let rect = outer.zip(inner);
                if fullscreen {
                    self.full_windows.insert(sid.clone());
                } else {
                    self.full_windows.remove(&sid);
                }
                if close {
                    self.full_windows.remove(&sid);
                    ops.push(Op::Detach(si, false));
                }
                if f11 {
                    root.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                }
                if let Some((o, r)) = rect {
                    let w = [o.min.x, o.min.y, r.width(), r.height()];
                    // Not by a mere click, which starts a drag too.
                    let mut free = display.is_none();
                    if let Some((_, start)) = self.by_hand.as_mut().filter(|h| h.0 == sid) {
                        let start = *start.get_or_insert(w);
                        if !free && (0..4).any(|i| (w[i] - start[i]).abs() > 2.0) {
                            ops.push(Op::Free(si));
                            free = true;
                        }
                        if !root.input(|i| i.pointer.any_down()) {
                            self.by_hand = None;
                        }
                    }
                    if saved != Some(w) && !fullscreen && released && free {
                        moved.push((si, w));
                    }
                }
            });
            held |= self.by_hand.as_ref().is_some_and(|h| h.0 == sid);
            self.window_border(&title, on_top, display.filter(|_| !held));
        }
        for (si, w) in moved {
            if let Some(s) = self.settings.layout.screens.get_mut(si) {
                s.window = Some(w);
            }
            settings::save(&self.settings);
        }
        self.apply_ops(ops);
    }

    /// A pinned window without the thin border Windows draws around it, once per change (and
    /// until the window exists); and it does not take the keyboard,
    /// and stays on the `display` it fills.
    fn window_border(&mut self, title: &str, on_top: bool, display: Option<[f32; 4]>) {
        self.windows_shown.insert(title.to_string());
        if self.borderless.get(title) != Some(&on_top) && crate::platform::borderless(title, on_top)
        {
            self.borderless.insert(title.to_string(), on_top);
        }
        // A click or a tap on a pinned window leaves the keyboard to the game. Said again now and
        // then: a change of the window (its place, its level) takes that back.
        let passive = on_top;
        let told = self.passive.get(title);
        if told.is_none_or(|(p, at)| *p != passive || at.elapsed().as_millis() > 500) {
            // A window taken over has its new title from the next frame on.
            if !crate::platform::passive(title, passive) {
                return;
            }
            // One that is switched off is waited for.
            if let Some(at) = display
                && crate::platform::monitors().iter().any(|m| m.rect == at)
            {
                crate::platform::place(title, at);
            }
            let now = std::time::Instant::now();
            self.passive.insert(title.to_string(), (passive, now));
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

/// The always-on-top pin in a window's top right corner; returns whether it was clicked,
/// and whether the window is being resized.
/// A pinned window has no title bar: it moves by dragging it anywhere (see [drag_window]),
/// a grip in the bottom right corner resizes it.
fn pin(
    ctx: &egui::Context,
    key: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    [tip, full_tip]: &[String; 2],
    main_tip: Option<&str>,
) -> (bool, bool) {
    // Only while the mouse is over the window: a pinned display stays clean.
    if !ctx.input(|i| i.pointer.has_pointer()) {
        return (false, false);
    }
    let (mut clicked, mut resized) = (false, false);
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
                if (on || full) && icon_toggle(ui, a, b, full, full_tip) {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                }
                clicked = pin_button(ui, on, tip);
                if let Some(tip) = main_tip
                    && icon_toggle(ui, icon::HOUSE, icon::HOUSE, false, tip)
                {
                    crate::platform::ask_main();
                }
            });
        });
    if on {
        egui::Area::new(id.with("grip"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-2.0, -2.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::drag());
                let resp = resp.on_hover_cursor(CursorIcon::ResizeNwSe);
                if resp.drag_started() {
                    resized = true;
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
    (clicked, resized)
}

/// In a pinned window, without a title bar: dragging anywhere the content does not take moves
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
    fn only_the_game_turns_them_on_and_off_slowly() {
        let (a, b, c) = ("a".to_string(), "b".to_string(), "c".to_string());
        let one = Some([0.0; 4]);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut w = Windows::default();
        w.update([(&a, one)].into_iter(), true, at(0));
        // Drawn before it is seen, and only then it goes on.
        if crate::platform::HIDES_MAIN {
            assert!(!w.ready("a", at(0)) && !w.ready("a", at(200)));
            assert_eq!(w.phase("a", None, at(200)), Some(crt::Phase::On(0.0)));
        }
        assert!(w.ready("a", at(300)));
        assert!(matches!(
            w.phase("a", None, at(400)),
            Some(crt::Phase::On(_))
        ));
        assert_eq!(w.phase("a", None, at(2000)), None);
        // Another in its place, and one more: at once.
        w.update([(&b, one), (&c, None)].into_iter(), true, at(3000));
        assert_eq!(w.phase("b", None, at(3010)), None);
        assert_eq!(w.phase("c", None, at(3010)), None);
        let off = w.phase("b", Some(at(4000)), at(4100));
        assert!(matches!(off, Some(crt::Phase::Off(_))));
        // The first one long after the start.
        let mut w = Windows::default();
        w.update([].into_iter(), true, at(0));
        w.update([(&a, one)].into_iter(), true, at(60_000));
        assert_eq!(w.phase("a", None, at(60_010)), None);
        // Started by hand.
        let mut w = Windows::default();
        w.update([(&a, one)].into_iter(), false, at(0));
        assert_eq!(w.phase("a", None, at(10)), None);
    }

    #[test]
    fn one_window_for_a_display() {
        let (a, b) = ("a".to_string(), "b".to_string());
        let (one, two) = (Some([0.0; 4]), Some([1.0; 4]));
        let mut w = Windows::default();
        let update = |w: &mut Windows, open: &[(&String, Option<[f32; 4]>)]| {
            w.update(open.iter().copied(), false, Instant::now());
        };
        update(&mut w, &[(&a, one)]);
        let first = w.of("a");
        // The other canvas comes: the same window.
        update(&mut w, &[(&b, one)]);
        assert_eq!(w.of("b"), first);
        // Dragged off the display it stays that one, and the first has a new one.
        update(&mut w, &[(&b, None)]);
        update(&mut w, &[(&a, one), (&b, None)]);
        assert!(w.of("b") == first && w.of("a") != first);
        // On another display, or on none: windows of their own.
        let n = w.of("a");
        update(&mut w, &[(&b, two)]);
        update(&mut w, &[(&a, one), (&b, two)]);
        assert!(![n, first].contains(&w.of("a")));
    }
}
