//! Draws a canvas ([crate::canvas]) and its editor: the elements are drawn at their real size
//! and the whole scaled to the window, so the editor shows what the display will. In the editor
//! an element is dragged to its place, sized by its corner, and new ones come from the list at
//! the side, each drawn there small (dragged out, or a click puts them where there is room).

use egui::{
    CursorIcon, FontId, Id, LayerId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder,
    Vec2, emath::TSTransform, pos2, vec2,
};
use sc_ui::{col, icon};

use crate::app::{CoPilot, MfdPage};
use crate::canvas::{
    self, BIO, CHARTS, CLOCK, Canvas, Edit, Element, FLIGHT, INFO, LAMPS, MFD, NUMBERS, PANEL,
    PLAYER, SHIP, TAP, TIMES, WEAPONS,
};
use crate::guides::{Guide, Hold};
use crate::interaction::{CHARACTER, EMOTES, MORE};
use crate::layout::Op;
use crate::telemetry;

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
    /// What it lines up with.
    guides: Vec<Guide>,
    /// The screen last edited, or whose tab was clicked: the editor opens with it.
    pub canvas: Option<String>,
    /// The canvas's size while it is dragged: applied when let go, as a smaller canvas moves and
    /// shrinks what lies on it.
    size: Option<[f32; 2]>,
    /// The element (screen, number) one of whose numbers is dragged, and its place then: applied
    /// when let go too.
    place: Option<(String, u32, [f32; 4])>,
    /// The name being typed, and its screen.
    pub name: Option<(String, String)>,
    /// The button that removes the screen was pressed once.
    remove: Option<String>,
}

impl Editor {
    /// The layout is another one now: nothing of it is held or half typed.
    pub fn let_go(&mut self) {
        (self.held, self.size, self.place) = (None, None, None);
        (self.name, self.remove) = (None, None);
        self.guides.clear();
    }
}

/// What several elements show, asked once a frame.
#[derive(Default)]
struct Shared {
    tiles: Option<Vec<crate::ship::Tile>>,
    lamps: Option<Vec<crate::ship::Tile>>,
    cards: Option<[crate::telemetry::Card; 6]>,
    body: Option<crate::bio::BioData>,
}

