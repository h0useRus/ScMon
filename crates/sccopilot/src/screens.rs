//! Draws the user's screens from the layout: blocks in columns and rows, the layout editor
//! (drag blocks onto blocks, their edges, tabs or the tray; drag the gaps to resize) and the
//! screens opened in their own windows.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CursorIcon, FontId, Id, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder,
    pos2, vec2,
};
use sc_ui::{Skinned as _, col, icon};

use crate::app::CoPilot;
use crate::canvas::{Canvas, Edit, is_emergency};
use crate::crt;
use crate::layout::{self, Op, Target};
use crate::settings;
use crate::ship::Do;
use crate::undo::Changes;

const GAP: f32 = 8.0;

/// The block being dragged in the layout editor.
#[derive(Clone)]
pub struct Dragged(pub String);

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
    pub fn apply_ops(&mut self, ops: Vec<Op>) {
        let shown_id = self
            .settings
            .layout
            .screens
            .get(self.screen)
            .map(|s| s.id.clone());
        if ops.is_empty() {
            return;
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
                Op::Float(id, true) => Some(id.clone()),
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
        // A new screen (the button, or a block dropped on it): show it.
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

    /// Draws screen `si` in the space left in `ui`; editor changes go to `ops`.
    pub fn screen_ui(&mut self, ui: &mut egui::Ui, si: usize, ops: &mut Vec<Op>) {
        if self
            .settings
            .layout
            .screens
            .get(si)
            .is_some_and(|s| s.canvas.is_some())
        {
            return self.canvas_ui(ui, si, ops);
        }
        let mut todo = Vec::new();
        let mut rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let Some(screen) = self.settings.layout.screens.get(si).cloned() else {
            return;
        };
        let editing = self.editing;
        // While a block is dragged: a strip at the right that makes a new column with it.
        if editing && egui::DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx()) {
            let strip = Rect::from_min_max(pos2(rect.right() - 44.0, rect.top()), rect.max);
            rect.max.x = strip.left() - GAP;
            let resp = ui.interact(strip, Id::unique(("new-column", si)), Sense::hover());
            let hot = resp.dnd_hover_payload::<Dragged>().is_some();
            drop_look(ui, strip, hot);
            ui.painter().text(
                strip.center(),
                Align2::CENTER_CENTER,
                icon::COLUMNS_PLUS_RIGHT,
                FontId::proportional(20.0),
                if hot { col::glow() } else { col::muted() },
            );
            let resp = resp.on_hover_text(self.tr("layout-new-column"));
            if let Some(d) = resp.dnd_release_payload::<Dragged>() {
                ops.push(Op::Move(d.0.clone(), Target::NewColumn(si)));
            }
        }
        // A screen of a set shape (the MFD screen: an iPad's 4:3) in the largest such rectangle,
        // centred.
        if let Some(aspect) = layout::screen_aspect(&screen.id) {
            let w = rect.width().min(rect.height() * aspect);
            rect = Rect::from_center_size(rect.center(), vec2(w, w / aspect));
        }
        let cols = &screen.columns;
        let wsum: f32 = cols.iter().map(|c| c.width).sum::<f32>().max(1e-3);
        let wpx = rect.width() - GAP * (cols.len().saturating_sub(1)) as f32;
        let mut x = rect.left();
        for (ci, c) in cols.iter().enumerate() {
            let w = wpx * c.width / wsum;
            let crect = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
            let hsum: f32 = c.rows.iter().map(|r| r.height).sum::<f32>().max(1e-3);
            let hpx = crect.height() - GAP * (c.rows.len().saturating_sub(1)) as f32;
            let mut y = crect.top();
            for (ri, r) in c.rows.iter().enumerate() {
                let h = hpx * r.height / hsum;
                let rrect = Rect::from_min_size(pos2(crect.left(), y), vec2(w, h));
                // Side by side by their weights (most blocks alike, see layout::block_weight).
                let n = r.blocks.len().max(1) as f32;
                let free = w - GAP * (n - 1.0);
                let wsum: f32 = r.blocks.iter().map(|b| layout::block_weight(b)).sum();
                let mut bx = rrect.left();
                for id in r.blocks.iter() {
                    let bw = free * layout::block_weight(id) / wsum.max(1e-3);
                    let brect = Rect::from_min_size(pos2(bx, rrect.top()), vec2(bw, h));
                    bx += bw + GAP;
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("block", id.as_str()))
                            .max_rect(brect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    child.set_clip_rect(brect.intersect(ui.clip_rect()));
                    if self.settings.layout.floating(id) {
                        self.floating_place(ui, brect, id, ops);
                    } else {
                        // Under the block's own widgets: a right click on its free space.
                        let menu = ui.interact(
                            brect,
                            Id::unique(("block-menu", id.as_str())),
                            Sense::click(),
                        );
                        // No own windows on a phone.
                        if !crate::MOBILE {
                            menu.context_menu(|ui| {
                                let text = format!(
                                    "{}  {}",
                                    icon::ARROW_SQUARE_OUT,
                                    self.tr("block-detach")
                                );
                                if ui.button(text).clicked() {
                                    ops.push(Op::Float(id.clone(), true));
                                    ui.close();
                                }
                            });
                        }
                        self.block(id, &mut child, &mut todo);
                    }
                    if editing {
                        self.edit_overlay(ui, brect, id, ops);
                    }
                }
                // Splitter under this row.
                if editing && ri + 1 < c.rows.len() {
                    let gap = Rect::from_min_size(pos2(crect.left(), y + h), vec2(w, GAP));
                    let resp = ui
                        .interact(gap, Id::unique(("row-split", si, ci, ri)), Sense::drag())
                        .on_hover_cursor(CursorIcon::ResizeVertical);
                    splitter_look(ui, gap, resp.hovered() || resp.dragged());
                    let dy = resp.drag_delta().y;
                    if dy != 0.0 {
                        ops.push(Op::ResizeRow(si, ci, ri, dy * hsum / hpx.max(1.0)));
                    }
                }
                y += h + GAP;
            }
            if editing {
                // Free space at the bottom of the column (all of an empty one): a drop zone.
                let free = Rect::from_min_max(pos2(crect.left(), y.min(crect.bottom())), crect.max);
                if c.rows.is_empty() {
                    self.empty_column(ui, crect, si, ci, cols.len() > 1, ops);
                } else if free.height() > 4.0 {
                    let resp = ui.interact(free, Id::unique(("col-free", si, ci)), Sense::hover());
                    drop_look(ui, free, resp.dnd_hover_payload::<Dragged>().is_some());
                    if let Some(d) = resp.dnd_release_payload::<Dragged>() {
                        ops.push(Op::Move(d.0.clone(), Target::Column(si, ci)));
                    }
                }
                // Splitter right of this column.
                if ci + 1 < cols.len() {
                    let gap =
                        Rect::from_min_size(pos2(x + w, rect.top()), vec2(GAP, rect.height()));
                    let resp = ui
                        .interact(gap, Id::unique(("col-split", si, ci)), Sense::drag())
                        .on_hover_cursor(CursorIcon::ResizeHorizontal);
                    splitter_look(ui, gap, resp.hovered() || resp.dragged());
                    let dx = resp.drag_delta().x;
                    if dx != 0.0 {
                        ops.push(Op::ResizeColumn(si, ci, dx * wsum / wpx.max(1.0)));
                    }
                }
            }
            x += w + GAP;
        }
        self.apply(todo);
    }

    /// Layout editor on top of a block: its name, dragging it, dropping another block on it
    /// (middle: swap; edges: beside or above / below).
    fn edit_overlay(&self, ui: &mut egui::Ui, r: Rect, id: &str, ops: &mut Vec<Op>) {
        let resp = ui.interact(r, Id::unique(("edit-block", id)), Sense::click_and_drag());
        let p = ui.painter();
        let dragging_me = resp.dragged();
        p.skin_fill(
            r,
            4.0,
            col::deep().gamma_multiply(if dragging_me { 0.9 } else { 0.62 }),
        );
        p.skin_frame(
            r,
            4.0,
            Stroke::new(
                1.5,
                if resp.hovered() {
                    col::glow()
                } else {
                    col::accent()
                },
            ),
            StrokeKind::Inside,
        );
        p.text(
            r.center() - vec2(0.0, 12.0),
            Align2::CENTER_CENTER,
            icon::ARROWS_OUT_CARDINAL,
            FontId::proportional(22.0),
            col::glow(),
        );
        p.text(
            r.center() + vec2(0.0, 14.0),
            Align2::CENTER_CENTER,
            self.block_name(id).to_uppercase(),
            FontId::proportional(12.5),
            col::text(),
        );
        // Its own window (or back), top right.
        let floating = self.settings.layout.floating(id);
        let b = Rect::from_min_size(r.right_top() + vec2(-30.0, 6.0), vec2(24.0, 24.0));
        let (glyph, key) = if floating {
            (icon::ARROW_SQUARE_IN, "block-dock")
        } else {
            (icon::ARROW_SQUARE_OUT, "block-detach")
        };
        let br = ui
            .interact(b, Id::unique(("block-float", id)), Sense::click())
            .on_hover_text(self.tr(key));
        p.text(
            b.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(16.0),
            if br.hovered() {
                col::text()
            } else {
                col::glow()
            },
        );
        if br.clicked() {
            ops.push(Op::Float(id.to_string(), !floating));
        }
        // Hide it (to the tray, where a click brings it back), left of that.
        let b = b.translate(vec2(-28.0, 0.0));
        let hr = ui
            .interact(b, Id::unique(("block-hide", id)), Sense::click())
            .on_hover_text(self.tr("block-hide"));
        p.text(
            b.center(),
            Align2::CENTER_CENTER,
            icon::EYE_SLASH,
            FontId::proportional(16.0),
            if hr.hovered() {
                col::text()
            } else {
                col::glow()
            },
        );
        if hr.clicked() {
            ops.push(Op::Move(id.to_string(), Target::Tray));
        }
        if resp.drag_started() || dragging_me {
            resp.dnd_set_drag_payload(Dragged(id.to_string()));
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        let hover = resp.dnd_hover_payload::<Dragged>();
        let release = resp.dnd_release_payload::<Dragged>();
        let Some(pos) = ui.ctx().pointer_interact_pos() else {
            return;
        };
        let Some(d) = hover.as_ref().or(release.as_ref()) else {
            return;
        };
        if d.0 == id {
            return;
        }
        let (target, zone) = drop_zone(r, pos, id);
        p.skin_fill(zone, 3.0, col::glow().gamma_multiply(0.28));
        p.skin_frame(zone, 3.0, Stroke::new(2.0, col::glow()), StrokeKind::Inside);
        if let Some(d) = release {
            ops.push(Op::Move(d.0.clone(), target));
        }
    }

    /// The place of a block that is in its own window: a click brings the window forward.
    fn floating_place(&mut self, ui: &mut egui::Ui, r: Rect, id: &str, ops: &mut Vec<Op>) {
        let resp = ui
            .interact(r, Id::unique(("block-away", id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        p.skin_fill(r, 4.0, Color32::from_black_alpha(40));
        p.skin_frame(
            r,
            4.0,
            Stroke::new(
                1.0,
                if resp.hovered() {
                    col::accent()
                } else {
                    col::line()
                },
            ),
            StrokeKind::Inside,
        );
        let c = r.center();
        p.text(
            c - vec2(0.0, 22.0),
            Align2::CENTER_CENTER,
            icon::ARROW_SQUARE_OUT,
            FontId::proportional(20.0),
            col::muted(),
        );
        p.text(
            c,
            Align2::CENTER_CENTER,
            self.block_name(id).to_uppercase(),
            FontId::proportional(12.5),
            col::text(),
        );
        p.text(
            c + vec2(0.0, 18.0),
            Align2::CENTER_CENTER,
            self.tr("block-floating"),
            FontId::proportional(11.5),
            col::muted(),
        );
        if resp.clicked() {
            ui.ctx()
                .send_viewport_cmd_to(block_viewport(id), egui::ViewportCommand::Focus);
            // One that did not come with the game comes now.
            self.open_too(id.to_string());
        }
        resp.context_menu(|ui| {
            let text = format!("{}  {}", icon::ARROW_SQUARE_IN, self.tr("block-dock"));
            if ui.button(text).clicked() {
                ops.push(Op::Float(id.to_string(), false));
                ui.close();
            }
        });
    }

    fn empty_column(
        &self,
        ui: &mut egui::Ui,
        r: Rect,
        si: usize,
        ci: usize,
        removable: bool,
        ops: &mut Vec<Op>,
    ) {
        let resp = ui.interact(r, Id::unique(("col-empty", si, ci)), Sense::hover());
        let hot = resp.dnd_hover_payload::<Dragged>().is_some();
        drop_look(ui, r, hot);
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            self.tr("layout-drop-here"),
            FontId::proportional(12.0),
            col::muted(),
        );
        if let Some(d) = resp.dnd_release_payload::<Dragged>() {
            ops.push(Op::Move(d.0.clone(), Target::Column(si, ci)));
        }
        if removable {
            let b = Rect::from_min_size(r.right_top() + vec2(-30.0, 6.0), vec2(24.0, 24.0));
            let resp = ui
                .interact(b, Id::unique(("col-remove", si, ci)), Sense::click())
                .on_hover_text(self.tr("layout-remove-column"));
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                icon::X,
                FontId::proportional(15.0),
                if resp.hovered() {
                    col::text()
                } else {
                    col::muted()
                },
            );
            if resp.clicked() {
                ops.push(Op::RemoveColumn(si, ci));
            }
        }
    }

    /// The button that makes a canvas: empty, or from the template for wide displays; as large as
    /// the widest display.
    fn new_canvas(&self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        let text = format!("{}  {}", icon::FRAME_CORNERS, self.tr("canvas-new"));
        if let Some(d) = &self.settings.layout.device {
            if ui.button(text).clicked() {
                let canvas = Canvas::new(d.size);
                let beside = self.shown_screen();
                ops.push(Op::AddCanvas(self.tr("canvas-title"), canvas, beside));
            }
            return;
        }
        ui.menu_button(text, |ui| {
            let wide = crate::platform::monitors()
                .into_iter()
                .map(|m| [m.rect[2], m.rect[3]])
                .max_by(|a, b| (a[0] / a[1]).total_cmp(&(b[0] / b[1])))
                .unwrap_or([1920.0, 720.0]);
            // Beside a canvas: as large, on the same display.
            let beside = self.shown_screen();
            let present = beside.and_then(|si| self.settings.layout.screens[si].canvas.as_ref());
            let wide = present.map_or(wide, |c| c.size);
            if let Some(c) = present
                && ui.button(self.tr("canvas-copy-of")).clicked()
            {
                let name = beside.map(|si| self.screen_name(si)).unwrap_or_default();
                ops.push(Op::AddCanvas(name, c.clone(), beside));
                ui.close();
            }
            if ui.button(self.tr("canvas-wide")).clicked() {
                ops.push(Op::AddCanvas(
                    self.tr("canvas-wide-name"),
                    Canvas::wide(wide),
                    beside,
                ));
                ui.close();
            }
            if ui.button(self.tr("canvas-empty")).clicked() {
                ops.push(Op::AddCanvas(
                    self.tr("canvas-title"),
                    Canvas::new(wide),
                    beside,
                ));
                ui.close();
            }
        });
    }

    /// The editor's tray: hidden blocks to drag back, and the editor's buttons.
    pub fn tray(&mut self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        // A canvas has its own list of elements ([Self::canvas_tools]).
        let canvas = self
            .shown_screen()
            .is_some_and(|si| self.settings.layout.screens[si].canvas.is_some());
        let resp = sc_ui::boxed(ui, 4, egui::Margin::symmetric(10, 8), |ui| {
            ui.set_width(ui.available_width());
            let blocks = |ui: &mut egui::Ui| {
                ui.label(
                    RichText::new(format!("{}  {}", icon::LAYOUT, self.tr("layout-tray")))
                        .color(col::muted())
                        .size(12.0),
                );
                let hidden = self.settings.layout.hidden.clone();
                if hidden.is_empty() {
                    ui.label(RichText::new(self.tr("layout-tray-empty")).color(col::muted()));
                }
                let shown = self.shown_screen();
                for id in hidden {
                    let text = format!("{}  {}", icon::DOTS_SIX_VERTICAL, self.block_name(&id));
                    let chip = egui::Button::new(RichText::new(text).size(12.0).color(col::text()))
                        .sense(Sense::click_and_drag());
                    let r = ui.add(chip).on_hover_text(self.tr("layout-tray-chip"));
                    if r.drag_started() || r.dragged() {
                        r.dnd_set_drag_payload(Dragged(id.clone()));
                    } else if r.clicked()
                        && let Some(si) = shown
                    {
                        ops.push(Op::Move(id.clone(), Target::Screen(si)));
                    }
                }
            };
            if !canvas {
                ui.horizontal_wrapped(blocks);
                ui.add_space(4.0);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(self.tr(if canvas { "canvas-hint" } else { "layout-hint" }))
                        .color(col::muted())
                        .size(11.0),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            // Wider than a small window.
            egui::ScrollArea::horizontal()
                .id_salt("place-table-wide")
                .show(ui, |ui| self.place_table(ui, ops));
            ui.add_space(4.0);
            let row = vec2(ui.available_width(), 34.0);
            let line = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(row, line, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(format!("{}  {}", icon::CHECK, self.tr("layout-done")))
                        .clicked()
                    {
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
                    // Not beside a canvas, which it leaves as it is.
                    if !canvas
                        && ui
                            .button(format!(
                                "{}  {}",
                                icon::ARROW_COUNTER_CLOCKWISE,
                                self.tr("layout-reset")
                            ))
                            .clicked()
                    {
                        let before = self.settings.layout.clone();
                        self.settings.layout.reset();
                        if self.settings.layout != before {
                            self.changes.keep(before, None, std::time::Instant::now());
                        }
                        self.screen = 0;
                        self.settings.page = self.settings.layout.screens[0].id.clone();
                        settings::save(&self.settings);
                    }
                    if !canvas
                        && ui
                            .button(format!(
                                "{}  {}",
                                icon::COLUMNS,
                                self.tr("layout-add-column")
                            ))
                            .clicked()
                    {
                        // The screen in the main window, not a detached one.
                        if let Some(si) = self.shown_screen() {
                            ops.push(Op::AddColumn(si));
                        }
                    }
                    // A phone or tablet has only canvases.
                    if self.settings.layout.device.is_none() {
                        // Also a drop target: a block dropped on it gets a new screen of its own.
                        let r = ui
                            .button(format!("{}  {}", icon::PLUS, self.tr("layout-add-screen")))
                            .on_hover_text(self.tr("layout-add-screen-hint"));
                        if r.dnd_hover_payload::<Dragged>().is_some() {
                            ui.painter().skin_frame(
                                r.rect.expand(2.0),
                                4.0,
                                Stroke::new(2.0, col::glow()),
                                StrokeKind::Outside,
                            );
                        }
                        if let Some(d) = r.dnd_release_payload::<Dragged>() {
                            ops.push(Op::Move(d.0.clone(), Target::NewScreen));
                        } else if r.clicked() {
                            ops.push(Op::AddScreen(String::new()));
                        }
                    }
                    self.new_canvas(ui, ops);
                });
            });
        })
        .response;
        // A drop area over the whole tray (hover only: the buttons under it still click).
        let resp = ui.interact(resp.rect, Id::unique("layout-tray-drop"), Sense::hover());
        let hot = resp.dnd_hover_payload::<Dragged>().is_some();
        if hot {
            ui.painter().skin_frame(
                resp.rect,
                4.0,
                Stroke::new(2.0, col::glow()),
                StrokeKind::Inside,
            );
        }
        if let Some(d) = resp.dnd_release_payload::<Dragged>() {
            ops.push(Op::Move(d.0.clone(), Target::Tray));
        }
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
            // A canvas may fill a small display.
            let least = if s.canvas.is_some() {
                [100.0, 100.0]
            } else {
                [420.0, 300.0]
            };
            let mut b = egui::ViewportBuilder::default()
                .with_title(title.clone())
                .with_min_inner_size(least)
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
            // A canvas has its own margins.
            let margin = if s.canvas.is_some() { 0 } else { 10 };
            // Moved off its display by hand, or about to be: not put back there.
            let mut held = self.by_hand.as_ref().is_some_and(|h| h.0 == sid);
            ctx.show_viewport_immediate(vid, b, |root, _| {
                let page = egui::Frame::new()
                    .fill(sc_ui::col::bg())
                    .inner_margin(margin);
                egui::CentralPanel::default().frame(page).show(root, |ui| {
                    if drag_window(ui, on_top, ("drag-screen", si)) {
                        self.by_hand = Some((sid.clone(), None));
                    }
                    let editing = std::mem::take(&mut self.editing);
                    self.screen_ui(ui, si, &mut ops);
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

    /// The blocks shown in their own windows; closing one puts it back in its place.
    pub fn floating_windows(&mut self, ctx: &egui::Context) {
        let mut ops = Vec::new();
        let mut moved: Vec<(String, [f32; 4])> = Vec::new();
        let main = self.tr("main-window");
        let mut todo = Vec::new();
        for f in self.settings.layout.floating.clone() {
            if self.presence.ends.is_some() || !self.block_comes(&f.id) {
                continue;
            }
            // Not "ScCoPilot · <name>" like a screen's window: a block and a screen may share a
            // name (Session), and the border is found by the window's title.
            let title = format!("{} · SC Co-Pilot", self.block_name(&f.id));
            let mut b = egui::ViewportBuilder::default()
                .with_title(title.clone())
                .with_min_inner_size([220.0, 160.0])
                .with_icon(crate::window_icon());
            b = match f.window {
                Some([x, y, w, h]) => b.with_position([x, y]).with_inner_size([w, h]),
                None => b.with_inner_size(block_size(&f.id)),
            };
            let on_top = f.on_top.unwrap_or(self.settings.always_on_top);
            b = b.with_window_level(level(on_top)).with_decorations(!on_top);
            let pin_tip = [self.tr("window-on-top"), self.tr("fullscreen")];
            ctx.show_viewport_immediate(block_viewport(&f.id), b, |root, _| {
                let bare = crate::actions::is_mfd(&f.id);
                let margin = if bare { 0 } else { 6 };
                let page = egui::Frame::new()
                    .fill(sc_ui::col::bg())
                    .inner_margin(margin);
                egui::CentralPanel::default().frame(page).show(root, |ui| {
                    drag_window(ui, on_top, ("drag-block", f.id.as_str()));
                    let r = ui.available_rect_before_wrap();
                    ui.allocate_rect(r, Sense::hover());
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id_salt(("floating", f.id.as_str()))
                            .max_rect(r)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    child.set_clip_rect(r);
                    self.bare = bare;
                    self.block(&f.id, &mut child, &mut todo);
                    self.bare = false;
                });
                let main_tip = self.presence.hidden.then_some(main.as_str());
                if pin(
                    root,
                    ("pin-block", f.id.as_str()),
                    on_top,
                    &pin_tip,
                    main_tip,
                )
                .0
                {
                    ops.push(Op::BlockOnTop(f.id.clone(), !on_top));
                }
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
                if close {
                    ops.push(Op::Float(f.id.clone(), false));
                }
                // An MFD window keeps its shape (the square display, the page bar under it):
                // once a resize ends, it fits the shorter side.
                let tall = 1.0 + crate::ship::MFD_BAR;
                if bare
                    && !fullscreen
                    && let Some(r) = inner
                    && (r.width() * tall - r.height()).abs() > 1.0
                    && !root.input(|i| i.pointer.any_down())
                {
                    let side = r.width().min(r.height() / tall);
                    let size = vec2(side, (side * tall).round());
                    root.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                    if let Some(o) = outer {
                        moved.push((f.id.clone(), [o.min.x, o.min.y, size.x, size.y]));
                    }
                }
                if f11 {
                    root.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                }
                if let Some((o, r)) = outer.zip(inner) {
                    let w = [o.min.x, o.min.y, r.width(), r.height()];
                    if f.window != Some(w) && !fullscreen && released {
                        moved.push((f.id.clone(), w));
                    }
                }
            });
            self.window_border(&title, on_top, None);
        }
        self.apply(todo);
        if !moved.is_empty() {
            for (id, w) in moved {
                if let Some(f) = self
                    .settings
                    .layout
                    .floating
                    .iter_mut()
                    .find(|f| f.id == id)
                {
                    f.window = Some(w);
                }
            }
            settings::save(&self.settings);
        }
        self.apply_ops(ops);
    }
}

fn block_viewport(id: &str) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("sccopilot-block", id))
}

/// A block's first window size: the displays square, the rest a card.
fn block_size(id: &str) -> [f32; 2] {
    match id {
        id if crate::actions::is_mfd(id) => [520.0, (520.0 * (1.0 + crate::ship::MFD_BAR)).round()],
        "journal" | "conditions" | "annunciators" | "power" => [460.0, 520.0],
        "shard-stats" => [900.0, 420.0],
        "live-charts" => [820.0, 460.0],
        _ => [380.0, 320.0],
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

/// Which part of block `r` the pointer is over: edges place beside or around, the middle swaps.
fn drop_zone(r: Rect, pos: egui::Pos2, id: &str) -> (Target, Rect) {
    let fx = (pos.x - r.left()) / r.width().max(1.0);
    let fy = (pos.y - r.top()) / r.height().max(1.0);
    let e = 0.25;
    let id = id.to_string();
    if fx < e {
        let z = Rect::from_min_max(r.min, pos2(r.left() + r.width() * e, r.bottom()));
        (Target::Beside(id, false), z)
    } else if fx > 1.0 - e {
        let z = Rect::from_min_max(pos2(r.right() - r.width() * e, r.top()), r.max);
        (Target::Beside(id, true), z)
    } else if fy < e {
        let z = Rect::from_min_max(r.min, pos2(r.right(), r.top() + r.height() * e));
        (Target::Around(id, false), z)
    } else if fy > 1.0 - e {
        let z = Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * e), r.max);
        (Target::Around(id, true), z)
    } else {
        (
            Target::Swap(id),
            r.shrink2(vec2(r.width() * e, r.height() * e)),
        )
    }
}

fn splitter_look(ui: &egui::Ui, r: Rect, hot: bool) {
    let c = if hot { col::glow() } else { col::line() };
    let mid = r.center();
    if r.width() < r.height() {
        ui.painter().line_segment(
            [pos2(mid.x, r.top() + 20.0), pos2(mid.x, r.bottom() - 20.0)],
            Stroke::new(if hot { 3.0 } else { 1.5 }, c),
        );
    } else {
        ui.painter().line_segment(
            [pos2(r.left() + 20.0, mid.y), pos2(r.right() - 20.0, mid.y)],
            Stroke::new(if hot { 3.0 } else { 1.5 }, c),
        );
    }
}

fn drop_look(ui: &egui::Ui, r: Rect, hot: bool) {
    let p = ui.painter();
    p.skin_fill(
        r,
        4.0,
        if hot {
            col::glow().gamma_multiply(0.18)
        } else {
            Color32::from_black_alpha(40)
        },
    );
    p.skin_frame(
        r,
        4.0,
        Stroke::new(
            if hot { 2.0 } else { 1.0 },
            if hot { col::glow() } else { col::line() },
        ),
        StrokeKind::Inside,
    );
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

    #[test]
    fn zones() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0));
        let t = |x, y| drop_zone(r, pos2(x, y), "b").0;
        assert_eq!(t(50.0, 50.0), Target::Swap("b".into()));
        assert_eq!(t(5.0, 50.0), Target::Beside("b".into(), false));
        assert_eq!(t(95.0, 50.0), Target::Beside("b".into(), true));
        assert_eq!(t(50.0, 5.0), Target::Around("b".into(), false));
        assert_eq!(t(50.0, 95.0), Target::Around("b".into(), true));
    }
}
