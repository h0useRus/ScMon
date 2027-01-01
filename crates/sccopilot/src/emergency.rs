//! The buttons of the emergency actions (EJECT, SELF DESTRUCT, EMERGENCY EXIT): a yellow and
//! black hazard frame around a dark plate, in every skin the same, so that nobody takes one for
//! an ordinary button.

use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Vec2,
    pos2, vec2,
};
use sc_ui::skin::outline;
use sc_ui::{Skinned as _, col, icon};

const YELLOW: Color32 = Color32::from_rgb(0xf7, 0xc8, 0x1e);
const BLACK: Color32 = Color32::from_rgb(0x1b, 0x1c, 0x1f);
const PLATE: Color32 = Color32::from_rgb(0x10, 0x11, 0x14);
const RED: Color32 = Color32::from_rgb(0xff, 0x5a, 0x4c);
/// The plate once it was tapped, and its frame.
const RED_PLATE: Color32 = Color32::from_rgb(0x8f, 0x17, 0x10);
const RED_FRAME: Color32 = Color32::from_rgb(0xff, 0x3b, 0x28);
/// The stripes and the text of one that does nothing now.
const DULL: Color32 = Color32::from_rgb(0x4a, 0x4a, 0x42);
const DULL_BLACK: Color32 = Color32::from_rgb(0x20, 0x23, 0x28);
const DULL_TEXT: Color32 = Color32::from_rgb(0x8b, 0x8b, 0x8b);

/// What such a button shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The game does not take the action now.
    Off,
    Ready,
    /// The player has to allow it first: a small lock.
    Locked,
    /// Tapped once: it asks for the second tap.
    Armed,
}

/// The picture of an emergency action by its name; no other button has one.
pub fn glyph(label: &str) -> Option<&'static str> {
    Some(match label {
        "EMERGENCY EXIT" => icon::SIGN_OUT,
        // Drawn by [seat_icon]: the icon font has no ejection seat.
        "EJECT" => "",
        "SELF DESTRUCT" => icon::BOMB,
        _ => return None,
    })
}

/// The part of the convex `shape` where `x + y` is from `from` to `to`.
fn band(shape: &[Pos2], from: f32, to: f32) -> Vec<Pos2> {
    let cut = |points: &[Pos2], inside: &dyn Fn(Pos2) -> f32| {
        let mut kept = Vec::new();
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            let (da, db) = (inside(*a), inside(b));
            if da >= 0.0 {
                kept.push(*a);
            }
            if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
                kept.push(*a + (b - *a) * (da / (da - db)));
            }
        }
        kept
    };
    let above = cut(shape, &|p| p.x + p.y - from);
    cut(&above, &|p| to - p.x - p.y)
}

/// Diagonal stripes all over `rect`, `wide` each.
fn stripes(p: &Painter, rect: Rect, wide: f32, color: Color32) {
    let shape = outline(rect, 3.0);
    let step = wide * std::f32::consts::SQRT_2;
    let (mut at, end) = (
        rect.left() + rect.top() - step * 0.5,
        rect.right() + rect.bottom(),
    );
    while at < end {
        let stripe = band(&shape, at, at + step);
        if stripe.len() > 2 {
            p.add(Shape::convex_polygon(stripe, color, Stroke::NONE));
        }
        at += step * 2.0;
    }
}