/// How a drag lands, by the keys held.
fn hold(ui: &egui::Ui) -> Hold {
    ui.input(|i| Hold {
        snap: !i.modifiers.alt,
        free: i.modifiers.command,
    })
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
    // Known by these names to the actions.
    if screen == canvas::BUILT_IN[0]
        && let Some(k) = crate::actions::MFDS.get((id as usize).wrapping_sub(1))
    {
        return k;
    }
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
        if kind == PANEL {
            return self.tr("canvas-panel");
        }
        let mut named = SHIP
            .iter()
            .chain(&LAMPS)
            .chain(&CHARTS)
            .chain(&NUMBERS)
            .chain(&FLIGHT)
            .chain(&TIMES)
            .chain(&INFO)
            .chain(&BIO)
            .chain(&PLAYER)
            .chain(&WEAPONS);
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
        let Some((sid, canvas, pinned)) = self.settings.layout.screens.get(si).map(|s| {
            let on_top = s.on_top.unwrap_or(self.settings.always_on_top);
            (s.id.clone(), s.canvas.clone(), s.detached && on_top)
        }) else {
            return;
        };
        let size = Vec2::from(canvas.size);
        let scale = (all.width() / size.x).min(all.height() / size.y);
        if !(scale.is_finite() && scale > 0.001) {
            return;
        }
        let origin = Rect::from_center_size(all.center(), size * scale)
            .min
            .round();
        // The one that is edited is in its own window too, at another scale.
        let view = ui.ctx().viewport_id();
        let layer = LayerId::new(ui.layer_id().order, Id::unique(("canvas", &sid, view)));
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
            self.canvas_back(&mut child, &canvas, scale);
        }
        let mut todo = Vec::new();
        // Nothing is held with no button down (an element removed while it was dragged).
        let idle = child.input(|i| !i.pointer.any_down() && !i.pointer.any_released());
        if self.editing && idle && self.editor.held.as_ref().is_some_and(|h| h.0 == sid) {
            self.editor.held = None;
        }
        let mut shared = Shared::default();
        let mut tag = None;
        let held = self.editor.held.clone().filter(|h| h.0 == sid);
        // What goes along with a panel that is moved.
        let with = held.as_ref().map(|(_, id, start, now)| {
            let moved = (start.size() - now.size()).length() < 0.01;
            let with = if moved {
                canvas.carried(*id)
            } else {
                Vec::new()
            };
            (with, now.min - start.min)
        });
        for e in &canvas.elements {
            let r = match (&held, &with) {
                (Some((_, id, _, now)), _) if *id == e.id => *now,
                (_, Some((with, by))) if with.contains(&e.id) => rect(e.rect).translate(*by),
                _ => rect(e.rect),
            };
            let mut at = child.new_child(
                UiBuilder::new()
                    .id_salt(("element", e.id))
                    .max_rect(r)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            at.set_clip_rect(r.expand(2.0).intersect(child.clip_rect()));
            let key = (e.kind == MFD).then(|| {
                let key = mfd_key(&sid, e.id);
                self.mfd_pages.entry(key).or_insert_with(|| e.page());
                if let Some(p) = e.foot_page() {
                    self.foot_pages.entry(key).or_insert(p);
                }
                key
            });
            if e.kind == PANEL {
                crate::app::cell_card(&mut at, &e.title, col::accent(), |_| {});
            } else {
                self.element(&mut at, r, &e.kind, key, &mut shared, &mut todo);
            }
            if self.editing {
                let hot = self.element_editor(&mut child, si, &sid, &canvas, e, r, scale, ops);
                let chosen = self.editor.chosen.as_ref();
                // One at a time: of the one under the pointer, else of the chosen one.
                if hot || tag.is_none() && chosen.is_some_and(|(s, id)| *s == sid && *id == e.id) {
                    tag = Some((e, r));
                }
            }
        }
        if self.editing {
            // After all elements, or those drawn later would cover it.
            if let Some((e, r)) = tag {
                self.element_tag(child.painter(), &e.kind, r, size, scale);
            }
            if self.editor.held.as_ref().is_some_and(|h| h.0 == sid) {
                draw_guides(child.painter(), &self.editor.guides, scale);
            }
            if let Some(d) = &self.settings.layout.device {
                // The button for the controls lies here on the device, in its points.
                let k = [0, 1].map(|i| canvas.size[i] / d.size[i].max(1.0));
                let k = k[0].max(k[1]);
                let at = pos2(canvas.size[0] / 2.0, 0.0);
                let r = Rect::from_center_size(at, Vec2::from(canvas::HANDLE) * vec2(k, 2.0 * k));
                let r = r.intersect(Rect::from_min_size(Pos2::ZERO, size));
                handle(child.painter(), r);
            }
            self.canvas_drop(&mut child, si, &canvas, to_global, scale, ops);
            self.canvas_keys(&child, si, &sid, &canvas, ops);
        }
        self.apply(todo);
    }

    /// Draws one element in `r`; `mfd`: the name of an MFD's page.
    fn element(
        &mut self,
        at: &mut egui::Ui,
        r: Rect,
        kind: &str,
        mfd: Option<&'static str>,
        shared: &mut Shared,
        todo: &mut Vec<crate::ship::Do>,
    ) {
        if let Some(key) = mfd {
            self.bare = true;
            self.mfd(at, todo, key);
            self.bare = false;
        } else if let Some(i) = SHIP.iter().position(|(id, _)| *id == kind) {
            let tiles = shared
                .tiles
                .get_or_insert_with(|| self.ship_tiles(at.ctx()));
            if let Some(t) = tiles.get(i) {
                self.ship_button(at, r.size(), t, todo);
            }
        } else if let Some(i) = LAMPS.iter().position(|(id, _)| *id == kind) {
            let lamps = shared.lamps.get_or_insert_with(|| self.lamp_tiles());
            self.ship_button(at, r.size(), &lamps[i], todo);
        } else if let Some(i) = CHARTS.iter().position(|(id, _)| *id == kind) {
            self.one_chart(at, r, i);
        } else if let Some(i) = NUMBERS.iter().position(|(id, _)| *id == kind) {
            self.one_number(at, r, i);
        } else if let Some(i) = FLIGHT.iter().position(|(id, _)| *id == kind) {
            self.one_flight(at, r, i);
        } else if let Some(i) = TIMES.iter().position(|(id, _)| *id == kind) {
            self.one_time(at, r, i);
        } else if let Some(i) = BIO.iter().position(|(id, _)| *id == kind) {
            let body = shared.body.get_or_insert_with(|| self.bio_data());
            self.one_bio(at, r, body, i);
        } else if let Some(i) = PLAYER.iter().position(|(id, _)| *id == kind) {
            self.one_player(at, r, i, todo);
        } else if let Some(i) = WEAPONS.iter().position(|(id, _)| *id == kind) {
            self.one_weapons(at, r, i, todo);
        } else if kind == CLOCK {
            crate::telemetry::clock_card(at.painter(), r);
        } else if let Some((_, name)) = INFO.iter().find(|(id, _)| *id == kind) {
            let cards = shared.cards.get_or_insert_with(|| self.session_cards());
            if let Some(c) = cards.iter().find(|c| c.label == *name) {
                c.fitted(at.painter(), r);
            }
        } else if let Some(item) = kind.strip_prefix(TAP).and_then(crate::interaction::item) {
            self.icon_tile(at, r, item, todo);
        } else {
            self.block(kind, at, todo);
        }
    }

    /// Behind the elements in the editor: the canvas with its grid; a click there chooses none.
    fn canvas_back(&mut self, ui: &mut egui::Ui, c: &Canvas, scale: f32) {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::from(c.size));
        if ui
            .interact(r, ui.scope_id().with("back"), Sense::click())
            .clicked()
        {
            self.editor.chosen = None;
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

    /// The name and the size of the element in `r`.
    fn element_tag(&self, p: &egui::Painter, kind: &str, r: Rect, canvas: Vec2, scale: f32) {
        let name = self.element_name(kind);
        let g = p.layout_no_wrap(
            format!("{name}   {:.0} × {:.0}", r.width(), r.height()),
            FontId::proportional(12.0 / scale),
            col::text(),
        );
        let tag = tag_place(r, g.size() + vec2(12.0, 6.0) / scale, canvas);
        p.rect_filled(tag, 0.0, col::deep());
        p.galley(tag.min + vec2(6.0, 3.0) / scale, g, col::text());
    }

    /// Over one element in the editor: drag it, pull its corner. Whether the pointer is on it.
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
    ) -> bool {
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
        }
        for (resp, sizing) in [(&body, false), (&pull, true)] {
            if resp.drag_started() {
                self.editor.held = Some((sid.to_string(), e.id, r, r));
            }
            if resp.dragged()
                && let Some((_, _, start, now)) = &mut self.editor.held
                && let Some(d) = resp.total_drag_delta()
            {
                let hold = hold(ui);
                *now = rect(if d == Vec2::ZERO {
                    // Pressing alone changes nothing.
                    place(*start)
                } else if sizing {
                    let to = Rect::from_min_size(start.min, (start.size() + d).max(Vec2::ZERO));
                    c.sized(&e.kind, e.id, place(to), hold)
                } else {
                    c.moved(&e.kind, Some(e.id), place(start.translate(d)), hold)
                });
                self.editor.guides = if d == Vec2::ZERO || !hold.snap {
                    Vec::new()
                } else {
                    c.guides(Some(e.id), place(*now), sizing)
                };
            }
            if resp.drag_stopped()
                && let Some((_, id, _, now)) = self.editor.held.take()
            {
                ops.push(Op::Canvas(si, Edit::Drop(id, place(now))));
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
            return hot;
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
        hot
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
        let on_canvas = |(at, released): (Pos2, bool)| {
            let at = to_global.inverse() * at;
            area.contains(at).then_some((at, released))
        };
        let Some((at, released)) = own.and_then(on_canvas) else {
            return;
        };
        let r = rect(c.dropped(&fresh.0, [at.x, at.y]));
        let p = ui.painter();
        draw_guides(p, &c.guides(None, place(r), false), scale);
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
        let ids = s.canvas.elements.iter().map(|e| e.id);
        let next = ids.max().unwrap_or(0) + 1;
        // A number used before may still have the page it was turned to.
        self.mfd_pages.remove(mfd_key(&s.id, next));
        self.foot_pages.remove(mfd_key(&s.id, next));
        self.editor.chosen = Some((s.id.clone(), next));
    }

    /// The chosen element by the keyboard: the arrows move it by a step, with Alt by a point, with
    /// Ctrl they size it by a point, with Shift they scale it; Delete removes it.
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
        let keys = ui.input(|i| i.modifiers);
        let step = if keys.alt || keys.command {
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
            if !pressed(key) {
                continue;
            }
            if keys.command {
                // An MFD's height follows its width.
                let square = e.kind == MFD;
                r[2] += if square { dx + dy } else { dx };
                r[3] += if square { 0.0 } else { dy };
                // At the edge of the canvas it does not start to move.
                r[2] = r[2].min(c.size[0] - r[0]);
                r[3] = r[3].min(c.size[1] - r[1]);
                if square {
                    r = c.scaled(MFD, e.rect, r[2] / e.rect[2]);
                }
            } else if keys.shift {
                // Up and to the right larger.
                r = c.scaled(&e.kind, r, 1.0 + (dx - dy) / r[2].max(1.0));
            } else {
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

    /// The MFDs of a screen start on their default pages.
    pub fn forget_pages(&mut self, sid: &str) {
        let own = format!("{sid}.");
        let named = sid == canvas::BUILT_IN[0];
        let gone = |k: &str| k.starts_with(&own) || named && crate::actions::is_mfd(k);
        self.mfd_pages.retain(|k, _| !gone(k));
        self.foot_pages.retain(|k, _| !gone(k));
    }

    /// A new canvas may have the id of one that is gone: nothing of that one is left.
    pub fn forget_canvas(&mut self, sid: &str) {
        self.forget_pages(sid);
        // A name typed for another one is still to be applied ([Self::settle_name]).
        self.editor = Editor {
            name: self.editor.name.take(),
            ..Default::default()
        };
    }

    /// A name still being typed when the editor went on to another screen or was closed.
    pub fn settle_name(&mut self) {
        let screens = &self.settings.layout.screens;
        let edited = self.edited_canvas().map(|si| &screens[si].id);
        if self
            .editor
            .name
            .as_ref()
            .is_some_and(|n| edited != Some(&n.0))
        {
            self.apply_name();
        }
    }

    /// The name being typed becomes that of its screen.
    pub fn apply_name(&mut self) {
        let screens = &self.settings.layout.screens;
        if let Some((sid, name)) = self.editor.name.take()
            && let Some(si) = screens.iter().position(|s| s.id == sid)
            && name.trim() != self.screen_name(si)
        {
            self.apply_ops(vec![Op::Rename(si, name)]);
        }
    }

    /// The canvas the editor works on.
    pub fn edited_canvas(&self) -> Option<usize> {
        self.shown_screen().filter(|_| self.editing)
    }

    /// Beside the canvas in the editor: the chosen element, the canvas's size and the list of
    /// the elements there are.
    pub fn canvas_tools(&mut self, ui: &mut egui::Ui, si: usize, ops: &mut Vec<Op>) {
        let Some((sid, c)) = self
            .settings
            .layout
            .screens
            .get(si)
            .map(|s| (s.id.clone(), s.canvas.clone()))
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
        self.device_tools(ui);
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
                        heading(ui, &self.tr("screen-new"));
                        self.canvas_name(ui, si, &sid, ops);
                        self.canvas_size(ui, si, &c, ops);
                    }
                }
                heading(ui, &self.tr("canvas-elements"));
                ui.label(
                    RichText::new(self.tr("canvas-elements-hint"))
                        .color(col::muted())
                        .size(11.0),
                );
                let mut shared = Shared::default();
                let blocks: Vec<&str> = [MFD, PANEL].into_iter().chain(canvas::blocks()).collect();
                let blocks = blocks.into_iter().map(String::from);
                self.chips(ui, si, None, 2, blocks, &mut shared, ops);
                let ship = SHIP.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-ship"), 3, ship, &mut shared, ops);
                let weapons = WEAPONS.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-weapons"), 3, weapons, &mut shared, ops);
                let lamps = LAMPS.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-lamps"), 3, lamps, &mut shared, ops);
                let flight = FLIGHT.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-flight"), 3, flight, &mut shared, ops);
                let (game, pc) = (..telemetry::PC, telemetry::PC..);
                for (title, list) in [
                    ("canvas-charts", &CHARTS[game]),
                    ("canvas-numbers", &NUMBERS[game]),
                    ("canvas-pc-charts", &CHARTS[pc.clone()]),
                    ("canvas-pc-numbers", &NUMBERS[pc]),
                ] {
                    let kinds = list.iter().map(|(id, _)| id.to_string());
                    self.chips(ui, si, Some(title), 3, kinds, &mut shared, ops);
                }
                let info = INFO.iter().chain(&TIMES).map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-info"), 3, info, &mut shared, ops);
                let bio = BIO.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-bio"), 3, bio, &mut shared, ops);
                let player = PLAYER.iter().map(|(id, _)| id.to_string());
                self.chips(ui, si, Some("canvas-player"), 3, player, &mut shared, ops);
                let tap = |(_, action, _): &(&str, &'static str, &str)| format!("{TAP}{action}");
                let own = CHARACTER.iter().map(tap);
                self.chips(
                    ui,
                    si,
                    Some("block-character-actions"),
                    3,
                    own,
                    &mut shared,
                    ops,
                );
                for (title, list) in MORE {
                    let kinds = list.iter().map(tap);
                    self.chips(ui, si, Some(title), 3, kinds, &mut shared, ops);
                }
                let emotes = EMOTES.iter().flat_map(|(_, l)| l.iter().map(tap));
                self.chips(ui, si, Some("block-emotes"), 3, emotes, &mut shared, ops);
            });
    }

    /// Elements to add, each drawn small with its name under it.
    #[allow(clippy::too_many_arguments)]
    fn chips(
        &mut self,
        ui: &mut egui::Ui,
        si: usize,
        title: Option<&str>,
        columns: usize,
        kinds: impl Iterator<Item = String>,
        shared: &mut Shared,
        ops: &mut Vec<Op>,
    ) {
        if let Some(t) = title {
            ui.add_space(6.0);
            ui.label(RichText::new(self.tr(t)).color(col::muted()).size(12.0));
        }
        const SPACE: f32 = 6.0;
        const NAME: f32 = 16.0;
        // The scroll bar lies over the right edge.
        let all = ui.available_width() - 8.0;
        let width = ((all - SPACE * (columns - 1) as f32) / columns as f32).floor();
        let size = vec2(width, (width * 0.58).round() + NAME);
        let kinds: Vec<String> = kinds.collect();
        for row in kinds.chunks(columns) {
            let (line, _) = ui.allocate_exact_size(vec2(all, size.y), Sense::hover());
            if !ui.is_rect_visible(line) {
                continue;
            }
            for (i, kind) in row.iter().enumerate() {
                let x = line.left() + i as f32 * (size.x + SPACE);
                let tile = Rect::from_min_size(pos2(x, line.top()), size);
                let r = self.chip(ui, tile, NAME, kind, shared);
                if r.drag_started() {
                    r.dnd_set_drag_payload(Fresh(kind.clone()));
                }
                if r.clicked() {
                    self.add_element(si, kind, None, ops);
                }
            }
        }
    }

    /// One of them: the element as it would lie on the canvas, scaled down.
    fn chip(
        &mut self,
        ui: &mut egui::Ui,
        tile: Rect,
        name: f32,
        kind: &str,
        shared: &mut Shared,
    ) -> egui::Response {
        let mut room = tile;
        room.max.y -= name;
        let size = Vec2::from(canvas::sizes(kind).map_or([100.0, 100.0], |s| s.1));
        let inner = room.shrink(3.0);
        let scale = (inner.width() / size.x)
            .min(inner.height() / size.y)
            .min(1.0);
        let min = inner.center() - size * scale / 2.0;
        ui.painter().rect_filled(room, 3.0, col::deep());
        // As on the canvas, on a layer of its own with a scale of its own.
        let layer = LayerId::new(ui.layer_id().order, Id::unique(("canvas-chip", kind)));
        let to_global = TSTransform::new(min.to_vec2(), scale);
        ui.ctx().set_sublayer(ui.layer_id(), layer);
        ui.ctx().set_transform_layer(layer, to_global);
        let r = Rect::from_min_size(Pos2::ZERO, size);
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("canvas-chip", kind))
                .layer_id(layer)
                .max_rect(r)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(to_global.inverse() * tile.intersect(ui.clip_rect()));
        let key = (kind == MFD).then(|| mfd_key("list", 0));
        // It is only a picture: nothing in it does anything.
        // Nor does a list in it take the wheel from the one it lies in.
        let wheel = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
        if kind == PANEL {
            let name = self.element_name(kind).to_uppercase();
            crate::app::cell_card(&mut child, &name, col::accent(), |_| {});
        } else {
            self.element(&mut child, r, kind, key, shared, &mut Vec::new());
        }
        ui.input_mut(|i| i.smooth_scroll_delta = wheel);
        // Over what the element itself takes.
        let resp = child
            .interact(
                to_global.inverse() * tile,
                child.scope_id().with("take"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Grab);
        let (frame, text) = if resp.hovered() || resp.dragged() {
            (col::glow(), col::text())
        } else {
            (col::line(), col::muted())
        };
        let p = ui.painter();
        p.rect_stroke(room, 3.0, Stroke::new(1.0, frame), StrokeKind::Inside);
        let g = crate::playerview::line(p, &self.element_name(kind), 10.5, text, tile.width());
        let at = pos2(tile.center().x - g.size().x / 2.0, room.bottom() + 2.0);
        p.galley(at, g, text);
        resp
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
            if let Some(p) = page_buttons(ui, &MfdPage::ALL, e.page()) {
                self.mfd_pages.insert(mfd_key(sid, e.id), p);
                self.foot_pages.remove(mfd_key(sid, e.id));
                ops.push(Op::Canvas(si, Edit::Page(e.id, p)));
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(self.tr("canvas-page-foot"))
                    .color(col::muted())
                    .size(12.0),
            );
            let foot = e.foot_page().unwrap_or_else(|| e.page().on_foot());
            if let Some(p) = page_buttons(ui, &MfdPage::ON_FOOT, foot) {
                self.foot_pages.insert(mfd_key(sid, e.id), p);
                ops.push(Op::Canvas(si, Edit::FootPage(e.id, p)));
            }
            ui.add_space(4.0);
        }
        if e.kind == PANEL {
            let label = RichText::new(self.tr("screen-rename"));
            ui.label(label.color(col::muted()).size(12.0));
            let mut title = e.title.clone();
            let field = sc_ui::text_field(&mut title)
                .id(Id::unique(("panel-title", sid, e.id)))
                .char_limit(40)
                .desired_width(200.0);
            if ui.add(field).changed() {
                ops.push(Op::Canvas(si, Edit::Title(e.id, title)));
            }
            let hint = RichText::new(self.tr("canvas-panel-hint"));
            ui.add(egui::Label::new(hint.color(col::muted()).size(11.0)).wrap());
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

    /// The canvas's name, and the button that removes it (pressed twice).
    fn canvas_name(&mut self, ui: &mut egui::Ui, si: usize, sid: &str, ops: &mut Vec<Op>) {
        let now = self.screen_name(si);
        // One typed for another canvas waits for [Self::settle_name].
        let typed = self.editor.name.take_if(|n| n.0 == sid);
        let mut name = typed.map_or_else(|| now.clone(), |n| n.1);
        let sure = self.editor.remove.as_deref() == Some(sid);
        let last = self.settings.layout.screens.len() == 1;
        ui.horizontal(|ui| {
            let r = ui.add(sc_ui::text_field(&mut name).desired_width(150.0));
            if r.has_focus() && self.editor.name.is_none() {
                self.editor.name = Some((sid.to_string(), name));
            } else if r.lost_focus() && name.trim() != now {
                ops.push(Op::Rename(si, name));
            }
            if last {
                return;
            }
            let text = match sure {
                true => format!("{}  {}", icon::TRASH, self.tr("canvas-remove-sure")),
                false => icon::TRASH.to_string(),
            };
            let r = ui.button(text).on_hover_text(self.tr("screen-delete"));
            if r.clicked() && sure {
                self.editor.remove = None;
                ops.push(Op::RemoveScreen(si));
            } else if r.clicked() {
                self.editor.remove = Some(sid.to_string());
            } else if sure && r.clicked_elsewhere() {
                self.editor.remove = None;
            }
        });
        ui.add_space(4.0);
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
            let hint = self.tr("canvas-size-hint");
            let (a, b) = (a.on_hover_text(&hint), b.on_hover_text(&hint));
            let held = a.dragged() || b.dragged();
            self.editor.size = held.then_some(size);
            let size = if size == c.size {
                size
            } else {
                c.size_by_hand(size)
            };
            if !held && size != c.size {
                ops.push(Op::Canvas(si, Edit::Size(size)));
            }
        });
        if self.settings.layout.device.is_some() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(self.tr("canvas-devices"))
                    .color(col::muted())
                    .size(12.0),
            );
            if let Some(device) = self.device_sizes(ui) {
                ops.push(Op::Device(device));
            }
            return;
        }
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
                let same = c.size == c.size_for([w, h]);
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

