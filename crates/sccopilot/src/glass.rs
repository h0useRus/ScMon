//! What a lamp looks like, in every skin: glass set into the panel, glowing from its middle when
//! lit.

use egui::epaint::Shadow;
use egui::{Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind, vec2};

use sc_ui::{Skinned as _, col, skin::shade_shape};

/// Light around `rect`, `wide` points far.
fn halo(p: &Painter, rect: Rect, wide: f32, color: Color32) {
    let shadow = Shadow {
        offset: [0, 0],
        blur: wide.round().clamp(1.0, 40.0) as u8,
        spread: 0,
        color,
    };
    p.add(shadow.as_shape(rect, CornerRadius::same(3)));
}

/// The glass of a lamp in `rect`: `lit` with its color and how bright (0..1), else dark.
/// Returns the color of its text.
pub fn glass(p: &Painter, rect: Rect, radius: f32, lit: Option<(Color32, f32)>) -> Color32 {
    let (deep, dark) = (col::deep(), col::deep().lerp_to_gamma(Color32::BLACK, 0.5));
    let (color, k) = lit.unwrap_or((deep, 0.0));
    if k > 0.0 {
        let wide = (rect.height() * 0.3).min(9.0);
        halo(p, rect, wide, color.gamma_multiply(0.5 * k));
    }
    p.skin_fill(rect, radius, deep);
    let rows: Vec<f32> = (0..=8).map(|i| i as f32 / 8.0).collect();
    let cols = if k > 0.0 { 12 } else { 1 };
    p.add(shade_shape(
        rect.shrink(0.5),
        radius,
        &rows,
        cols,
        |u, v| {
            // The edge's shadow falls in from above; the lamp glows from the middle.
            let glass = dark.lerp_to_gamma(deep, (v / 0.25).min(1.0));
            let out = (vec2(u, v) * 2.0 - vec2(1.0, 1.0)).length() / 1.06;
            glass.lerp_to_gamma(color, k * egui::lerp(0.55..=0.14, out.min(1.0)))
        },
    ));
    let edge = col::line().lerp_to_gamma(color, k);
    let width = egui::lerp(1.0..=1.5, k);
    p.skin_frame(rect, radius, Stroke::new(width, edge), StrokeKind::Inside);
    let off = col::muted().lerp_to_gamma(col::bg(), 0.4);
    off.lerp_to_gamma(color.lerp_to_gamma(Color32::WHITE, 0.45), k)
}
