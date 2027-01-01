//! The Star Citizen look of ScMon and ScCoPilot: gob-ui's widget kit with the RSI launcher's
//! palette (deep navy, panel blue, launcher accent blue) and the HUD status colors.

use egui::{Color32, CornerRadius, Stroke, StrokeKind};
pub use gob_ui::*;

pub mod makers;
// Its `thread_local!` is const; built for Android clippy does not see that.
#[allow(clippy::missing_const_for_thread_local)]
pub mod skin;
pub mod switcher;
pub use skin::{Skin, Skinned, col};

/// Page background (launcher navy).
pub const BG: Color32 = Color32::from_rgb(0x0b, 0x18, 0x24);
/// Deepest background (behind cards, inside gauges).
pub const BG_DEEP: Color32 = Color32::from_rgb(0x07, 0x11, 0x1b);
/// Card / panel fill.
pub const PANEL: Color32 = Color32::from_rgb(0x11, 0x26, 0x3a);
pub const PANEL_2: Color32 = Color32::from_rgb(0x0e, 0x20, 0x32);
/// Thin frames.
pub const LINE: Color32 = Color32::from_rgb(0x1e, 0x3a, 0x55);
pub const LINE_STRONG: Color32 = Color32::from_rgb(0x2b, 0x52, 0x75);
/// The launcher's accent (LAUNCH GAME outline, active tab underline).
pub const ACCENT: Color32 = Color32::from_rgb(0x4f, 0xa3, 0xe0);
/// HUD glow blue.
pub const GLOW: Color32 = Color32::from_rgb(0x39, 0xa7, 0xff);
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xee, 0xf5);
pub const MUTED: Color32 = Color32::from_rgb(0x8f, 0xa3, 0xb8);
/// Active / nominal.
pub const OK: Color32 = Color32::from_rgb(0x3f, 0xd0, 0x7a);
/// Caution.
pub const WARN: Color32 = Color32::from_rgb(0xf2, 0xa9, 0x3b);
/// Warning / emergency.
pub const BAD: Color32 = Color32::from_rgb(0xe5, 0x48, 0x4d);
/// How high a load is, from normal to critical: the same in every skin, as on any computer.
pub const LOAD: [Color32; 4] = [
    OK,
    Color32::from_rgb(0xf5, 0xe0, 0x42),
    Color32::from_rgb(0xff, 0x8f, 0x1f),
    BAD,
];
pub const GRAY: Color32 = Color32::from_rgb(0x6b, 0x77, 0x85);
/// Navigation markers the player sets (heading marker), purple like a mission marker.
pub const MARKER: Color32 = Color32::from_rgb(0xb4, 0x6c, 0xff);
/// The operator mode box of an MFD (QT, FLT, GUN...), cyan like a cockpit display's mode box.
pub const MODE: Color32 = Color32::from_rgb(0x3c, 0xe0, 0xe8);

pub const PALETTES: Palettes = Palettes {
    dark: Palette {
        accent: ACCENT,
        panel: BG,
        window: PANEL,
        faint: PANEL_2,
    },
    light: Palette {
        accent: Color32::from_rgb(0x1f, 0x6f, 0xb0),
        panel: Color32::from_rgb(0xee, 0xf3, 0xf8),
        window: Color32::from_rgb(0xff, 0xff, 0xff),
        faint: Color32::from_rgb(0xe2, 0xea, 0xf2),
    },
};

/// Fonts (with Phosphor icons), gob-ui's styles with the launcher palette, always dark, and
/// widget fills in the launcher's blues instead of egui's greys.
pub fn install(ctx: &egui::Context) {
    install_with(ctx, |_| {});
}

/// [`install`] with fonts of the app's own, which `more` adds.
pub fn install_with(ctx: &egui::Context, more: impl FnOnce(&mut egui::FontDefinitions)) {
    let mut fonts = egui::FontDefinitions::default();
    gob_ui::add_icon_font(&mut fonts);
    more(&mut fonts);
    ctx.set_fonts(fonts);
    apply(ctx, &skin::DEFAULT);
}

/// Makes `s` the current skin: its colors for [`col`] and [`Skinned`], and egui's own widgets.
pub fn apply(ctx: &egui::Context, s: &Skin) {
    skin::set_current(*s);
    let palettes = Palettes {
        dark: Palette {
            accent: s.accent,
            panel: s.bg,
            window: s.panel,
            faint: s.panel_2,
        },
        ..PALETTES
    };
    gob_ui::apply(ctx, &palettes, egui::ThemePreference::Dark);
    let mut v = ctx.style_of(egui::Theme::Dark).visuals.clone();
    v.override_text_color = Some(s.text);
    v.extreme_bg_color = s.deep;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, s.line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, s.text);
    v.widgets.inactive.bg_fill = s.widget;
    v.widgets.inactive.weak_bg_fill = s.widget;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, s.line_strong);
    v.widgets.hovered.bg_fill = s.widget_hot;
    v.widgets.hovered.weak_bg_fill = s.widget_hot;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, s.accent);
    v.widgets.active.bg_fill = s.widget_down;
    v.widgets.active.weak_bg_fill = s.widget_down;
    v.widgets.active.bg_stroke = Stroke::new(1.0, s.glow);
    v.widgets.open.weak_bg_fill = s.widget_hot;
    v.window_stroke = Stroke::new(1.0, s.line);
    v.selection.bg_fill = s.accent.gamma_multiply(0.45);
    ctx.set_visuals_of(egui::Theme::Dark, v);
}

