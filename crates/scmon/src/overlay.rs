//! The overlay on top of the game (borderless or windowed; exclusive full screen draws over
//! every window). Every element is a small transparent window of its own, so the game's picture
//! is covered only where there is something to read. They never take clicks or the focus, except
//! while the layout is edited: then they are dragged into place and sized by their corner.
//!
//! The main window says what they show (`logic`, which runs in the tray too); the windows,
//! viewports of their own, only draw it and keep themselves in place.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use sc_ui::skin::{self, Skin};
use sc_ui::{Skinned as _, col};
use scmon_model::{
    ActiveMessage, Hotkey, MessageStyle, OVERLAY_SCALE, OverlayElement, OverlaySettings, ScanArea,
};

use crate::platform::{self, HotkeyThread, Screen};

/// The screen height at which an element's sizes below are pixels.
const DESIGN_HEIGHT: f32 = 1080.0;
/// The size changes in these steps while the corner is pulled: every size is a new set of
/// letters in the font's texture.
const SCALE_STEP: f32 = 0.05;
/// The scan area's size changes in these steps, in design pixels.
const AREA_STEP: f32 = 5.0;
/// The widest message; a longer one is cut.
const MESSAGE_WIDTH: f32 = 900.0;
/// The room for a result under it.
const SCAN_RESULT: f32 = 44.0;
/// How long the game shows that the key combination has hidden the overlay, or shown it again.
const NOTICE: Duration = Duration::from_secs(3);
/// The corner that changes the size, in points.
const GRIP: f32 = 18.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    Warnings,
    Scan,
    Panel,
}

impl Element {
    pub const ALL: [Element; 3] = [Element::Warnings, Element::Scan, Element::Panel];

    fn viewport(self) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(("overlay", self as u8))
    }

    pub fn settings(self, s: &OverlaySettings) -> &OverlayElement {
        match self {
            Element::Warnings => &s.warnings,
            Element::Scan => &s.scan,
            Element::Panel => &s.panel,
        }
    }

    pub fn settings_mut(self, s: &mut OverlaySettings) -> &mut OverlayElement {
        match self {
            Element::Warnings => &mut s.warnings,
            Element::Scan => &mut s.scan,
            Element::Panel => &mut s.panel,
        }
    }
}

/// What an element shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// The messages in force, the most urgent first and largest.
    Warnings(Vec<ActiveMessage>),
    /// What the scanned number can be, right under it; while the layout is edited also where the
    /// number is expected, with a hint.
    Scan {
        found: Vec<String>,
        hint: Option<String>,
    },
    /// The side panel: its tabs, the open one and that one's rows.
    Panel {
        tabs: Vec<String>,
        open: usize,
        rows: Vec<(String, String)>,
    },
}

/// What one element's window draws and where it belongs.
#[derive(Debug, Clone, PartialEq)]
struct Frame {
    content: Content,
    look: OverlayElement,
    /// Of the scan element.
    area: ScanArea,
    screen: Screen,
    skin: Skin,
    editing: bool,
}

/// Shared between the main window and one element's window.
#[derive(Default)]
struct Slot {
    frame: Option<Frame>,
    /// It has been put where `Frame::look` says; while editing it then goes where it is dragged.
    placed: bool,
    /// The size at which its frame was taken away.
    cut: Option<Vec2>,
    /// Where it was dragged and how large it was made, until the main window takes it.
    moved: Option<(OverlayElement, ScanArea)>,
}

fn lock(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Overlay {
    slots: [Arc<Mutex<Slot>>; 3],
    /// Flipped by the key combination.
    hidden: Arc<AtomicBool>,
    /// When it was.
    pressed: Arc<Mutex<Option<Instant>>>,
    hotkey: Option<HotkeyThread>,
    /// The combination the system has now.
    hotkey_set: Option<Hotkey>,
    /// The layout is being edited.
    pub editing: bool,
    /// What it looks like now.
    pub skin: Skin,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            slots: Default::default(),
            hidden: Default::default(),
            pressed: Default::default(),
            hotkey: None,
            hotkey_set: None,
            editing: false,
            skin: sc_ui::skin::DEFAULT,
        }
    }
}