/// An ejection seat as the usual pictogram shows it, our own drawing: a pilot, the seat and the
/// rocket's flame, leaning. `side`: of the square it fills.
fn seat_icon(p: &Painter, middle: Pos2, side: f32, color: Color32) {
    let at = |(x, y): (f32, f32)| middle + vec2(x - 0.52, y - 0.5) * side;
    let points = |list: &[(f32, f32)]| list.iter().map(|q| at(*q)).collect::<Vec<_>>();
    let thick = Stroke::new(side * 0.08, color);
    // The pilot: head, and back, thigh and shin in one.
    p.circle_filled(at((0.645, 0.085)), side * 0.085, color);
    let body = [(0.61, 0.2), (0.56, 0.445), (0.355, 0.395), (0.295, 0.635)];
    p.add(Shape::line(points(&body), thick));
    // The seat under them.
    p.line_segment([at((0.71, 0.345)), at((0.63, 0.71))], thick);
    let pan = [(0.415, 0.49), (0.63, 0.545), (0.655, 0.72), (0.385, 0.65)];
    p.add(Shape::convex_polygon(points(&pan), color, Stroke::NONE));
    // The flame.
    let flame = [(0.435, 0.73), (0.6, 0.77), (0.475, 0.935)];
    p.add(Shape::closed_line(
        points(&flame),
        Stroke::new(side * 0.045, color),
    ));
}

/// How thick the striped frame of a button of `size` is.
fn border(size: Vec2) -> f32 {
    (size.min_elem() * 0.13).max(5.0)
}

fn width(p: &Painter, text: &str, size: f32) -> f32 {
    p.layout_no_wrap(text.to_owned(), FontId::proportional(size), RED)
        .size()
        .x
}

/// `text` in one line or two and its size, for a place of `room`: two where one would be small.
fn lines<'a>(p: &Painter, text: &'a str, size: f32, room: Vec2) -> (Vec<&'a str>, f32) {
    let fit = |lines: &[&str]| {
        let widest = lines.iter().map(|l| width(p, l, size)).fold(1.0, f32::max);
        size * (room.x / widest)
            .min(room.y / (size * 1.15 * lines.len() as f32))
            .min(1.0)
    };
    let one = vec![text];
    let single = fit(&one);
    let two: Vec<&str> = text.split(' ').collect();
    let double = fit(&two);
    if two.len() == 2 && double > single {
        (two, double)
    } else {
        (one, single)
    }
}

/// Below this size nobody reads a name: then the picture makes room for it.
const LEAST: f32 = 7.5;

/// What is on the plate, and where.
struct Face<'a> {
    /// The middle and the side of the picture.
    picture: Option<(Pos2, f32)>,
    place: Rect,
    lines: Vec<&'a str>,
    fs: f32,
}

fn face<'a>(p: &Painter, rect: Rect, caption: &'a str) -> Face<'a> {
    let size = rect.size();
    let inner = rect.shrink(border(size) + 2.0);
    // The picture over the name, or before it where the button is low or wide.
    let over = size.y >= 58.0 && size.x <= size.y * 1.5;
    let (at, side, place) = if over {
        let side = (inner.height() * 0.5).min(inner.width() * 0.7);
        let top = inner.top() + inner.height() * 0.58;
        (
            pos2(inner.center().x, (inner.top() + top) / 2.0),
            side,
            Rect::from_min_max(pos2(inner.left(), top), inner.max),
        )
    } else {
        let side = (inner.height() * 0.8).min(inner.width() * 0.3);
        let x = inner.left() + 2.0 + side / 2.0;
        (
            pos2(x, inner.center().y),
            side,
            Rect::from_min_max(pos2(x + side / 2.0 + 3.0, inner.top()), inner.max),
        )
    };
    let most = (size.y * if over { 0.13 } else { 0.18 }).clamp(11.0, 20.0);
    let text = |place: Rect| lines(p, caption, most, place.size() - vec2(4.0, 0.0));
    let (lines, fs) = text(place);
    if fs >= LEAST {
        let picture = Some((at, side));
        return Face {
            picture,
            place,
            lines,
            fs,
        };
    }
    let (lines, fs) = text(inner);
    Face {
        picture: None,
        place: inner,
        lines,
        fs,
    }
}