/// Where the tag of the element in `r` goes: over it, under it where there is no room, else into
/// it; never beyond the canvas's sides.
fn tag_place(r: Rect, size: Vec2, canvas: Vec2) -> Rect {
    let y = if r.top() >= size.y {
        r.top() - size.y
    } else if r.bottom() + size.y <= canvas.y {
        r.bottom()
    } else {
        r.top()
    };
    let x = r.left().min(canvas.x - size.x).max(0.0);
    Rect::from_min_size(pos2(x, y), size)
}

/// MFD pages to choose from, `now` the chosen one; the one clicked.
fn page_buttons(ui: &mut egui::Ui, pages: &[MfdPage], now: MfdPage) -> Option<MfdPage> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for p in pages {
            if ui.selectable_label(now == *p, p.label()).clicked() {
                clicked = Some(*p);
            }
        }
    });
    clicked
}

/// The button that opens the controls on a phone or tablet.
pub(crate) fn handle(p: &egui::Painter, r: Rect) {
    let pill = Rect::from_center_size(r.center(), vec2(44.0, 14.0));
    p.rect_filled(pill, 7.0, col::panel());
    p.rect_stroke(
        pill,
        7.0,
        Stroke::new(1.0, col::accent()),
        StrokeKind::Inside,
    );
    for x in [-9.0, 0.0, 9.0] {
        p.circle_filled(pill.center() + vec2(x, 0.0), 1.8, col::text());
    }
}

