//! Skins: the colors, corners and small decorations of a dashboard, in the style of a vehicle
//! manufacturer. The layout never changes with the skin, and caution and warning always stand out
//! from its own colors. The manufacturers' are nearly monochrome ([`cockpit`]): there what is on
//! or healthy is bright and what is off is dim, instead of green, and the artificial horizon
//! parts a light sky from a dark ground of one hue.
//! The drawings are our own (no logos, no game assets).
//!
//! The current skin belongs to the UI thread: [`crate::apply`] sets it, [`col`] reads its
//! colors, [`Skinned`] draws boxes with its corners. ScMon's window keeps the default; its overlay
//! draws in the vehicle's ([`with`]).

use std::cell::Cell;

use egui::{Color32, Pos2, Rect, Shape, Stroke, StrokeKind, pos2};

/// The corners of boxes. The numbers multiply the default look's corner radius, so square
/// boxes (an MFD's display) stay square in every skin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Corners {
    Round(f32),
    Square,
    /// All four corners cut off.
    Cut(f32),
    /// Only the top right and the bottom left corner cut off.
    Diagonal(f32),
}

/// What marks a card's title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleMark {
    /// A bar at the card's edge.
    Bar,
    /// `[ TITLE ]`
    Brackets,
    /// Two slashes before the title.
    Slashes,
    /// A small triangle before the title.
    Chevron,
    /// A hairline under the title.
    Underline,
}