/// The button, `size` large.
pub fn button(
    ui: &mut egui::Ui,
    size: Vec2,
    label: &str,
    state: State,
    clickable: bool,
    t: f64,
) -> Response {
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let p = ui.painter();
    let (off, armed) = (state == State::Off, state == State::Armed);
    let bright = armed && (t * 2.5).fract() < 0.6;

    p.skin_fill(rect, 3.0, if off { DULL_BLACK } else { BLACK });
    let wide = (size.min_elem() * 0.17).max(7.0);
    stripes(p, rect, wide, if off { DULL } else { YELLOW });
    let b = border(size);
    let plate = rect.shrink(b);
    p.skin_fill(plate, 2.0, if bright { RED_PLATE } else { PLATE });
    let (edge, line) = if armed {
        (RED_FRAME, 2.0)
    } else {
        (PLATE, 1.0)
    };
    p.skin_frame(rect, 3.0, Stroke::new(line, edge), StrokeKind::Inside);

    let (picture, text) = match state {
        State::Off => (DULL_TEXT, DULL_TEXT),
        State::Armed => (Color32::WHITE, Color32::WHITE),
        _ => (RED, YELLOW),
    };
    let caption = if armed { "TAP AGAIN" } else { label };
    let face = face(p, rect, caption);
    let middle = Align2::CENTER_CENTER;
    if let Some((at, side)) = face.picture {
        if label == "EJECT" {
            seat_icon(p, at, side * 1.08, picture);
        } else if let Some(glyph) = glyph(label) {
            p.text(at, middle, glyph, FontId::proportional(side), picture);
        }
    }
    let Face {
        place, lines, fs, ..
    } = face;
    for (i, line) in lines.iter().enumerate() {
        let y = (i as f32 - (lines.len() as f32 - 1.0) / 2.0) * fs * 1.1;
        let at = place.center() + vec2(0.0, y);
        p.text(at, middle, *line, FontId::proportional(fs), text);
    }
    if state == State::Locked {
        let r = (size.min_elem() * 0.1).clamp(6.0, 14.0);
        let at = plate.right_top() + vec2(-r * 0.4, r * 0.4);
        p.circle_filled(at, r, PLATE);
        p.text(
            at,
            middle,
            icon::LOCK,
            FontId::proportional(r * 1.4),
            YELLOW,
        );
    }
    if clickable && resp.hovered() {
        p.skin_frame(
            rect,
            3.0,
            Stroke::new(2.0, col::accent()),
            StrokeKind::Inside,
        );
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_stays_in_its_shape() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(10.0, 10.0));
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
        let stripe = band(&corners, 5.0, 15.0);
        assert_eq!(stripe.len(), 6);
        for p in stripe {
            assert!(rect.contains(p) && (5.0..=15.0).contains(&(p.x + p.y)));
        }
        assert!(band(&corners, 21.0, 25.0).is_empty());
        assert_eq!(band(&corners, -5.0, 25.0), corners);
    }

    /// The names can be read and stay on the plate, down to the least size a canvas allows.
    #[test]
    fn names_fit() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let p = ui.painter();
            let heights = [40.0, 45.0, 50.0, 57.0, 58.0, 65.0, 80.0, 120.0];
            for (w, h) in (70..=130)
                .step_by(10)
                .flat_map(|w| heights.map(|h| (w as f32, h)))
            {
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
                for text in ["EMERGENCY EXIT", "SELF DESTRUCT", "EJECT", "TAP AGAIN"] {
                    let f = face(p, rect, text);
                    assert!(f.fs >= LEAST - 0.01, "{text} in {w}x{h}: {}", f.fs);
                    assert!(f.fs * 1.1 * f.lines.len() as f32 <= f.place.height());
                    for l in &f.lines {
                        assert!(width(p, l, f.fs) <= f.place.width(), "{text} in {w}x{h}");
                    }
                }
            }
            // With room enough the picture is there.
            let usual = Rect::from_min_size(Pos2::ZERO, vec2(80.0, 80.0));
            assert!(face(p, usual, "SELF DESTRUCT").picture.is_some());
        });
        out.textures_delta.clear();
    }
}