/// The lines and gaps an element lines up with while it is dragged.
fn draw_guides(p: &egui::Painter, guides: &[Guide], scale: f32) {
    let color = col::warn();
    let at = |p: [f32; 2]| pos2(p[0], p[1]);
    for g in guides {
        match *g {
            Guide::Line { a, b } => {
                let (a, b) = (at(a), at(b));
                let along = (b - a).normalized() * 12.0 / scale;
                p.extend(egui::Shape::dashed_line(
                    &[a - along, b + along],
                    Stroke::new(1.5 / scale, color),
                    6.0 / scale,
                    3.0 / scale,
                ));
            }
            Guide::Gap { a, b } => {
                let (a, b) = (at(a), at(b));
                let tick = (b - a).normalized().rot90() * 6.0 / scale;
                let stroke = Stroke::new(2.0 / scale, color);
                p.line_segment([a, b], stroke);
                p.line_segment([a - tick, a + tick], stroke);
                p.line_segment([b - tick, b + tick], stroke);
            }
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
                .apply(Op::AddCanvas("Test".into(), canvas, None));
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
            &self.app.settings.layout.screens[self.si].canvas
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
    fn the_arrows_move_size_and_scale() {
        let mut c = Canvas::new([2608.0, 720.0]);
        c.apply(Edit::Add("ship.gear".into(), None));
        c.apply(Edit::Place(1, [100.0, 100.0, 160.0, 80.0]));
        c.apply(Edit::Add(MFD.into(), None));
        c.apply(Edit::Place(2, [600.0, 100.0, 300.0, 300.0]));
        let mut d = Desk::new(c);
        let press = |d: &mut Desk, id: u32, key, modifiers| {
            let sid = d.app.settings.layout.screens[d.si].id.clone();
            d.app.editor.chosen = Some((sid, id));
            d.frame(vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
            ]);
            d.frame(vec![egui::Event::ModifiersChanged(Default::default())]);
            d.canvas().get(id).unwrap().rect
        };
        use egui::{Key, Modifiers};
        let r = press(&mut d, 1, Key::ArrowRight, Modifiers::NONE);
        assert_eq!(r, [110.0, 100.0, 160.0, 80.0]);
        let r = press(&mut d, 1, Key::ArrowUp, Modifiers::ALT);
        assert_eq!(r, [110.0, 99.0, 160.0, 80.0]);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let r = press(&mut d, 1, Key::ArrowRight, ctrl);
        assert_eq!(r, [110.0, 99.0, 161.0, 80.0]);
        let r = press(&mut d, 1, Key::ArrowUp, ctrl);
        assert_eq!(r, [110.0, 99.0, 161.0, 79.0]);
        let r = press(&mut d, 1, Key::ArrowRight, Modifiers::SHIFT);
        assert!((r[2] - 171.0).abs() < 0.01 && (r[2] / r[3] - 161.0 / 79.0).abs() < 1e-3);
        // An MFD by a point both ways, still square.
        let [.., w, h] = d.canvas().get(2).unwrap().rect;
        let r = press(&mut d, 2, Key::ArrowDown, ctrl);
        assert!((r[2] - w - 1.0).abs() < 0.01, "{r:?}");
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
    fn the_tag_is_beside_its_element_and_on_the_canvas() {
        let (size, canvas) = (vec2(200.0, 20.0), vec2(1000.0, 300.0));
        let at = |x, y, h| {
            let r = Rect::from_min_size(pos2(x, y), vec2(80.0, h));
            tag_place(r, size, canvas).min
        };
        assert_eq!(at(100.0, 100.0, 80.0), pos2(100.0, 80.0));
        assert_eq!(at(100.0, 10.0, 80.0), pos2(100.0, 90.0));
        assert_eq!(at(100.0, 0.0, 300.0), pos2(100.0, 0.0));
        assert_eq!(at(900.0, 100.0, 80.0), pos2(800.0, 80.0));
    }

    #[test]
    fn every_element_is_drawn() {
        let mut c = Canvas::new([8000.0, 4000.0]);
        let mut kinds: Vec<String> = vec![MFD.into(), PANEL.into()];
        kinds.extend(canvas::blocks().map(String::from));
        for (id, _) in SHIP
            .iter()
            .chain(&LAMPS)
            .chain(&CHARTS)
            .chain(&NUMBERS)
            .chain(&FLIGHT)
            .chain(&TIMES)
            .chain(&INFO)
            .chain(&BIO)
            .chain(&PLAYER)
            .chain(&WEAPONS)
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
    fn an_mfd_starts_on_its_default_pages() {
        let mut c = Canvas::new([2608.0, 720.0]);
        for _ in 0..2 {
            c.apply(Edit::Add(MFD.into(), None));
        }
        c.apply(Edit::Page(1, MfdPage::Weapons));
        c.apply(Edit::FootPage(1, MfdPage::Server));
        c.apply(Edit::Page(2, MfdPage::Status));
        let mut d = Desk::new(c);
        let sid = d.app.settings.layout.screens[d.si].id.clone();
        let pages = |d: &Desk| [1, 2].map(|id| d.app.mfd_page(mfd_key(&sid, id)));
        assert_eq!(pages(&d), [MfdPage::Weapons, MfdPage::Status]);
        // On foot the one chosen for it, else the one that goes with the vehicle's.
        d.app.left_seat = true;
        d.frame(Vec::new());
        assert_eq!(pages(&d), [MfdPage::Server, MfdPage::Player]);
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
        d.app.settings.layout.screens[d.si].canvas = Canvas::new([2608.0, 720.0]);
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