/// The faint pattern behind an MFD's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    None,
    Scanlines,
    Grid,
    Dots,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Skin {
    /// Stable id, saved in the settings.
    pub id: &'static str,
    /// The manufacturer's name (empty for the default skin).
    pub name: &'static str,
    pub bg: Color32,
    pub deep: Color32,
    pub panel: Color32,
    pub panel_2: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub accent: Color32,
    pub glow: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub gray: Color32,
    pub marker: Color32,
    pub mode: Color32,
    /// The artificial horizon's sky and ground, drawn thinned over `deep` ([`Skin::sky_fill`]).
    pub sky: Color32,
    pub earth: Color32,
    /// A selected tab.
    pub selected: Color32,
    /// Buttons and fields: at rest, hovered, pressed.
    pub widget: Color32,
    pub widget_hot: Color32,
    pub widget_down: Color32,
    pub corners: Corners,
    /// Multiplies the width of the frames.
    pub edge: f32,
    pub title: TitleMark,
    pub backdrop: Backdrop,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `pct` percent of the way from `a` to `b`.
const fn mix(a: Color32, b: Color32, pct: u32) -> Color32 {
    const fn m(a: u8, b: u8, pct: u32) -> u8 {
        ((a as u32 * (100 - pct) + b as u32 * pct) / 100) as u8
    }
    Color32::from_rgb(
        m(a.r(), b.r(), pct),
        m(a.g(), b.g(), pct),
        m(a.b(), b.b(), pct),
    )
}

/// The current look: the RSI launcher's palette.
pub const DEFAULT: Skin = Skin {
    id: "default",
    name: "",
    bg: crate::BG,
    deep: crate::BG_DEEP,
    panel: crate::PANEL,
    panel_2: crate::PANEL_2,
    line: crate::LINE,
    line_strong: crate::LINE_STRONG,
    accent: crate::ACCENT,
    glow: crate::GLOW,
    text: crate::TEXT,
    muted: crate::MUTED,
    ok: crate::OK,
    warn: crate::WARN,
    bad: crate::BAD,
    gray: crate::GRAY,
    marker: crate::MARKER,
    mode: crate::MODE,
    sky: crate::ACCENT,
    earth: crate::WARN,
    selected: rgb(0x163452),
    widget: rgb(0x163049),
    widget_hot: rgb(0x1d4062),
    widget_down: rgb(0x25527c),
    corners: Corners::Round(1.0),
    edge: 1.0,
    title: TitleMark::Bar,
    backdrop: Backdrop::None,
};

/// A manufacturer's cockpit: a dark housing (`bg`) with lit screens (`screen`, lighter than the
/// panels around them), and everything on them in one hue. What is on is bright (`glow`), what
/// is off is dim; only caution and warning have other colors.
const fn cockpit(
    id: &'static str,
    name: &'static str,
    [bg, screen, accent, glow, text]: [u32; 5],
) -> Skin {
    let (bg, screen, accent) = (rgb(bg), rgb(screen), rgb(accent));
    let (glow, text) = (rgb(glow), rgb(text));
    Skin {
        id,
        name,
        bg,
        deep: screen,
        panel: mix(bg, screen, 37),
        panel_2: mix(bg, screen, 70),
        line: mix(screen, accent, 26),
        line_strong: mix(screen, accent, 56),
        accent,
        glow,
        text,
        muted: mix(text, bg, 36),
        gray: mix(text, bg, 55),
        ok: mix(glow, Color32::WHITE, 25),
        // A little lighter than the default's, for the lit screens.
        bad: rgb(0xff5a5a),
        marker: mix(glow, Color32::WHITE, 60),
        mode: mix(glow, Color32::WHITE, 35),
        sky: accent,
        earth: bg,
        selected: mix(bg, accent, 24),
        widget: mix(bg, accent, 17),
        widget_hot: mix(bg, accent, 28),
        widget_down: mix(bg, accent, 40),
        ..DEFAULT
    }
}

/// Every skin, the default first.
pub const SKINS: &[Skin] = &[
    DEFAULT,
    // Ice on teal screens, in a bronze frame.
    Skin {
        line: rgb(0x4d3f2c),
        line_strong: rgb(0x84694a),
        corners: Corners::Cut(2.2),
        title: TitleMark::Chevron,
        backdrop: Backdrop::Dots,
        ..cockpit(
            "aegis",
            "Aegis Dynamics",
            [0x0d0b08, 0x0f262b, 0x5fa9b5, 0xb4f2ee, 0xeefafa],
        )
    },
    // Mint lines on nearly black blue green screens (from a cockpit), the lamps yellow and red.
    Skin {
        line: rgb(0x0f4d4c),
        line_strong: rgb(0x2a7f7c),
        warn: rgb(0xf2ee5c),
        bad: rgb(0xf4583f),
        edge: 1.25,
        corners: Corners::Square,
        title: TitleMark::Slashes,
        backdrop: Backdrop::Grid,
        ..cockpit(
            "anvil",
            "Anvil Aerospace",
            [0x060d10, 0x052426, 0x35b89a, 0x74f7dc, 0xe4fff8],
        )
    },
    // Amber screens in a near black housing, orange lines and cream text (hues taken from a
    // cockpit). Caution is a pure yellow, as on the ship's HUD.
    Skin {
        warn: rgb(0xffe81a),
        bad: rgb(0xff4b2e),
        sky: rgb(0xe2913f),
        edge: 1.3,
        corners: Corners::Square,
        title: TitleMark::Brackets,
        backdrop: Backdrop::Scanlines,
        ..cockpit(
            "drake",
            "Drake Interplanetary",
            [0x0e0904, 0x35220a, 0xee8f33, 0xffb65c, 0xffeed0],
        )
    },
    // White with a touch of ice, thin lines, round corners.
    Skin {
        edge: 0.8,
        corners: Corners::Round(2.4),
        title: TitleMark::Underline,
        backdrop: Backdrop::None,
        ..cockpit(
            "origin",
            "Origin Jumpworks",
            [0x0b0c10, 0x20242d, 0xa7b5cf, 0xe6eeff, 0xf8faff],
        )
    },
    // Royal blue.
    Skin {
        corners: Corners::Diagonal(2.0),
        title: TitleMark::Bar,
        backdrop: Backdrop::Grid,
        ..cockpit(
            "rsi",
            "Roberts Space Industries",
            [0x070a18, 0x121c42, 0x7490f6, 0xa9bcff, 0xeef1ff],
        )
    },
    // Sky blue, soft corners.
    Skin {
        corners: Corners::Round(2.0),
        title: TitleMark::Underline,
        backdrop: Backdrop::None,
        ..cockpit(
            "crusader",
            "Crusader Industries",
            [0x080f18, 0x13283d, 0x6fb0ea, 0xa9d8ff, 0xeef7ff],
        )
    },
    // Sea green, functional.
    Skin {
        corners: Corners::Round(1.5),
        title: TitleMark::Bar,
        backdrop: Backdrop::Dots,
        ..cockpit(
            "misc",
            "MISC",
            [0x07100e, 0x132b24, 0x3fa98e, 0x8fd9bd, 0xe8f7f0],
        )
    },
    // Slate and indigo, sharp.
    Skin {
        corners: Corners::Cut(2.8),
        title: TitleMark::Slashes,
        backdrop: Backdrop::None,
        ..cockpit(
            "mirai",
            "Mirai",
            [0x0c101d, 0x212b42, 0x8c92e8, 0xcdd6ff, 0xf3f6ff],
        )
    },
    // Yellow on charcoal. Caution is orange, away from the yellow.
    Skin {
        warn: rgb(0xff8a1f),
        bad: rgb(0xff3350),
        edge: 1.5,
        sky: rgb(0xa8952c),
        corners: Corners::Square,
        title: TitleMark::Slashes,
        backdrop: Backdrop::None,
        ..cockpit(
            "argo",
            "Argo Astronautics",
            [0x0f1011, 0x25261f, 0xd9c23c, 0xffe95c, 0xf8f5e4],
        )
    },
    // Grey blue.
    Skin {
        corners: Corners::Diagonal(1.8),
        title: TitleMark::Chevron,
        backdrop: Backdrop::None,
        ..cockpit(
            "outland",
            "Consolidated Outland",
            [0x0b0c10, 0x1b2233, 0x8ea2cc, 0xbccdf2, 0xeff3fc],
        )
    },
    // Khaki.
    Skin {
        warn: rgb(0xff9a1f),
        edge: 1.3,
        corners: Corners::Square,
        title: TitleMark::Bar,
        backdrop: Backdrop::Grid,
        ..cockpit(
            "tumbril",
            "Tumbril Land Systems",
            [0x0c0c08, 0x23261a, 0xa3a56c, 0xdcdda6, 0xf5f5e6],
        )
    },
    // Utility yellow-green. Caution is orange, away from it.
    Skin {
        warn: rgb(0xff8f1f),
        sky: rgb(0x8a9530),
        corners: Corners::Square,
        title: TitleMark::Brackets,
        backdrop: Backdrop::None,
        ..cockpit(
            "greycat",
            "Greycat Industrial",
            [0x0c0d08, 0x24270f, 0xaebb3c, 0xdcea62, 0xf4f7e0],
        )
    },
    // Mint on dark glass, in a frame of brushed gold.
    Skin {
        line: rgb(0x54431f),
        line_strong: rgb(0x957a40),
        corners: Corners::Round(2.8),
        title: TitleMark::Underline,
        backdrop: Backdrop::None,
        ..cockpit(
            "kruger",
            "Kruger Intergalactic",
            [0x0f0c07, 0x0e1b19, 0x63c4b4, 0xa4f3e6, 0xeefbf8],
        )
    },
    // Red on black. Warning is magenta, away from the red.
    Skin {
        warn: rgb(0xffd23d),
        bad: rgb(0xff62e6),
        corners: Corners::Cut(2.4),
        title: TitleMark::Chevron,
        backdrop: Backdrop::Scanlines,
        ..cockpit(
            "esperia",
            "Esperia",
            [0x0a0405, 0x260a0c, 0xe8484c, 0xff7d76, 0xffeae7],
        )
    },
    // Dark crimson, jagged. Warning is magenta, away from the crimson.
    Skin {
        warn: rgb(0xffcf3d),
        bad: rgb(0xf268ff),
        edge: 1.3,
        corners: Corners::Diagonal(3.4),
        title: TitleMark::Slashes,
        backdrop: Backdrop::Scanlines,
        ..cockpit(
            "vanduul",
            "Vanduul",
            [0x0a0507, 0x270a14, 0xdc4a66, 0xff8798, 0xffe9ec],
        )
    },
    // Cyan on deep teal, curved; what is on is lime.
    Skin {
        ok: rgb(0xc6f72b),
        warn: rgb(0xffa02e),
        corners: Corners::Round(3.0),
        title: TitleMark::Chevron,
        backdrop: Backdrop::Dots,
        ..cockpit(
            "aopoa",
            "Aopoa",
            [0x050f14, 0x0a2c3a, 0x3fb4d0, 0x84f0f0, 0xe8fbff],
        )
    },
    // Tan, curved, in a teal frame.
    Skin {
        line: rgb(0x2c4846),
        line_strong: rgb(0x4d7c77),
        warn: rgb(0xffd500),
        corners: Corners::Round(2.6),
        title: TitleMark::Underline,
        backdrop: Backdrop::None,
        ..cockpit(
            "gatac",
            "Gatac Manufacture",
            [0x0c0a08, 0x2a241d, 0xc9a577, 0xf0d6b0, 0xfbf3e6],
        )
    },
    // Orange gold with purple lines. Caution is a pure yellow.
    Skin {
        line: rgb(0x4f3352),
        line_strong: rgb(0x7d5285),
        warn: rgb(0xffe600),
        bad: rgb(0xff3b4a),
        corners: Corners::Round(2.2),
        title: TitleMark::Brackets,
        backdrop: Backdrop::Dots,
        ..cockpit(
            "banu",
            "Banu",
            [0x0f0a06, 0x2b1b0c, 0xdd963a, 0xffcb82, 0xfff1dc],
        )
    },
    // Worn rust.
    Skin {
        warn: rgb(0xffd500),
        bad: rgb(0xff3350),
        edge: 1.2,
        corners: Corners::Diagonal(1.4),
        title: TitleMark::Slashes,
        backdrop: Backdrop::Scanlines,
        ..cockpit(
            "greys",
            "Grey's Market",
            [0x0d0b0a, 0x29201c, 0xb98468, 0xe8cbb8, 0xf7efe9],
        )
    },
];

/// The skin with this id.
pub fn by_id(id: &str) -> Option<&'static Skin> {
    SKINS.iter().find(|s| s.id == id)
}