impl Overlay {
    /// Registers the key combination, or takes it back (`None`: the overlay is off, or a new
    /// combination is being pressed in the settings).
    pub fn set_hotkey(&mut self, ctx: &egui::Context, key: Option<Hotkey>) {
        if self.hotkey_set == key {
            return;
        }
        if self.hotkey.is_none() {
            let (hidden, pressed) = (self.hidden.clone(), self.pressed.clone());
            let ctx = ctx.clone();
            self.hotkey = platform::hotkey(Box::new(move || {
                hidden.fetch_xor(true, Ordering::Relaxed);
                *pressed.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
                ctx.request_repaint();
            }));
        }
        if let Some(h) = &self.hotkey {
            h.set(key);
        }
        self.hotkey_set = key;
    }

    /// Another program has the key combination.
    pub fn hotkey_refused(&self) -> bool {
        self.hotkey_set.is_some() && self.hotkey.as_ref().is_some_and(HotkeyThread::refused)
    }

    /// Shows it again: without the key combination nothing else could.
    pub fn unhide(&self) {
        self.hidden.store(false, Ordering::Relaxed);
    }

    pub fn hidden(&self) -> bool {
        self.hidden.load(Ordering::Relaxed)
    }

    /// The key combination was just pressed: the game shows what it did.
    pub fn notice(&self) -> bool {
        let pressed = self.pressed.lock().unwrap_or_else(PoisonError::into_inner);
        pressed.is_some_and(|at| at.elapsed() < NOTICE)
    }

    /// Whether the element has a window.
    pub fn is_open(ctx: &egui::Context, element: Element) -> bool {
        ctx.input(|i| i.raw.viewports.contains_key(&element.viewport()))
    }

    /// Shows the elements that have something to say on `screen` and closes the windows of the
    /// others; called on every frame of the main window. While editing, `settings` gets where
    /// the elements were dragged and their new sizes.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        settings: &mut OverlaySettings,
        screen: Option<Screen>,
        content: impl Fn(Element) -> Option<Content>,
    ) {
        let panel = settings.panel.show;
        let notice = self.notice();
        for (element, slot) in Element::ALL.into_iter().zip(&self.slots) {
            let mut area = settings.scan_area;
            let look = element.settings_mut(settings);
            let mut s = lock(slot);
            if let Some((moved, new)) = s.moved.take().filter(|_| self.editing) {
                // Its other values may have changed in the settings meanwhile.
                (look.x, look.y, look.scale) = (moved.x, moved.y, moved.scale);
                if element == Element::Scan {
                    area = new;
                }
                if let Some(f) = &mut s.frame {
                    (f.look, f.area) = (*look, area);
                }
            }
            let look = *look;
            // The panel needs the place of the scanned number too.
            let show = look.show
                || (self.editing && panel && element == Element::Scan)
                || (notice && element == Element::Warnings);
            let frame = screen.filter(|_| show).and_then(|screen| {
                Some(Frame {
                    content: content(element)?,
                    look,
                    area,
                    screen,
                    skin: self.skin,
                    editing: self.editing,
                })
            });
            if element == Element::Scan {
                settings.scan_area = area;
            }
            let Some(frame) = frame else {
                *s = Slot::default();
                continue;
            };
            let changed = s.frame.as_ref() != Some(&frame);
            if s.frame.as_ref().is_none_or(|f| {
                (f.look.x, f.look.y, f.screen, f.editing)
                    != (frame.look.x, frame.look.y, frame.screen, frame.editing)
            }) {
                s.placed = false;
            }
            // A guess for the first moment; the window corrects it itself (its size and the
            // scaling of its screen are not known here).
            let ppp = ctx.pixels_per_point();
            let start = pos2(
                frame.screen.x as f32 + frame.look.x * frame.screen.width as f32,
                frame.screen.y as f32 + frame.look.y * frame.screen.height as f32,
            ) / ppp;
            s.frame = Some(frame);
            drop(s);
            if changed {
                ctx.request_repaint_of(element.viewport());
            }
            let builder = egui::ViewportBuilder::default()
                .with_title(platform::OVERLAY_TITLE)
                .with_decorations(false)
                .with_transparent(true)
                .with_resizable(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_active(false)
                .with_mouse_passthrough(!self.editing);
            // Only for a new window: later it would fight the drag.
            let id = element.viewport();
            let (open, minimized) = ctx.input(|i| {
                let minimized = i.viewport().minimized == Some(true);
                (i.raw.viewports.contains_key(&id), minimized)
            });
            if !open && minimized {
                // eframe opens no window while the main one is minimized, unless it is painted.
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            }
            let builder = if open {
                builder
            } else {
                builder.with_position(start).with_inner_size([8.0, 8.0])
            };
            let slot = slot.clone();
            ctx.show_viewport_deferred(id, builder, move |ui, _| draw(ui, &slot));
        }
    }
}