/// What a message is written in: the color ScMon sent with it, else the skin's for its style.
pub fn message_color(m: &scmon_model::ActiveMessage) -> Color32 {
    let own = m.color.as_deref().and_then(|c| Color32::from_hex(c).ok());
    own.unwrap_or_else(|| match m.style {
        scmon_model::MessageStyle::Warning => col::bad(),
        scmon_model::MessageStyle::Caution => col::warn(),
        scmon_model::MessageStyle::Notice => col::glow(),
    })
}

/// Green → amber → red by how full `ratio` is (higher is better).
pub fn level_color(ratio: f32) -> Color32 {
    if ratio >= 0.5 {
        col::ok()
    } else if ratio >= 0.25 {
        col::warn()
    } else {
        col::bad()
    }
}

/// A card: panel fill, thin frame and the small accent mark left of the title.
pub fn card<R>(
    ui: &mut egui::Ui,
    title: &str,
    mark: Color32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    card_sized(ui, title, mark, None, add)
}

/// [`card`] whose inside is exactly `size` (the frame adds its margins around it).
pub fn card_sized<R>(
    ui: &mut egui::Ui,
    title: &str,
    mark: Color32,
    size: Option<egui::Vec2>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    boxed(ui, 4, egui::Margin::symmetric(12, 10), |ui| {
        if let Some(size) = size {
            ui.set_min_size(size);
            ui.set_max_size(size);
        }
        if !title.is_empty() {
            card_title(ui, title, mark);
        }
        add(ui)
    })
}

/// A panel with a thin frame in the current skin; `radius` its corners in the default look.
pub fn boxed<R>(
    ui: &mut egui::Ui,
    radius: u8,
    margin: egui::Margin,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let frame = egui::Frame::new().inner_margin(margin);
    let skin = skin::current();
    if skin.corners == skin::Corners::Round(1.0) && skin.edge == 1.0 {
        return frame
            .fill(col::panel())
            .stroke(Stroke::new(1.0, col::line()))
            .corner_radius(CornerRadius::same(radius))
            .show(ui, add);
    }
    // The skin's own corners, drawn behind; the same size as above.
    let behind = ui.painter().add(egui::Shape::Noop);
    let out = frame
        .stroke(Stroke::new(1.0, Color32::TRANSPARENT))
        .show(ui, add);
    let (rect, r) = (out.response.rect, radius as f32);
    let line = Stroke::new(1.0, col::line());
    ui.painter().set(
        behind,
        egui::Shape::Vec(vec![
            skin::fill_shape(rect, r, col::panel()),
            skin::frame_shape(rect, r, line, StrokeKind::Inside),
        ]),
    );
    out
}

/// A card's title with the skin's mark.
fn card_title(ui: &mut egui::Ui, title: &str, mark: Color32) {
    use skin::TitleMark;
    let size = egui::vec2(ui.available_width(), 16.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    let at = rect.left_center();
    let write = |x: f32, text: String, color: Color32| {
        p.text(
            at + egui::vec2(x, 0.0),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(11.5),
            color,
        )
    };
    match skin::current().title {
        TitleMark::Bar => {
            let bar = egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(-12.0, 1.0),
                egui::vec2(3.0, 14.0),
            );
            p.rect_filled(bar, 0.0, mark);
            write(0.0, spaced(title), col::muted());
        }
        TitleMark::Brackets => {
            let r = write(0.0, "[ ".into(), mark);
            let r = write(r.right() - at.x, spaced(title), col::muted());
            write(r.right() - at.x, " ]".into(), mark);
        }
        TitleMark::Slashes => {
            for x in [0.0, 5.0] {
                p.line_segment(
                    [at + egui::vec2(x, 5.0), at + egui::vec2(x + 5.0, -5.0)],
                    Stroke::new(2.0, mark),
                );
            }
            write(16.0, spaced(title), col::muted());
        }
        TitleMark::Chevron => {
            let tri = [(0.0, -4.5), (6.0, 0.0), (0.0, 4.5)];
            p.add(egui::Shape::convex_polygon(
                tri.map(|(x, y)| at + egui::vec2(x, y)).to_vec(),
                mark,
                Stroke::NONE,
            ));
            write(12.0, spaced(title), col::muted());
        }
        TitleMark::Underline => {
            write(0.0, spaced(title), col::muted());
            let line = Stroke::new(1.0, mark.gamma_multiply(0.5));
            p.hline(rect.x_range(), rect.bottom() + 1.0, line);
        }
    }
    ui.add_space(6.0);
}

/// `TITLE` with wide letter spacing, as the launcher's section headers.
pub fn spaced(text: &str) -> String {
    let mut out = String::new();
    for (i, c) in text.to_uppercase().chars().enumerate() {
        if i > 0 {
            out.push('\u{2009}');
        }
        out.push(c);
    }
    out
}