impl Skin {
    /// The sky as drawn over `deep`.
    pub fn sky_fill(&self) -> Color32 {
        self.sky.gamma_multiply(0.42)
    }

    /// The ground as drawn over `deep`.
    pub fn earth_fill(&self) -> Color32 {
        self.earth.gamma_multiply(0.30)
    }

    /// Between two skins (`t` 0..1): the colors fade, the shapes change halfway.
    pub fn blend(&self, to: &Skin, t: f32) -> Skin {
        let t = t.clamp(0.0, 1.0);
        let c = |a: Color32, b: Color32| a.lerp_to_gamma(b, t);
        let shapes = if t < 0.5 { self } else { to };
        Skin {
            bg: c(self.bg, to.bg),
            deep: c(self.deep, to.deep),
            panel: c(self.panel, to.panel),
            panel_2: c(self.panel_2, to.panel_2),
            line: c(self.line, to.line),
            line_strong: c(self.line_strong, to.line_strong),
            accent: c(self.accent, to.accent),
            glow: c(self.glow, to.glow),
            text: c(self.text, to.text),
            muted: c(self.muted, to.muted),
            ok: c(self.ok, to.ok),
            warn: c(self.warn, to.warn),
            bad: c(self.bad, to.bad),
            gray: c(self.gray, to.gray),
            marker: c(self.marker, to.marker),
            mode: c(self.mode, to.mode),
            sky: c(self.sky, to.sky),
            earth: c(self.earth, to.earth),
            selected: c(self.selected, to.selected),
            widget: c(self.widget, to.widget),
            widget_hot: c(self.widget_hot, to.widget_hot),
            widget_down: c(self.widget_down, to.widget_down),
            ..*shapes
        }
    }
}