/// Where on the desktop the scan signature is expected.
pub fn scan_zone(look: &OverlayElement, area: ScanArea, screen: Screen) -> Screen {
    let unit = screen.height as f32 / DESIGN_HEIGHT;
    let min = min_of(look, scan_size(area, look.scale) * unit, screen);
    let zone = vec2(area.width, area.height) * unit;
    Screen {
        x: min.x as i32,
        y: min.y as i32,
        width: zone.x.round() as i32,
        height: zone.y.round() as i32,
    }
}

/// The scan element, in design pixels: the place of the number and the result under it.
fn scan_size(area: ScanArea, scale: f32) -> Vec2 {
    vec2(area.width, area.height + SCAN_RESULT * scale)
}

/// The area at which the scan element has the size `to` (design pixels), in steps.
fn area_of(to: Vec2, scale: f32) -> ScanArea {
    let step = |v: f32| (v / AREA_STEP).round() * AREA_STEP;
    ScanArea {
        width: step(to.x),
        height: step(to.y - SCAN_RESULT * scale),
    }
    .checked()
}

/// Where an element of `size` with its top left at `min` is, as [`OverlayElement::x`] and `y`.
fn place_of(min: Vec2, size: Vec2, screen: Screen) -> [f32; 2] {
    let along = |at: f32, size: f32, from: i32, length: i32| {
        let free = length as f32 - size;
        if free < 1.0 {
            return 0.5;
        }
        let v = ((at - from as f32) / free).clamp(0.0, 1.0);
        (v * 10_000.0).round() / 10_000.0
    };
    [
        along(min.x, size.x, screen.x, screen.width),
        along(min.y, size.y, screen.y, screen.height),
    ]
}

/// The top left of an element of `size`: the opposite of [`place_of`].
fn min_of(look: &OverlayElement, size: Vec2, screen: Screen) -> Vec2 {
    vec2(
        screen.x as f32 + look.x * (screen.width as f32 - size.x),
        screen.y as f32 + look.y * (screen.height as f32 - size.y),
    )
    .round()
}

