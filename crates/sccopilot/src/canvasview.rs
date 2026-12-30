//! Draws a canvas ([crate::canvas]) and its editor: the elements are drawn at their real size
//! and the whole scaled to the window, so the editor shows what the display will. In the editor
//! an element is dragged to its place, sized by its corner, and new ones come from the list at
//! the side (dragged out, or a click puts them where there is room).

use egui::{
    CursorIcon, FontId, Id, LayerId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder,
    Vec2, emath::TSTransform, pos2, vec2,
};
use sc_ui::{col, icon};

use crate::app::{CoPilot, MfdPage};
use crate::canvas::{
    self, BIO, CHARTS, CLOCK, Canvas, Edit, Element, INFO, LAMPS, MFD, PLAYER, SHIP, TAP,
};
use crate::interaction::{CHARACTER, EMOTES};
use crate::layout::Op;

/// A new element dragged out of the list: its kind.
#[derive(Clone)]
struct Fresh(String);

/// What the editor holds on to between frames.
#[derive(Default)]
pub struct Editor {
    /// The chosen element: its screen and number.
    chosen: Option<(String, u32)>,
    /// The element being dragged or sized: where it was and where it is now.
    held: Option<(String, u32, Rect, Rect)>,
    /// The canvas last clicked in, or whose tab was: the one the tools are for.
    pub canvas: Option<String>,
    /// The canvas's size while it is dragged: applied when let go, as a smaller canvas moves and
    /// shrinks what lies on it.
    size: Option<[f32; 2]>,
    /// The element (screen, number) one of whose numbers is dragged, and its place then: applied
    /// when let go too.
    place: Option<(String, u32, [f32; 4])>,
    /// The pointer on the desktop in pixels while a new element is dragged out of the list, and
    /// whether it was let go: a canvas in another window does not get to see it.
    carried: Option<(Pos2, bool)>,
}

fn rect(r: [f32; 4]) -> Rect {
    Rect::from_min_size(pos2(r[0], r[1]), vec2(r[2], r[3]))
}

fn place(r: Rect) -> [f32; 4] {
    [r.left(), r.top(), r.width(), r.height()]
}

/// An MFD of a canvas for the page table and the widgets, which know the MFDs by name: each
/// element has its own. The names are few and stay.
fn mfd_key(screen: &str, id: u32) -> &'static str {
    use std::sync::Mutex;
    static KEYS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let name = format!("{screen}.{id}");
    let mut keys = KEYS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = keys.iter().find(|k| **k == name) {
        return k;
    }
    let k: &'static str = name.leak();
    keys.push(k);
    k
}

impl CoPilot {
    /// An element's name in the editor.
    fn element_name(&self, kind: &str) -> String {
        if kind == MFD {
            return self.tr("canvas-mfd");
        }
        let mut named = SHIP
            .iter()
            .chain(&LAMPS)
            .chain(&CHARTS)
            .chain(&INFO)
            .chain(&BIO)
            .chain(&PLAYER);
        if let Some((_, name)) = named.find(|(id, _)| *id == kind) {
            return name.to_string();
        }
        match kind.strip_prefix(TAP).and_then(crate::interaction::item) {
            Some((name, ..)) => name.to_string(),
            None => self.block_name(kind),
        }
    }