thread_local! {
    static CURRENT: Cell<Skin> = const { Cell::new(DEFAULT) };
}

/// The skin drawn with now.
pub fn current() -> Skin {
    CURRENT.get()
}

pub(crate) fn set_current(skin: Skin) {
    CURRENT.set(skin);
}

/// Draws something in another skin than the rest of the program.
pub fn with<R>(skin: Skin, draw: impl FnOnce() -> R) -> R {
    let before = CURRENT.replace(skin);
    let out = draw();
    CURRENT.set(before);
    out
}

/// The current skin's colors.
pub mod col {
    use super::{Color32, current};

    macro_rules! colors {
        ($($name:ident)*) => { $(pub fn $name() -> Color32 { current().$name })* };
    }
    colors! { bg deep panel panel_2 line line_strong accent glow text muted ok warn bad gray
    marker mode selected }

    /// One of [crate::LOAD], which no skin changes.
    pub fn load(level: usize) -> Color32 {
        crate::LOAD[level.min(crate::LOAD.len() - 1)]
    }
}

/// The outline of `rect` with cut corners, clockwise from the top left.
fn cut_points(rect: Rect, cut: f32, diagonal: bool) -> Vec<Pos2> {
    let c = cut.min(rect.width().min(rect.height()) * 0.35).max(0.0);
    let (l, r, t, b) = (rect.left(), rect.right(), rect.top(), rect.bottom());
    if diagonal {
        return vec![
            pos2(l, t),
            pos2(r - c, t),
            pos2(r, t + c),
            pos2(r, b),
            pos2(l + c, b),
            pos2(l, b - c),
        ];
    }
    vec![
        pos2(l + c, t),
        pos2(r - c, t),
        pos2(r, t + c),
        pos2(r, b - c),
        pos2(r - c, b),
        pos2(l + c, b),
        pos2(l, b - c),
        pos2(l, t + c),
    ]
}