/// One element's window: its content, the window made as large as it and kept in its place.
fn draw(root: &mut egui::Ui, slot: &Mutex<Slot>) {
    let ctx = root.ctx().clone();
    let Some(frame) = lock(slot).frame.clone() else {
        return;
    };
    let ppp = ctx.pixels_per_point();
    let unit = frame.screen.height as f32 / DESIGN_HEIGHT * frame.look.scale / ppp;
    let panel = egui::Frame::NONE.fill(Color32::TRANSPARENT);
    egui::CentralPanel::default().frame(panel).show(root, |ui| {
        let mut painter = ui.painter().clone();
        painter.set_opacity(frame.look.opacity);
        let min = ui.max_rect().min;
        let size = skin::with(frame.skin, || paint(&painter, min, unit, &frame));
        let size = (size * ppp).ceil() / ppp;
        let rect = Rect::from_min_size(min, size);

        let (inner, outer) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect)
        });
        let near = |a: Vec2, b: Vec2| (a - b).abs().max_elem() * ppp <= 1.0;
        let sized = inner.is_some_and(|r| near(r.size(), size));
        if !sized {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        // A new window, or a new size.
        let cut = inner.map(|r| r.size());
        if lock(slot).cut != cut {
            platform::plain_overlays();
            lock(slot).cut = cut;
        }
        // Everything about places in physical pixels: screens may be scaled differently.
        let at = outer.map(|r| r.min.to_vec2() * ppp);
        let want = match &frame.content {
            // Only the result, in the middle under the place of the number.
            Content::Scan { hint: None, .. } => {
                let zone = scan_zone(&frame.look, frame.area, frame.screen);
                let left = zone.x as f32 + (zone.width as f32 - size.x * ppp) / 2.0;
                vec2(left.round(), (zone.y + zone.height) as f32)
            }
            _ => min_of(&frame.look, size * ppp, frame.screen),
        };
        let there = at.is_some_and(|at| (at - want).abs().max_elem() <= 1.0);
        let placed = {
            let mut s = lock(slot);
            s.placed |= sized && there;
            s.placed
        };
        if !(frame.editing && placed) {
            if !there {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition((want / ppp).to_pos2()));
            }
            if !frame.editing {
                return;
            }
        }
        let (mut scale, mut area) = (frame.look.scale, frame.area);
        if let Some(to) = edit(ui, rect) {
            match frame.content {
                Content::Scan { .. } => area = area_of(to * scale / unit, scale),
                _ => scale = pulled(scale, to.x / rect.width()),
            }
        }
        if let (true, true, Some(at)) = (placed, sized, at) {
            let [x, y] = place_of(at, size * ppp, frame.screen);
            // An untouched element keeps its place to the last digit.
            let look = OverlayElement {
                x,
                y,
                scale,
                ..frame.look
            };
            if scale != frame.look.scale || area != frame.area || !there {
                let mut s = lock(slot);
                s.moved = Some((look, area));
                drop(s);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }
    });
}

