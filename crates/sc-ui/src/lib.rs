//! The Star Citizen look of ScMon and ScCoPilot: gob-ui's widget kit with the RSI launcher's
//! palette (deep navy, panel blue, launcher accent blue) and the HUD status colors.

use egui::{Color32, CornerRadius, Stroke};
pub use gob_ui::*;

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
    let mut fonts = egui::FontDefinitions::default();
    gob_ui::add_icon_font(&mut fonts);
    ctx.set_fonts(fonts);
    gob_ui::apply(ctx, &PALETTES, egui::ThemePreference::Dark);
    let mut v = ctx.style_of(egui::Theme::Dark).visuals.clone();
    v.override_text_color = Some(TEXT);
    v.extreme_bg_color = BG_DEEP;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x16, 0x30, 0x49);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x16, 0x30, 0x49);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE_STRONG);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x1d, 0x40, 0x62);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x1d, 0x40, 0x62);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.bg_fill = Color32::from_rgb(0x25, 0x52, 0x7c);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x25, 0x52, 0x7c);
    v.widgets.active.bg_stroke = Stroke::new(1.0, GLOW);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(0x1d, 0x40, 0x62);
    v.window_stroke = Stroke::new(1.0, LINE);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    ctx.set_visuals_of(egui::Theme::Dark, v);
}

/// Green → amber → red by how full `ratio` is (higher is better).
pub fn level_color(ratio: f32) -> Color32 {
    if ratio >= 0.5 {
        OK
    } else if ratio >= 0.25 {
        WARN
    } else {
        BAD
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
    let frame = egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(12, 10));
    frame.show(ui, |ui| {
        if let Some(size) = size {
            ui.set_min_size(size);
            ui.set_max_size(size);
        }
        if !title.is_empty() {
            let (rect, _) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 16.0), egui::Sense::hover());
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    rect.left_top() + egui::vec2(-12.0, 1.0),
                    egui::vec2(3.0, 14.0),
                ),
                0.0,
                mark,
            );
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                spaced(title),
                egui::FontId::proportional(11.5),
                MUTED,
            );
            ui.add_space(6.0);
        }
        add(ui)
    })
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