    /// Canvas `si` in the space left in `ui`.
    pub fn canvas_ui(&mut self, ui: &mut egui::Ui, si: usize, ops: &mut Vec<Op>) {
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        let Some((sid, canvas, pinned)) = self.settings.layout.screens.get(si).and_then(|s| {
            let on_top = s.on_top.unwrap_or(self.settings.always_on_top);
            Some((s.id.clone(), s.canvas.clone()?, s.detached && on_top))
        }) else {
            return;
        };
        let size = Vec2::from(canvas.size);
        let scale = (all.width() / size.x).min(all.height() / size.y);
        if !(scale.is_finite() && scale > 0.01) {
            return;
        }
        let origin = Rect::from_center_size(all.center(), size * scale)
            .min
            .round();
        let layer = LayerId::new(ui.layer_id().order, Id::unique(("canvas", &sid)));
        let to_global = TSTransform::new(origin.to_vec2(), scale);
        ui.ctx().set_sublayer(ui.layer_id(), layer);
        ui.ctx().set_transform_layer(layer, to_global);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("canvas", &sid))
                .layer_id(layer)
                .max_rect(Rect::from_min_size(Pos2::ZERO, size)),
        );
        child.set_clip_rect(to_global.inverse() * all.intersect(ui.clip_rect()));
        if pinned
            && !self.editing
            && crate::screens::drag_window(&mut child, true, ("drag-canvas", &sid))
        {
            self.by_hand = Some((sid.clone(), None));
        }
        if self.editing {
            self.canvas_back(&mut child, &sid, &canvas, scale);
        }
        let mut todo = Vec::new();
        // Nothing is held with no button down (an element removed while it was dragged).
        let idle = child.input(|i| !i.pointer.any_down() && !i.pointer.any_released());
        if idle && self.editor.held.as_ref().is_some_and(|h| h.0 == sid) {
            self.editor.held = None;
        }
        let (mut tiles, mut lamps, mut cards, mut body) = (None, None, None, None);
        for e in &canvas.elements {
            let r = match &self.editor.held {
                Some((s, id, _, now)) if *s == sid && *id == e.id => *now,
                _ => rect(e.rect),
            };
            let mut at = child.new_child(
                UiBuilder::new()
                    .id_salt(("element", e.id))
                    .max_rect(r)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            at.set_clip_rect(r.expand(2.0).intersect(child.clip_rect()));
            if e.kind == MFD {
                let key = mfd_key(&sid, e.id);
                self.mfd_pages.entry(key).or_insert_with(|| e.page());
                self.bare = true;
                self.mfd(&mut at, &mut todo, key);
                self.bare = false;
            } else if let Some(i) = SHIP.iter().position(|(id, _)| *id == e.kind) {
                let tiles = tiles.get_or_insert_with(|| self.ship_tiles(child.ctx()));
                if let Some(t) = tiles.get(i) {
                    self.ship_button(&mut at, r.size(), t, &mut todo);
                }
            } else if let Some(i) = LAMPS.iter().position(|(id, _)| *id == e.kind) {
                let lamps = lamps.get_or_insert_with(|| self.lamp_tiles());
                self.ship_button(&mut at, r.size(), &lamps[i], &mut todo);
            } else if let Some(i) = CHARTS.iter().position(|(id, _)| *id == e.kind) {
                self.one_chart(&at, r, i);
            } else if let Some(i) = BIO.iter().position(|(id, _)| *id == e.kind) {
                let body = body.get_or_insert_with(|| self.bio_data());
                self.one_bio(&mut at, r, body, i);
            } else if let Some(i) = PLAYER.iter().position(|(id, _)| *id == e.kind) {
                self.one_player(&mut at, r, i, &mut todo);
            } else if e.kind == CLOCK {
                crate::telemetry::clock_card(at.painter(), r);
            } else if let Some((_, name)) = INFO.iter().find(|(id, _)| *id == e.kind) {
                let cards = cards.get_or_insert_with(|| self.session_cards());
                if let Some(c) = cards.iter().find(|c| c.label == *name) {
                    c.fitted(at.painter(), r);
                }
            } else if let Some(item) = e.kind.strip_prefix(TAP).and_then(crate::interaction::item) {
                self.icon_tile(&mut at, r, item, &mut todo);
            } else {
                self.block(&e.kind, &mut at, &mut todo);
            }
            if self.editing {
                self.element_editor(&mut child, si, &sid, &canvas, e, r, scale, ops);
            }
        }
        if self.editing {
            self.canvas_drop(&mut child, si, &canvas, to_global, scale, ops);
            self.canvas_keys(&child, si, &sid, &canvas, ops);
        }
        self.apply(todo);
    }

    /// Behind the elements in the editor: the canvas with its grid; a click there chooses none.
    fn canvas_back(&mut self, ui: &mut egui::Ui, sid: &str, c: &Canvas, scale: f32) {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::from(c.size));
        if ui
            .interact(r, ui.scope_id().with("back"), Sense::click())
            .clicked()
        {
            self.editor.chosen = None;
            self.editor.canvas = Some(sid.to_string());
        }
        let p = ui.painter();
        let step = 10.0 * canvas::GAP;
        let line = Stroke::new(1.0 / scale, col::line().gamma_multiply(0.6));
        for i in 1..(c.size[0] / step).ceil() as usize {
            p.vline(i as f32 * step, r.y_range(), line);
        }
        for i in 1..(c.size[1] / step).ceil() as usize {
            p.hline(r.x_range(), i as f32 * step, line);
        }
        p.rect_stroke(
            r,
            0.0,
            Stroke::new(1.5 / scale, col::line_strong()),
            StrokeKind::Inside,
        );
    }

    /// Over one element in the editor: drag it, pull its corner.
    #[allow(clippy::too_many_arguments)]
    fn element_editor(
        &mut self,
        ui: &mut egui::Ui,
        si: usize,
        sid: &str,
        c: &Canvas,
        e: &Element,
        r: Rect,
        scale: f32,
        ops: &mut Vec<Op>,
    ) {
        let body = ui
            .interact(
                r,
                ui.scope_id().with(("move", e.id)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Grab);
        // Large enough for a finger, whatever the scale.
        let grip = Vec2::splat((26.0 / scale).min(r.width() / 2.0).min(r.height() / 2.0));
        let corner = Rect::from_min_max(r.max - grip, r.max);
        let pull = ui
            .interact(corner, ui.scope_id().with(("size", e.id)), Sense::drag())
            .on_hover_cursor(CursorIcon::ResizeNwSe);
        if body.clicked() || body.drag_started() || pull.drag_started() {
            self.editor.chosen = Some((sid.to_string(), e.id));
            self.editor.canvas = Some(sid.to_string());
        }
        for (resp, sizing) in [(&body, false), (&pull, true)] {
            if resp.drag_started() {
                self.editor.held = Some((sid.to_string(), e.id, r, r));
            }
            if resp.dragged()
                && let Some((_, _, start, now)) = &mut self.editor.held
                && let Some(d) = resp.total_drag_delta()
            {
                *now = rect(if d == Vec2::ZERO {
                    // Pressing alone changes nothing.
                    place(*start)
                } else if sizing {
                    let to = Rect::from_min_size(start.min, (start.size() + d).max(Vec2::ZERO));
                    c.sized(&e.kind, e.id, place(to))
                } else {
                    c.moved(&e.kind, Some(e.id), place(start.translate(d)))
                });
            }
            if resp.drag_stopped()
                && let Some((_, id, _, now)) = self.editor.held.take()
            {
                ops.push(Op::Canvas(si, Edit::Place(id, place(now))));
            }
        }
        let chosen = self
            .editor
            .chosen
            .as_ref()
            .is_some_and(|(s, id)| s == sid && *id == e.id);
        let hot = body.hovered() || pull.hovered();
        let p = ui.painter();
        let (width, color) = if chosen {
            (2.5, col::glow())
        } else if hot {
            (2.0, col::accent())
        } else {
            (1.0, col::accent().gamma_multiply(0.5))
        };
        p.rect_stroke(
            r,
            0.0,
            Stroke::new(width / scale, color),
            StrokeKind::Inside,
        );
        if !(chosen || hot) {
            return;
        }
        for d in [0.35, 0.65, 0.95] {
            let d = grip.x * d;
            p.line_segment(
                [
                    pos2(r.right() - d, r.bottom()),
                    pos2(r.right(), r.bottom() - d),
                ],
                Stroke::new(2.0 / scale, color),
            );
        }
        let g = p.layout_no_wrap(
            format!(
                "{}   {:.0} × {:.0}",
                self.element_name(&e.kind),
                r.width(),
                r.height()
            ),
            FontId::proportional(12.0 / scale),
            col::text(),
        );
        let tag = Rect::from_min_size(r.min, g.size() + vec2(12.0, 6.0) / scale);
        p.rect_filled(tag, 0.0, col::deep());
        p.galley(tag.min + vec2(6.0, 3.0) / scale, g, col::text());
    }

    /// A new element over the canvas: where it would go, and let go there.
    fn canvas_drop(
        &mut self,
        ui: &mut egui::Ui,
        si: usize,
        c: &Canvas,
        to_global: TSTransform,
        scale: f32,
        ops: &mut Vec<Op>,
    ) {
        let Some(fresh) = egui::DragAndDrop::payload::<Fresh>(ui.ctx()) else {
            return;
        };
        let area = Rect::from_min_size(Pos2::ZERO, Vec2::from(c.size));
        let own = ui.input(|i| Some((i.pointer.latest_pos()?, i.pointer.any_released())));
        // Over from the list's window, by the place on the desktop.
        let carried = self.editor.carried.and_then(|(px, released)| {
            let (inner, title) =
                ui.input(|i| Some((i.viewport().inner_rect?, i.viewport().title.clone()?)))?;
            // Not into a canvas hidden behind another window.
            if !crate::platform::lies_at(&title, px.x, px.y) {
                return None;
            }
            let at = px.to_vec2() / ui.ctx().pixels_per_point() - inner.min.to_vec2();
            Some((at.to_pos2(), released))
        });
        let on_canvas = |(at, released): (Pos2, bool)| {
            let at = to_global.inverse() * at;
            area.contains(at).then_some((at, released))
        };
        let Some((at, released)) = own
            .and_then(on_canvas)
            .or_else(|| carried.and_then(on_canvas))
        else {
            return;
        };
        let r = rect(c.dropped(&fresh.0, [at.x, at.y]));
        let p = ui.painter();
        p.rect_filled(r, 0.0, col::glow().gamma_multiply(0.2));
        p.rect_stroke(
            r,
            0.0,
            Stroke::new(2.0 / scale, col::glow()),
            StrokeKind::Inside,
        );
        if released {
            egui::DragAndDrop::clear_payload(ui.ctx());
            self.add_element(si, &fresh.0, Some([at.x, at.y]), ops);
        }
    }

    /// Puts a new element there and chooses it.
    fn add_element(&mut self, si: usize, kind: &str, at: Option<[f32; 2]>, ops: &mut Vec<Op>) {
        ops.push(Op::Canvas(si, Edit::Add(kind.to_string(), at)));
        self.choose_next(si);
    }

    /// Chooses the element about to be added (the number after the highest).
    fn choose_next(&mut self, si: usize) {
        let Some(s) = self.settings.layout.screens.get(si) else {
            return;
        };
        let ids = s
            .canvas
            .iter()
            .flat_map(|c| c.elements.iter().map(|e| e.id));
        let next = ids.max().unwrap_or(0) + 1;
        // A number used before may still have the page it was turned to.
        self.mfd_pages.remove(mfd_key(&s.id, next));
        self.foot_pages.remove(mfd_key(&s.id, next));
        self.editor.chosen = Some((s.id.clone(), next));
    }

    /// The chosen element by the keyboard: the arrows move it, Delete removes it.
    fn canvas_keys(&mut self, ui: &egui::Ui, si: usize, sid: &str, c: &Canvas, ops: &mut Vec<Op>) {
        let Some(e) = self
            .editor
            .chosen
            .as_ref()
            .filter(|(s, _)| s == sid)
            .and_then(|(_, id)| c.get(*id))
        else {
            return;
        };
        if ui.memory(|m| m.focused().is_some()) {
            return;
        }
        let pressed = |k| ui.input(|i| i.key_pressed(k));
        let step = if ui.input(|i| i.modifiers.shift) {
            1.0
        } else {
            canvas::GAP
        };
        let mut r = e.rect;
        for (key, dx, dy) in [
            (egui::Key::ArrowLeft, -step, 0.0),
            (egui::Key::ArrowRight, step, 0.0),
            (egui::Key::ArrowUp, 0.0, -step),
            (egui::Key::ArrowDown, 0.0, step),
        ] {
            if pressed(key) {
                r[0] += dx;
                r[1] += dy;
            }
        }
        if r != e.rect {
            ops.push(Op::Canvas(si, Edit::Place(e.id, r)));
        }
        if pressed(egui::Key::Delete) {
            self.editor.held = None;
            ops.push(Op::Canvas(si, Edit::Remove(e.id)));
        }
    }

    /// A new canvas may have the id of one that is gone: nothing of that one is left.
    pub fn forget_canvas(&mut self, sid: &str) {
        let own = format!("{sid}.");
        self.mfd_pages.retain(|k, _| !k.starts_with(&own));
        self.foot_pages.retain(|k, _| !k.starts_with(&own));
        self.editor = Editor::default();
    }

    /// The canvas the editor works on: the one last clicked in while it is to be seen, the one
    /// shown, else one in its own window.
    pub fn edited_canvas(&self) -> Option<usize> {
        if !self.editing {
            return None;
        }
        let screens = &self.settings.layout.screens;
        let is = |si: &usize| screens[*si].canvas.is_some();
        let shown = self.shown_screen().filter(is);
        let last = self.editor.canvas.as_ref();
        last.and_then(|id| screens.iter().position(|s| s.id == *id))
            .filter(|si| is(si) && (screens[*si].detached || shown == Some(*si)))
            .or(shown)
            .or_else(|| (0..screens.len()).find(|si| is(si) && screens[*si].detached))
    }

    /// Beside the canvas in the editor: the chosen element, the canvas's size and the list of
    /// the elements there are.
    pub fn canvas_tools(&mut self, ui: &mut egui::Ui, si: usize, ops: &mut Vec<Op>) {
        let Some((sid, c)) = self
            .settings
            .layout
            .screens
            .get(si)
            .and_then(|s| Some((s.id.clone(), s.canvas.clone()?)))
        else {
            return;
        };
        // A number is held only while its element is there and chosen.
        let chosen = self.editor.chosen.as_ref();
        self.editor.place = self
            .editor
            .place
            .take()
            .filter(|(s, id, _)| chosen.is_some_and(|c| c.0 == *s && c.1 == *id))
            .filter(|(s, id, _)| *s == sid && c.get(*id).is_some());
        self.editor.carried = ui.input(|i| {
            let at = i.pointer.latest_pos()?;
            // Only Windows tells which window lies on top: elsewhere a canvas over this one may
            // be hidden behind it.
            if !cfg!(windows) && i.content_rect().contains(at) {
                return None;
            }
            let at = i.viewport().inner_rect?.min + at.to_vec2();
            let px = (at.to_vec2() * i.pixels_per_point()).to_pos2();
            Some((px, i.pointer.any_released()))
        });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let chosen = self
                    .editor
                    .chosen
                    .as_ref()
                    .filter(|(s, _)| *s == sid)
                    .and_then(|(_, id)| c.get(*id));
                match chosen {
                    Some(e) => self.element_tools(ui, si, &sid, e, ops),
                    None => {
                        heading(ui, &self.tr("canvas-title"));
                        self.canvas_size(ui, si, &c, ops);
                    }
                }
                heading(ui, &self.tr("canvas-elements"));
                ui.label(
                    RichText::new(self.tr("canvas-elements-hint"))
                        .color(col::muted())
                        .size(11.0),
                );
                let blocks: Vec<&str> = std::iter::once(MFD).chain(canvas::blocks()).collect();
                self.chips(ui, si, None, blocks.into_iter().map(String::from), ops);
                let ship = SHIP.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-ship"), ship, ops);
                let lamps = LAMPS.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-lamps"), lamps, ops);
                let charts = CHARTS.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-charts"), charts, ops);
                let info = INFO.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-info"), info, ops);
                let bio = BIO.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-bio"), bio, ops);
                let player = PLAYER.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-player"), player, ops);
                let tap = |(_, action, _): &(&str, &'static str, &str)| format!("{TAP}{action}");
                let own = CHARACTER.iter().map(tap);
                self.chips(ui, si, Some("block-character-actions"), own, ops);
                let emotes = EMOTES.iter().flat_map(|(_, l)| l.iter().map(tap));
                self.chips(ui, si, Some("block-emotes"), emotes, ops);
            });
    }

    /// Elements to add, as small buttons.
    fn chips(
        &mut self,
        ui: &mut egui::Ui,
        si: usize,
        title: Option<&str>,
        kinds: impl Iterator<Item = String>,
        ops: &mut Vec<Op>,
    ) {
        if let Some(t) = title {
            ui.add_space(6.0);
            ui.label(RichText::new(self.tr(t)).color(col::muted()).size(12.0));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for kind in kinds {
                let text = RichText::new(self.element_name(&kind))
                    .size(12.0)
                    .color(col::text());
                let r = ui.add(egui::Button::new(text).sense(Sense::click_and_drag()));
                if r.drag_started() {
                    r.dnd_set_drag_payload(Fresh(kind.clone()));
                }
                if r.clicked() {
                    self.add_element(si, &kind, None, ops);
                }
            }
        });
    }

    /// The chosen element: an MFD's page, its place and size, copy, to the front, remove.
    fn element_tools(
        &mut self,
        ui: &mut egui::Ui,
        si: usize,
        sid: &str,
        e: &Element,
        ops: &mut Vec<Op>,
    ) {
        heading(ui, &self.element_name(&e.kind));
        if e.kind == MFD {
            ui.label(
                RichText::new(self.tr("canvas-page"))
                    .color(col::muted())
                    .size(12.0),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for p in MfdPage::ALL {
                    if ui.selectable_label(e.page() == p, p.label()).clicked() {
                        self.mfd_pages.insert(mfd_key(sid, e.id), p);
                        self.foot_pages.remove(mfd_key(sid, e.id));
                        ops.push(Op::Canvas(si, Edit::Page(e.id, p)));
                    }
                }
            });
            ui.add_space(4.0);
        }
        let place = self.editor.place.take();
        let place = place.filter(|(s, id, _)| s == sid && *id == e.id);
        let mut r = place.map_or(e.rect, |(_, _, r)| r);
        let mut held = false;
        egui::Grid::new("canvas-place")
            .num_columns(4)
            .spacing(vec2(6.0, 4.0))
            .show(ui, |ui| {
                for (i, name) in ["X", "Y", "W", "H"].into_iter().enumerate() {
                    ui.label(RichText::new(name).color(col::muted()).size(12.0));
                    // An MFD's height follows its width.
                    let own = !(e.kind == MFD && i == 3);
                    let value = egui::DragValue::new(&mut r[i])
                        .speed(1.0)
                        .max_decimals(0)
                        .range(0.0..=canvas::SIDES.1)
                        // Not each digit typed.
                        .update_while_editing(false);
                    held |= ui.add_enabled(own, value).dragged();
                    if i == 1 {
                        ui.end_row();
                    }
                }
            });
        self.editor.place = held.then(|| (sid.to_string(), e.id, r));
        if !held && r != e.rect {
            ops.push(Op::Canvas(si, Edit::Place(e.id, r)));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            let button = |ui: &mut egui::Ui, glyph: &str, key: &str| {
                ui.button(format!("{glyph}  {}", self.tr(key))).clicked()
            };
            let copy = button(ui, icon::COPY, "canvas-copy");
            if button(ui, icon::STACK, "canvas-front") {
                ops.push(Op::Canvas(si, Edit::Front(e.id)));
            }
            if button(ui, icon::TRASH, "canvas-remove") {
                ops.push(Op::Canvas(si, Edit::Remove(e.id)));
            }
            if copy {
                ops.push(Op::Canvas(si, Edit::Copy(e.id)));
                self.choose_next(si);
            }
        });
    }

    /// The canvas's size, by hand or as one of the displays; and the canvas filling that display.
    fn canvas_size(&mut self, ui: &mut egui::Ui, si: usize, c: &Canvas, ops: &mut Vec<Op>) {
        let mut size = self.editor.size.unwrap_or(c.size);
        ui.horizontal(|ui| {
            let value = |v| {
                egui::DragValue::new(v)
                    .speed(2.0)
                    .max_decimals(0)
                    .range(canvas::SIDES.0..=canvas::SIDES.1)
                    .update_while_editing(false)
            };
            let [w, h] = &mut size;
            let a = ui.add(value(w));
            ui.label(RichText::new("×").color(col::muted()));
            let b = ui.add(value(h));
            let held = a.dragged() || b.dragged();
            self.editor.size = held.then_some(size);
            if !held && size != c.size {
                ops.push(Op::Canvas(si, Edit::Size(size)));
            }
        });
        let monitors = crate::platform::monitors();
        if monitors.is_empty() {
            return;
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.tr("canvas-displays"))
                .color(col::muted())
                .size(12.0),
        );
        for m in monitors {
            ui.horizontal(|ui| {
                let [w, h] = [m.rect[2], m.rect[3]];
                let same = c.size == [w, h];
                let text = format!("{}  {w:.0} × {h:.0}", icon::MONITOR);
                let r = ui
                    .selectable_label(same, text)
                    .on_hover_text(self.tr("canvas-as-display"));
                if r.clicked() && !same {
                    ops.push(Op::Canvas(si, Edit::Size([w, h])));
                }
                let text = format!("{}  {}", icon::ARROW_SQUARE_OUT, self.tr("canvas-show"));
                if ui.button(text).clicked() {
                    // Windows are placed in points, by the scale of the display they are on.
                    let k = ui.ctx().zoom_factor() * m.scale;
                    ops.push(Op::Fill(si, m.rect.map(|v| v / k), m.rect));
                }
            });
        }
    }
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).color(col::accent()).size(14.0).strong());
    ui.add_space(2.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The editor without a window: a canvas shown at half its size, the list beside it.
    struct Desk {
        ctx: egui::Context,
        app: CoPilot,
        si: usize,
        t: f64,
    }

    const VIEW: Vec2 = vec2(1304.0, 700.0);

    impl Desk {
        fn new(canvas: Canvas) -> Self {
            let ctx = egui::Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            // Nobody answers there.
            let settings = crate::settings::Settings {
                url: "http://127.0.0.1:9".into(),
                ..Default::default()
            };
            let mut app = CoPilot::new(&cc, settings);
            app.settings
                .layout
                .apply(Op::AddCanvas("Test".into(), canvas));
            app.editing = true;
            let si = app.settings.layout.screens.len() - 1;
            let mut d = Self {
                ctx,
                app,
                si,
                t: 0.0,
            };
            d.frame(Vec::new());
            d.frame(Vec::new());
            d
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.t += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, VIEW + vec2(300.0, 0.0))),
                time: Some(self.t),
                events,
                ..Default::default()
            };
            let mut ops = Vec::new();
            let (app, si) = (&mut self.app, self.si);
            let mut out = self.ctx.run_ui(input, |ui| {
                let part = |x: f32, w: f32| {
                    UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, 0.0), vec2(w, VIEW.y)))
                };
                app.canvas_tools(&mut ui.new_child(part(VIEW.x, 300.0)), si, &mut ops);
                app.canvas_ui(&mut ui.new_child(part(0.0, VIEW.x)), si, &mut ops);
            });
            // Nothing is painted here.
            out.textures_delta.clear();
            // Not by `apply_ops`, which saves the settings.
            for op in ops {
                self.app.settings.layout.apply(op);
            }
        }

        /// On the view from a point of the canvas.
        fn at(&self, x: f32, y: f32) -> Pos2 {
            let size = Vec2::from(self.canvas().size);
            let k = (VIEW.x / size.x).min(VIEW.y / size.y);
            ((VIEW - size * k) / 2.0 + vec2(x, y) * k).to_pos2()
        }

        fn canvas(&self) -> &Canvas {
            self.app.settings.layout.screens[self.si]
                .canvas
                .as_ref()
                .unwrap()
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.frame(vec![button(from, true)]);
            for i in 1..=5 {
                let p = from + (to - from) * (i as f32 / 5.0);
                self.frame(vec![egui::Event::PointerMoved(p)]);
            }
            self.frame(vec![button(to, false)]);
            self.frame(Vec::new());
        }
    }

    #[test]
    fn elements_are_moved_and_sized_with_the_pointer() {
        let mut c = Canvas::new([2608.0, 720.0]);
        c.apply(Edit::Add(MFD.into(), None));
        c.apply(Edit::Add("ship.gear".into(), Some([1500.0, 300.0])));
        let mut d = Desk::new(c);
        // The button, by its middle.
        let [x, y, w, h] = d.canvas().elements[1].rect;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        d.drag(d.at(cx, cy), d.at(cx + 400.0, cy + 100.0));
        assert_eq!(d.canvas().elements[1].rect, [x + 400.0, y + 100.0, w, h]);
        assert_eq!(d.app.editor.chosen.as_ref().map(|c| c.1), Some(2));
        // The MFD by its corner: larger and still square.
        let [x, y, w, h] = d.canvas().elements[0].rect;
        let from = (x + w - 6.0, y + h - 6.0);
        d.drag(d.at(from.0, from.1), d.at(from.0 + 100.0, from.1));
        let r = d.canvas().elements[0].rect;
        assert_eq!([r[0], r[1]], [x, y]);
        assert!((r[2] - w - 100.0).abs() < 10.0, "{r:?}");
        assert!((r[3] / r[2] - h / w).abs() < 1e-3, "{r:?}");
    }

    #[test]
    fn an_element_removed_while_dragged_leaves_nothing() {
        let mut c = Canvas::new([2608.0, 720.0]);
        c.apply(Edit::Add("ship.gear".into(), None));
        let mut d = Desk::new(c);
        let r = d.canvas().elements[0].rect;
        let place = rect(r);
        d.app.editor.held = Some(("screen-1".into(), 1, place, place));
        d.frame(Vec::new());
        assert!(d.app.editor.held.is_none());
    }

    #[test]
    fn every_element_is_drawn() {
        let mut c = Canvas::new([8000.0, 4000.0]);
        let mut kinds: Vec<String> = vec![MFD.into()];
        kinds.extend(canvas::blocks().map(String::from));
        for (id, _) in SHIP
            .iter()
            .chain(&LAMPS)
            .chain(&CHARTS)
            .chain(&INFO)
            .chain(&BIO)
            .chain(&PLAYER)
        {
            kinds.push(id.to_string());
        }
        let own = CHARACTER.iter();
        for (_, a, _) in own.chain(EMOTES.iter().flat_map(|(_, l)| l.iter())) {
            kinds.push(format!("{TAP}{a}"));
        }
        for k in &kinds {
            c.apply(Edit::Add(k.clone(), None));
        }
        assert_eq!(c.elements.len(), kinds.len());
        let d = Desk::new(c);
        assert!(kinds.iter().all(|k| d.app.element_name(k) != "Block"));
    }

    #[test]
    fn elements_come_from_the_list() {
        let mut d = Desk::new(Canvas::new([2608.0, 720.0]));
        // MFD is the first in the list: look for it down the side.
        let chip = (0..60)
            .map(|i| pos2(VIEW.x + 25.0, 40.0 + i as f32 * 8.0))
            .find(|p| {
                d.drag(*p, *p);
                !d.canvas().elements.is_empty()
            })
            .expect("a click adds one");
        assert_eq!(d.canvas().elements[0].kind, MFD);
        // The search may have clicked one of this computer's displays, which sets the size: a
        // new canvas. And the element's options push the list down: none chosen, as it was.
        d.app.settings.layout.screens[d.si].canvas = Some(Canvas::new([2608.0, 720.0]));
        d.app.editor.chosen = None;
        d.frame(Vec::new());
        d.drag(chip, d.at(2000.0, 360.0));
        let [e] = &d.canvas().elements[..] else {
            panic!("{:?}", d.canvas().elements);
        };
        assert_eq!(e.kind, MFD);
        let middle = rect(e.rect).center();
        assert!((middle - pos2(2000.0, 360.0)).length() < 15.0, "{middle:?}");
    }
}