/// The outline of `rect` with the current skin's corners (`radius` as in [`fill_shape`]), for
/// what is drawn up to its edges.
pub fn outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    let corners = current().corners;
    let (cut, diagonal) = match cut_of(corners, radius) {
        Some(cut) => cut,
        // Cut inside the rounding: too small to be told from it.
        None => (radius_of(corners, radius) * 0.6, false),
    };
    cut_points(rect, cut, diagonal)
}

/// The cut in points and whether only a diagonal is cut; `None` for round and square corners.
fn cut_of(corners: Corners, radius: f32) -> Option<(f32, bool)> {
    match corners {
        Corners::Cut(k) if radius > 0.0 => Some((radius * k, false)),
        Corners::Diagonal(k) if radius > 0.0 => Some((radius * k, true)),
        _ => None,
    }
}

fn radius_of(corners: Corners, radius: f32) -> f32 {
    match corners {
        Corners::Round(k) => radius * k,
        _ => 0.0,
    }
}

/// `rect` filled, `radius` being its corners in the default look.
pub fn fill_shape(rect: Rect, radius: f32, color: Color32) -> Shape {
    let corners = current().corners;
    match cut_of(corners, radius) {
        Some((cut, diagonal)) if rect.is_positive() => {
            Shape::convex_polygon(cut_points(rect, cut, diagonal), color, Stroke::NONE)
        }
        _ => Shape::rect_filled(rect, radius_of(corners, radius), color),
    }
}

