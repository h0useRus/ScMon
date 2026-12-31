//! With the game the screens in windows of their own go on and off like an old television: a
//! bright line that opens to the whole picture, and that it falls back into.

use std::time::Duration;

use eframe::egui::{self, Color32, LayerId, Mesh, Order, Rect, pos2};

pub const ON: Duration = Duration::from_millis(620);
pub const OFF: Duration = Duration::from_millis(380);

/// How far it is, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    On(f32),
    Off(f32),
}

/// What is to be seen: the part of the width and of the height, and how bright it glows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Picture {
    width: f32,
    height: f32,
    light: f32,
}

/// Slow at both ends.
fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

fn picture(phase: Phase) -> Picture {
    match phase {
        // A point, a line, the picture, which glows for a while.
        Phase::On(k) => Picture {
            width: ease(k / 0.2),
            height: ease((k - 0.2) / 0.35),
            light: (1.0 - (k - 0.2).max(0.0) / 0.8).powi(2),
        },
        // The picture falls into a line, the line into a point, which goes out.
        Phase::Off(k) => Picture {
            width: 1.0 - ease((k - 0.5) / 0.35),
            height: 1.0 - ease(k / 0.5),
            light: if k < 0.85 {
                (k / 0.3).min(1.0)
            } else {
                ((1.0 - k) / 0.15).clamp(0.0, 1.0)
            },
        },
    }
}

/// Over what the window shows.
pub fn draw(ctx: &egui::Context, all: Rect, phase: Phase) {
    let pic = picture(phase);
    let id = egui::Id::unique(("crt", ctx.viewport_id()));
    let p = ctx.layer_painter(LayerId::new(Order::Foreground, id));
    // Never thinner than the line, never narrower than the point.
    let size = egui::vec2(
        (all.width() * pic.width).max(6.0),
        (all.height() * pic.height).max(3.0),
    );
    let open = Rect::from_center_size(all.center(), size);
    let white = |a: f32| Color32::from_white_alpha((a.clamp(0.0, 1.0) * 255.0) as u8);
    // The glow on the picture, with the lines it is written in.
    p.rect_filled(
        open,
        0.0,
        white(pic.light * (0.35 + 0.65 * (1.0 - pic.height))),
    );
    if pic.height > 0.05 {
        let dark = Color32::from_black_alpha((pic.light * 90.0) as u8);
        let mut y = open.top();
        while y < open.bottom() {
            let line = Rect::from_min_max(pos2(open.left(), y), pos2(open.right(), y + 1.0));
            p.rect_filled(line, 0.0, dark);
            y += 3.0;
        }
    }
    for dark in [
        Rect::from_min_max(all.min, pos2(all.right(), open.top())),
        Rect::from_min_max(pos2(all.left(), open.bottom()), all.max),
        Rect::from_min_max(
            pos2(all.left(), open.top()),
            pos2(open.left(), open.bottom()),
        ),
        Rect::from_min_max(
            pos2(open.right(), open.top()),
            pos2(all.right(), open.bottom()),
        ),
    ] {
        if dark.is_positive() {
            p.rect_filled(dark, 0.0, Color32::BLACK);
        }
    }
    // The light around its edges.
    let halo = 26.0 * pic.light;
    let glow = sc_ui::col::glow().gamma_multiply(0.55 * pic.light);
    for (y, out) in [(open.top(), -halo), (open.bottom(), halo)] {
        let mut m = Mesh::default();
        m.colored_vertex(pos2(open.left(), y), glow);
        m.colored_vertex(pos2(open.right(), y), glow);
        m.colored_vertex(pos2(open.right(), y + out), Color32::TRANSPARENT);
        m.colored_vertex(pos2(open.left(), y + out), Color32::TRANSPARENT);
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(m);
    }
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_opens_from_a_point_and_falls_back_into_it() {
        let shut = |p: Picture| p.width < 0.01 && p.height < 0.01;
        assert!(shut(picture(Phase::On(0.0))));
        // The line first, then the picture.
        let line = picture(Phase::On(0.2));
        assert!(line.width > 0.99 && line.height < 0.01 && line.light > 0.99);
        let on = picture(Phase::On(1.0));
        assert!(on.width > 0.99 && on.height > 0.99 && on.light < 0.01);
        // As it was, without a jump.
        let before = picture(Phase::Off(0.0));
        assert!(before.width > 0.99 && before.height > 0.99 && before.light < 0.01);
        let line = picture(Phase::Off(0.5));
        assert!(line.width > 0.99 && line.height < 0.01);
        let off = picture(Phase::Off(1.0));
        assert!(shut(off) && off.light < 0.01);
    }
}
