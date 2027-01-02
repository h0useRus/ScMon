//! Text on a layer that is drawn larger or smaller than it is laid out. egui makes the letters for
//! the size they have on the layer and then stretches their picture, which blurs them and loses
//! thin strokes. Here they are laid out once more in the size in which they are seen.

use std::sync::Arc;

use eframe::egui::{
    self, Galley, LayerId, Shape, emath::TSTransform, epaint::TextShape, layers::ShapeIdx,
};

/// Smaller letters than this cannot be read anyway.
const LEAST: f32 = 3.0;

/// After everything is drawn on a layer that is shown `scale` times as large.
pub fn text(ctx: &egui::Context, layer: LayerId, scale: f32) {
    if (scale - 1.0).abs() < 0.001 {
        return;
    }
    // Taken out meanwhile: the letters are made by the same context.
    let mut list = ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
    let count = list.all_entries().len();
    for i in 0..count {
        list.mutate_shape(ShapeIdx(i), |s| shape(ctx, &mut s.shape, scale));
    }
    ctx.graphics_mut(|g| *g.entry(layer) = list);
}

fn shape(ctx: &egui::Context, s: &mut Shape, scale: f32) {
    match s {
        Shape::Vec(all) => all.iter_mut().for_each(|s| shape(ctx, s, scale)),
        Shape::Text(t) => {
            if let Some(g) = again(ctx, &t.galley, scale) {
                // What the other size rounds differently is shared above and below.
                t.pos.y += (t.galley.size().y - g.size().y) / 2.0;
                t.galley = g;
            }
        }
        _ => {}
    }
}

/// The same text in letters `scale` times as large, as large as before in the layer's points.
fn again(ctx: &egui::Context, old: &Galley, scale: f32) -> Option<Arc<Galley>> {
    let mut job = (*old.job).clone();
    for s in &mut job.sections {
        let f = &mut s.format;
        f.font_id.size *= scale;
        if f.font_id.size < LEAST {
            return None;
        }
        f.extra_letter_spacing *= scale;
        f.line_height = f.line_height.map(|h| h * scale);
        f.expand_bg *= scale;
        f.underline.width *= scale;
        f.strikethrough.width *= scale;
        s.leading_space *= scale;
    }
    job.first_row_min_height *= scale;
    // A row that just fitted does not break now.
    let one = old.rows.len() == 1 && !old.elided && !job.justify;
    job.wrap.max_width = match one {
        true => f32::INFINITY,
        false => job.wrap.max_width * scale + 0.5,
    };
    let g = ctx.fonts_mut(|f| f.layout_job(job));
    if g.rows.len() != old.rows.len() {
        return None;
    }
    let mut t = TextShape::new(egui::Pos2::ZERO, g, egui::Color32::WHITE);
    t.transform(TSTransform::from_scaling(1.0 / scale));
    Some(t.galley)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Align2, Color32, FontId, Id, Order, pos2};

    #[test]
    fn letters_are_made_in_the_size_they_are_seen_in() {
        let layer = LayerId::new(Order::Middle, Id::unique("sharp"));
        let ctx = egui::Context::default();
        let size = |scale: f32| {
            let mut out = (0.0, 0.0);
            let mut drawn = ctx.run_ui(Default::default(), |ui| {
                let p = ui.ctx().layer_painter(layer);
                let font = FontId::proportional(20.0);
                p.text(
                    pos2(50.0, 50.0),
                    Align2::LEFT_TOP,
                    "VISOR",
                    font,
                    Color32::RED,
                );
                text(ui.ctx(), layer, scale);
                out = ui.ctx().graphics(|g| {
                    let list = g.get(layer).unwrap();
                    let Shape::Text(t) = &list.all_entries().last().unwrap().shape else {
                        panic!("no text");
                    };
                    (
                        t.galley.job.sections[0].format.font_id.size,
                        t.galley.size().x,
                    )
                });
            });
            drawn.textures_delta.clear();
            out
        };
        let (font, width) = size(1.0);
        assert_eq!(font, 20.0);
        for scale in [0.5, 0.91, 1.7] {
            let (f, w) = size(scale);
            assert!((f - 20.0 * scale).abs() < 0.01);
            assert!((w - width).abs() < width * 0.06, "{scale}: {w} {width}");
        }
    }
}