/// The frame of `rect`, as [`fill_shape`].
pub fn frame_shape(rect: Rect, radius: f32, stroke: Stroke, kind: StrokeKind) -> Shape {
    let skin = current();
    let stroke = Stroke::new(stroke.width * skin.edge, stroke.color);
    match cut_of(skin.corners, radius) {
        Some((cut, diagonal)) if rect.is_positive() => {
            let half = stroke.width / 2.0;
            let rect = match kind {
                StrokeKind::Inside => rect.shrink(half),
                StrokeKind::Middle => rect,
                StrokeKind::Outside => rect.expand(half),
            };
            Shape::closed_line(cut_points(rect, cut, diagonal), stroke)
        }
        _ => Shape::rect_stroke(rect, radius_of(skin.corners, radius), stroke, kind),
    }
}

/// The corners of `rect` in the current skin, the round ones as short lines.
fn corner_points(rect: Rect, radius: f32) -> Vec<Pos2> {
    let corners = current().corners;
    if let Some((cut, diagonal)) = cut_of(corners, radius) {
        return cut_points(rect, cut, diagonal);
    }
    let r = radius_of(corners, radius).min(rect.width().min(rect.height()) / 2.0);
    let inner = rect.shrink(r);
    let quarters = [
        inner.left_top(),
        inner.right_top(),
        inner.right_bottom(),
        inner.left_bottom(),
    ];
    let mut out = Vec::new();
    for (i, c) in quarters.into_iter().enumerate() {
        for step in 0..=4 {
            let a = (180.0 + 90.0 * (i as f32 + step as f32 / 4.0)).to_radians();
            out.push(c + r * egui::Vec2::angled(a));
        }
    }
    out
}

/// `rect` filled with colors that change over it, in the current skin's corners: `color` gets
/// the place in `rect` (0..1 across and down) and is asked at `rows` and in `cols` steps
/// across; between them the colors run into each other.
pub fn shade_shape(
    rect: Rect,
    radius: f32,
    rows: &[f32],
    cols: usize,
    color: impl Fn(f32, f32) -> Color32,
) -> Shape {
    if !rect.is_positive() {
        return Shape::Noop;
    }
    let points = corner_points(rect, radius);
    let mut ys: Vec<f32> = rows
        .iter()
        .map(|v| rect.top() + v.clamp(0.0, 1.0) * rect.height())
        .chain(points.iter().map(|p| p.y))
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let cols = cols.max(1);
    let mut mesh = egui::Mesh::default();
    for &y in &ys {
        let (left, right) = span(&points, y);
        for i in 0..=cols {
            let x = egui::lerp(left..=right, i as f32 / cols as f32);
            let at = (pos2(x, y) - rect.min) / rect.size();
            mesh.colored_vertex(pos2(x, y), color(at.x, at.y));
        }
    }
    let n = cols as u32 + 1;
    for row in 0..ys.len().saturating_sub(1) as u32 {
        for i in 0..cols as u32 {
            let a = row * n + i;
            mesh.add_triangle(a, a + 1, a + n);
            mesh.add_triangle(a + 1, a + n, a + n + 1);
        }
    }
    Shape::mesh(mesh)
}

/// From where to where the convex shape of `points` goes at the height `y`.
fn span(points: &[Pos2], y: f32) -> (f32, f32) {
    let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        if y < a.y.min(b.y) - 0.01 || y > a.y.max(b.y) + 0.01 {
            continue;
        }
        let xs = if (a.y - b.y).abs() < 0.01 {
            [a.x, b.x]
        } else {
            [a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0); 2]
        };
        for x in xs {
            (left, right) = (left.min(x), right.max(x));
        }
    }
    (left, right)
}

/// Boxes with the current skin's corners and frames.
pub trait Skinned {
    fn skin_fill(&self, rect: Rect, radius: f32, color: Color32);
    fn skin_frame(&self, rect: Rect, radius: f32, stroke: Stroke, kind: StrokeKind);
    /// The skin's pattern over `rect`, under a page.
    fn skin_backdrop(&self, rect: Rect);
}