/// The editing marks: a frame to drag it by and a corner that changes its size. Returns the size
/// it is pulled to.
fn edit(ui: &mut egui::Ui, rect: Rect) -> Option<Vec2> {
    let ctx = ui.ctx().clone();
    let painter = ui.painter();
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.5, sc_ui::GLOW),
        StrokeKind::Inside,
    );
    let grip = Rect::from_min_max(rect.max - Vec2::splat(GRIP), rect.max);
    painter.add(egui::Shape::convex_polygon(
        vec![grip.right_top(), grip.right_bottom(), grip.left_bottom()],
        sc_ui::GLOW,
        Stroke::NONE,
    ));
    let body = ui
        .interact(rect, ui.scope_id().with("move"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    let corner = ui
        .interact(grip, ui.scope_id().with("size"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
    if body.drag_started() {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if !corner.dragged() {
        return None;
    }
    let at = corner.interact_pointer_pos()?;
    // The corner stays as far from the pointer as it was when it was taken.
    let id = corner.id.with("inside");
    if corner.drag_started() {
        let pressed = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        ui.data_mut(|d| d.insert_temp(id, rect.max - pressed));
    }
    let inside: Vec2 = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    Some(at + inside - rect.min)
}

/// The scale after the corner was pulled to `ratio` of the element's width.
fn pulled(scale: f32, ratio: f32) -> f32 {
    let new = ((scale * ratio) / SCALE_STEP).round() * SCALE_STEP;
    // 1.1500001 would be kept so in the settings file.
    ((new * 100.0).round() / 100.0).clamp(*OVERLAY_SCALE.start(), *OVERLAY_SCALE.end())
}

/// The overlay's font family, see [`add_fonts`].
const HUD_FONT: &str = "hud";

/// The overlay's lettering, like the game's own notices: ScMon HUD, made from Chakra Petch by
/// tools/font/make.py, and Exo 2 for the Russian letters it lacks (both SIL Open Font License, see
/// NOTICE).
pub fn add_fonts(fonts: &mut egui::FontDefinitions) {
    let mut family = Vec::new();
    // egui centres the second font's rows in the first one's: without the shift its letters would
    // stand lower.
    for (name, data, y_offset_factor) in [
        (
            "scmon-hud",
            &include_bytes!("../assets/fonts/ScMonHud.ttf")[..],
            0.0,
        ),
        (
            "exo2",
            &include_bytes!("../assets/fonts/Exo2-SemiBold.ttf")[..],
            -0.057,
        ),
    ] {
        let data = egui::FontData::from_static(data).tweak(egui::FontTweak {
            y_offset_factor,
            ..Default::default()
        });
        fonts.font_data.insert(name.into(), Arc::new(data));
        family.push(name.to_owned());
    }
    let rest = fonts.families.get(&egui::FontFamily::Proportional);
    family.extend(rest.into_iter().flatten().cloned());
    let hud = egui::FontFamily::Name(HUD_FONT.into());
    fonts.families.insert(hud, family);
}

fn hud_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(HUD_FONT.into()))
}

/// Text as on the ship's own HUD, right over the game's picture: no box, only a soft dark edge,
/// which keeps it readable in front of a bright sky, and over it a faint glow like the game's.
fn hud_text(
    p: &egui::Painter,
    at: egui::Pos2,
    g: Arc<egui::Galley>,
    color: Color32,
    glow: Color32,
    unit: f32,
) {
    let ring = |radius: f32, steps: usize, color: Color32| {
        for i in 0..steps {
            let angle = i as f32 * std::f32::consts::TAU / steps as f32;
            let around = Vec2::angled(angle) * radius * unit;
            p.galley_with_override_text_color(at + around, g.clone(), color);
        }
    };
    for (radius, alpha) in [(3.0, 16), (2.0, 32), (1.0, 64)] {
        ring(radius, 8, Color32::from_black_alpha(alpha));
    }
    for (radius, alpha) in [(4.0, 0.025), (3.0, 0.03), (2.0, 0.035)] {
        ring(radius, 12, glow.gamma_multiply(alpha));
    }
    p.galley_with_override_text_color(at, g.clone(), color);
}

/// Pale in the middle, the color around it, as the game writes its notices.
fn pale(color: Color32) -> Color32 {
    color.lerp_to_gamma(Color32::WHITE, 0.6)
}

/// Draws the content from `min` on, `unit` points to a design pixel, and returns its size.
fn paint(p: &egui::Painter, min: egui::Pos2, unit: f32, frame: &Frame) -> Vec2 {
    let font = |size: f32| hud_font(size * unit);
    let text = |s: &str, size: f32, color| p.layout_no_wrap(s.to_owned(), font(size), color);
    let back = |rect: Rect, line: Color32| {
        let radius = 4.0 * unit;
        p.skin_fill(rect, radius, col::deep().gamma_multiply(0.85));
        p.skin_frame(
            rect,
            radius,
            Stroke::new(1.5 * unit, line),
            StrokeKind::Inside,
        );
    };
    match &frame.content {
        Content::Warnings(list) => {
            let lines: Vec<_> = list
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let glow = sc_ui::message_color(m);
                    // News is no alarm: smaller, and pale as the game's own notices.
                    let (words, size, color) = match m.style {
                        MessageStyle::Notice => {
                            (m.text.clone(), if i == 0 { 26.0 } else { 20.0 }, pale(glow))
                        }
                        _ => {
                            let size = if i == 0 { 34.0 } else { 22.0 };
                            (sc_ui::spaced(&m.text), size, glow)
                        }
                    };
                    let mut job = LayoutJob::simple_singleline(words, font(size), color);
                    job.wrap = TextWrapping::truncate_at_width(MESSAGE_WIDTH * unit);
                    (p.layout_job(job), color, glow)
                })
                .collect();
            let width = lines.iter().map(|(g, ..)| g.size().x).fold(0.0, f32::max);
            let height: f32 = lines.iter().map(|(g, ..)| g.size().y).sum();
            let size = vec2(width, height) + vec2(48.0, 20.0) * unit;
            let mut y = min.y + 10.0 * unit;
            for (g, color, glow) in lines {
                let at = pos2(min.x + (size.x - g.size().x) / 2.0, y);
                y += g.size().y;
                hud_text(p, at, g, color, glow, unit);
            }
            size
        }
        Content::Scan { found, hint } => {
            let pale = pale(col::glow());
            let mut lines: Vec<_> = found.iter().map(|f| text(f, 26.0, col::glow())).collect();
            let draw = |lines: &[Arc<egui::Galley>], min: egui::Pos2, width: f32| {
                let mut y = min.y;
                for g in lines {
                    let at = pos2(min.x + (width - g.size().x) / 2.0, y);
                    y += g.size().y;
                    hud_text(p, at, g.clone(), pale, col::glow(), unit);
                }
            };
            let Some(hint) = hint else {
                // Around it room for the dark edge and the glow.
                let width = lines.iter().map(|g| g.size().x).fold(0.0, f32::max);
                let height: f32 = lines.iter().map(|g| g.size().y).sum();
                draw(&lines, min + Vec2::splat(4.0 * unit), width);
                return vec2(width, height) + Vec2::splat(8.0 * unit);
            };
            let scale = frame.look.scale;
            let one = unit / scale;
            let area = vec2(frame.area.width, frame.area.height);
            let zone = Rect::from_min_size(min, area * one);
            p.skin_fill(zone, 0.0, col::deep().gamma_multiply(0.4));
            let line = Stroke::new(1.5 * unit, col::accent());
            p.skin_frame(zone, 0.0, line, StrokeKind::Inside);
            // As large as it fits; a small box shows only its frame, the page says what it is for.
            let hint = [17.0, 14.0, 11.0].into_iter().find_map(|size| {
                let width = zone.width() - 16.0 * one;
                let font = hud_font(size * one);
                let job = LayoutJob::simple(hint.clone(), font, col::text(), width);
                let g = p.layout_job(job);
                let fits = g.size().x <= width && g.size().y <= zone.height() - 8.0 * one;
                fits.then_some(g)
            });
            if let Some(hint) = hint {
                let at = zone.center() - hint.size() / 2.0;
                hud_text(p, at, hint, col::text(), col::accent(), one);
            }
            // Its window is as wide as the box: a wider sample is made to fit.
            let wide = lines.iter().map(|g| g.size().x).fold(1.0, f32::max);
            let fit = (zone.width() / wide).min(1.0);
            if fit < 1.0 {
                lines = found
                    .iter()
                    .map(|f| text(f, 26.0 * fit * 0.95, col::glow()))
                    .collect();
            }
            draw(
                &lines,
                zone.left_bottom() + vec2(0.0, 4.0 * unit),
                zone.width(),
            );
            scan_size(frame.area, scale) * one
        }
        Content::Panel { tabs, open, rows } => {
            let (width, tab, row) = (360.0 * unit, 36.0 * unit, 30.0 * unit);
            let size = vec2(width, tab + row * rows.len() as f32 + 12.0 * unit);
            let rect = Rect::from_min_size(min, size);
            back(rect, col::line_strong());
            let each = width / tabs.len().max(1) as f32;
            for (i, t) in tabs.iter().enumerate() {
                let r = Rect::from_min_size(min + vec2(each * i as f32, 0.0), vec2(each, tab));
                let color = if i == *open {
                    col::text()
                } else {
                    col::muted()
                };
                p.text(r.center(), Align2::CENTER_CENTER, t, font(15.0), color);
                if i == *open {
                    p.hline(
                        r.x_range(),
                        r.bottom(),
                        Stroke::new(2.0 * unit, col::accent()),
                    );
                }
            }
            let clip = p.with_clip_rect(rect.shrink(2.0 * unit));
            for (i, (name, value)) in rows.iter().enumerate() {
                let y = min.y + tab + 6.0 * unit + row * (i as f32 + 0.5);
                let (l, r) = (rect.left() + 14.0 * unit, rect.right() - 14.0 * unit);
                let value = clip.text(
                    pos2(r, y),
                    Align2::RIGHT_CENTER,
                    value,
                    font(15.0),
                    col::muted(),
                );
                let mut job = LayoutJob::simple_singleline(name.clone(), font(16.0), col::text());
                job.wrap = TextWrapping::truncate_at_width(value.left() - l - 10.0 * unit);
                let name = p.layout_job(job);
                clip.galley(pos2(l, y - name.size().y / 2.0), name, col::text());
            }
            size
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [Screen; 3] = [
        Screen {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        // Left of the main one.
        Screen {
            x: -3840,
            y: -200,
            width: 3840,
            height: 2160,
        },
        Screen {
            x: 1920,
            y: 0,
            width: 5120,
            height: 1440,
        },
    ];

    /// An element is wholly on its screen at every edge, and its place is found again.
    #[test]
    fn places_come_back() {
        let size = vec2(360.0, 140.0);
        for screen in SCREENS {
            for (x, y) in [(0.0, 0.0), (1.0, 1.0), (0.5, 0.2), (0.99, 0.4)] {
                let look = OverlayElement {
                    x,
                    y,
                    ..Default::default()
                };
                let min = min_of(&look, size, screen);
                assert!(min.x >= screen.x as f32 && min.y >= screen.y as f32);
                assert!(min.x + size.x <= (screen.x + screen.width) as f32);
                assert!(min.y + size.y <= (screen.y + screen.height) as f32);
                let [bx, by] = place_of(min, size, screen);
                assert!((bx - x).abs() < 0.001 && (by - y).abs() < 0.001);
            }
        }
        // Dragged half off the screen: brought back to the edge.
        assert_eq!(place_of(vec2(-500.0, 5000.0), size, SCREENS[0]), [0.0, 1.0]);
        // Larger than the screen: centred, not infinite.
        assert_eq!(place_of(Vec2::ZERO, vec2(9999.0, 10.0), SCREENS[0])[0], 0.5);
    }

    /// Russian words and Latin letters or digits in one line stand on the same baseline, though
    /// they come from two fonts.
    #[test]
    fn both_fonts_on_one_baseline() {
        let ctx = egui::Context::default();
        sc_ui::install_with(&ctx, add_fonts);
        let mut foot = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let g = ui
                .painter()
                .layout_no_wrap("НxН3".into(), hud_font(100.0), Color32::WHITE);
            foot = g.rows[0]
                .glyphs
                .iter()
                .map(|l| l.pos.y + l.uv_rect.offset.y + l.uv_rect.size.y)
                .collect();
        });
        out.textures_delta.clear();
        assert_eq!(foot.len(), 4);
        for y in &foot {
            assert!((y - foot[1]).abs() <= 1.5, "{foot:?}");
        }
    }

    /// By default the scan signature is looked for where most ships show it, whatever the shape
    /// of the screen.
    #[test]
    fn the_scan_zone() {
        let (look, area) = (OverlaySettings::default().scan, ScanArea::default());
        for screen in SCREENS {
            let z = scan_zone(&look, area, screen);
            let middle = z.x + z.width / 2 - screen.x - screen.width / 2;
            assert!(middle.abs() <= 1);
            let top = (z.y - screen.y) as f32 / screen.height as f32;
            let bottom = top + z.height as f32 / screen.height as f32;
            assert!((0.27..0.29).contains(&top) && (0.44..0.46).contains(&bottom));
            // A smaller result: as much is read.
            let small = OverlayElement { scale: 0.5, ..look };
            let s = scan_zone(&small, area, screen);
            assert_eq!((s.width, s.height), (z.width, z.height));
            // A smaller box, on the same spot of the screen.
            let half = ScanArea {
                width: 200.0,
                height: 90.0,
            };
            let s = scan_zone(&look, half, screen);
            assert_eq!(
                s.width,
                (200.0 * screen.height as f32 / 1080.0).round() as i32
            );
            assert!((s.x + s.width / 2 - z.x - z.width / 2).abs() <= 1);
        }
    }

    #[test]
    fn the_scan_box_is_pulled_both_ways() {
        let area = |x, y, scale| {
            let a = area_of(vec2(x, y), scale);
            (a.width, a.height)
        };
        assert_eq!(area(251.0, 143.0, 1.0), (250.0, 100.0));
        assert_eq!(area(300.0, 122.0, 0.5), (300.0, 100.0));
        assert_eq!(area(-50.0, 10.0, 1.0), (100.0, 40.0));
        let same = scan_size(ScanArea::default(), 1.0);
        assert!((area_of(same, 1.0).width - same.x).abs() < AREA_STEP);
    }

    #[test]
    fn the_corner_changes_the_size_in_steps() {
        assert_eq!(pulled(1.0, 1.01), 1.0);
        assert_eq!(pulled(1.0, 1.148), 1.15);
        assert_eq!(pulled(1.0, -2.0), 0.5);
        assert_eq!(pulled(2.0, 9.0), 3.0);
    }
}