impl Skinned for egui::Painter {
    fn skin_fill(&self, rect: Rect, radius: f32, color: Color32) {
        self.add(fill_shape(rect, radius, color));
    }

    fn skin_frame(&self, rect: Rect, radius: f32, stroke: Stroke, kind: StrokeKind) {
        self.add(frame_shape(rect, radius, stroke, kind));
    }

    fn skin_backdrop(&self, rect: Rect) {
        let skin = current();
        let p = self.with_clip_rect(self.clip_rect().intersect(rect));
        let steps = |from: f32, to: f32, step: f32| {
            (1..)
                .map(move |i| from + i as f32 * step)
                .take_while(move |v| *v < to)
        };
        match skin.backdrop {
            Backdrop::None => {}
            Backdrop::Scanlines => {
                let s = Stroke::new(1.0, skin.accent.gamma_multiply(0.07));
                for y in steps(rect.top(), rect.bottom(), 4.0) {
                    p.hline(rect.x_range(), y, s);
                }
            }
            Backdrop::Grid => {
                let step = (rect.width() / 12.0).max(16.0);
                let s = Stroke::new(1.0, skin.accent.gamma_multiply(0.06));
                for x in steps(rect.left(), rect.right(), step) {
                    p.vline(x, rect.y_range(), s);
                }
                for y in steps(rect.top(), rect.bottom(), step) {
                    p.hline(rect.x_range(), y, s);
                }
            }
            Backdrop::Dots => {
                let step = (rect.width() / 24.0).max(12.0);
                let c = skin.accent.gamma_multiply(0.16);
                for y in steps(rect.top(), rect.bottom(), step) {
                    for x in steps(rect.left(), rect.right(), step) {
                        p.circle_filled(pos2(x, y), 0.8, c);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(c: u8) -> f32 {
        let c = c as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    /// WCAG contrast ratio.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum =
            |c: Color32| 0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b());
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Distance in Oklab: about 0.02 is just visible, 0.1 is clearly another color.
    fn distance(a: Color32, b: Color32) -> f32 {
        let lab = |c: Color32| {
            let (r, g, b) = (linear(c.r()), linear(c.g()), linear(c.b()));
            let l = (0.4122 * r + 0.5363 * g + 0.0515 * b).cbrt();
            let m = (0.2119 * r + 0.6807 * g + 0.1074 * b).cbrt();
            let s = (0.0883 * r + 0.2817 * g + 0.6300 * b).cbrt();
            [
                0.2105 * l + 0.7936 * m - 0.0041 * s,
                1.9780 * l - 2.4286 * m + 0.4506 * s,
                0.0259 * l + 0.7828 * m - 0.8087 * s,
            ]
        };
        let (a, b) = (lab(a), lab(b));
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
    }

    #[test]
    fn shaded_shapes_stay_in_their_corners() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), egui::vec2(100.0, 40.0));
        for skin in SKINS {
            with(*skin, || {
                let shape = shade_shape(rect, 6.0, &[0.0, 0.5, 1.0], 4, |_, v| {
                    Color32::BLACK.lerp_to_gamma(Color32::WHITE, v)
                });
                let Shape::Mesh(mesh) = shape else {
                    panic!("no mesh");
                };
                assert!(mesh.is_valid());
                let bounds = mesh.calc_bounds();
                assert!(rect.expand(0.1).contains_rect(bounds), "{}", skin.id);
                assert!((bounds.width() - 100.0).abs() < 0.1, "{}", skin.id);
                assert!((bounds.height() - 40.0).abs() < 0.1, "{}", skin.id);
            });
        }
    }

    #[test]
    fn ids_are_unique_and_the_default_is_first() {
        assert_eq!(SKINS[0], DEFAULT);
        for (i, s) in SKINS.iter().enumerate() {
            assert!(SKINS[..i].iter().all(|o| o.id != s.id), "{}", s.id);
            assert_eq!(by_id(s.id), Some(s));
        }
        assert_eq!(by_id("no such skin"), None);
    }

    #[test]
    fn text_is_readable_in_every_skin() {
        for s in SKINS {
            for on in [s.bg, s.deep, s.panel, s.panel_2] {
                assert!(contrast(s.text, on) >= 7.0, "{} text", s.id);
                assert!(contrast(s.muted, on) >= 4.5, "{} muted", s.id);
                for (n, c) in [
                    ("accent", s.accent),
                    ("glow", s.glow),
                    ("ok", s.ok),
                    ("warn", s.warn),
                    ("bad", s.bad),
                ] {
                    let k = contrast(c, on);
                    assert!(k >= 3.9, "{} {n} {k:.2}", s.id);
                }
            }
        }
    }

    /// The skin's own colors never pass for a status color, nor one status for another; only
    /// "ok" is one of its own (the default has its green).
    #[test]
    fn status_colors_stand_out_in_every_skin() {
        for s in SKINS {
            let status = [("ok", s.ok), ("warn", s.warn), ("bad", s.bad)];
            for (n, c) in status {
                for (o, own) in [("accent", s.accent), ("glow", s.glow)] {
                    let d = distance(c, own);
                    let same = s.id != DEFAULT.id && n == "ok";
                    assert!(same || d >= 0.1, "{}: {n} and {o} too close ({d:.3})", s.id);
                }
                for (o, other) in status {
                    let d = distance(c, other);
                    assert!(n == o || d >= 0.12, "{}: {n} and {o} ({d:.3})", s.id);
                }
            }
            // On and off apart by brightness, whatever the hue.
            let k = contrast(s.ok, s.deep.blend(s.muted.gamma_multiply(0.7)));
            assert!(k >= 1.5, "{} on and off {k:.2}", s.id);
        }
    }

    /// Sky and ground are told apart, and the lines and the aircraft are seen on both.
    #[test]
    fn the_horizon_is_readable_in_every_skin() {
        for s in SKINS {
            let (sky, earth) = (s.deep.blend(s.sky_fill()), s.deep.blend(s.earth_fill()));
            let d = distance(sky, earth);
            assert!(d >= 0.11, "{} sky and ground {d:.3}", s.id);
            for on in [sky, earth] {
                assert!(contrast(s.text, on) >= 4.5, "{} lines", s.id);
                let k = contrast(s.warn, on);
                assert!(k >= 2.5, "{} aircraft {k:.2}", s.id);
            }
        }
    }

    #[test]
    fn a_blend_ends_at_both_skins() {
        let (a, b) = (&SKINS[0], &SKINS[1]);
        assert_eq!(a.blend(b, 0.0), *a);
        assert_eq!(a.blend(b, 1.0), *b);
        let mid = a.blend(b, 0.6);
        assert_eq!(mid.corners, b.corners);
        assert!(mid.glow != a.glow && mid.glow != b.glow);
    }

    /// The default draws exactly the plain egui boxes of before.
    #[test]
    fn the_default_draws_plain_boxes() {
        set_current(DEFAULT);
        let r = Rect::from_min_max(pos2(1.0, 2.0), pos2(50.0, 40.0));
        let st = Stroke::new(1.5, DEFAULT.line);
        assert_eq!(
            fill_shape(r, 3.0, DEFAULT.panel),
            Shape::rect_filled(r, 3.0, DEFAULT.panel)
        );
        assert_eq!(
            frame_shape(r, 3.0, st, StrokeKind::Inside),
            Shape::rect_stroke(r, 3.0, st, StrokeKind::Inside)
        );
    }

    #[test]
    fn cut_corners_stay_inside_small_boxes() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(40.0, 6.0));
        for diagonal in [false, true] {
            for p in cut_points(r, 20.0, diagonal) {
                assert!(r.contains(p), "{p:?}");
            }
        }
    }
}
