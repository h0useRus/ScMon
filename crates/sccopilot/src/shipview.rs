//! The MFD's SHIP page: the ship's own top view (from ScMon, nose up)
//! inside three rings, outside in: the shield faces, the armour (no data from the game yet: an
//! empty dashed ring keeps its place) and the hull. Readouts for the three below,
//! the ship's systems under them, and in the free corners what is known of the model: role, size,
//! crew, length. The SHIP page has all of that with the top, side and front views ([ship_card]).

use std::f32::consts::{PI, TAU};

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col, level_color};

use scmon_model::VehicleModel;

use crate::ships::{Look, Picture};
use crate::weaponsview::fit;
use crate::widgets::{Lamp, arc_points};

/// How long a face that just lost shield stays outlined.
const HIT_S: f64 = 1.5;
/// A face losing more than this within [`HIT_WINDOW_S`] took a hit (a slow drain does not).
const HIT_DROP: f32 = 0.03;
const HIT_WINDOW_S: f64 = 0.5;

/// What the page shows.
pub struct ShipData<'a> {
    /// Display name, for the title.
    pub name: &'a str,
    /// The manufacturer, under the name in the title.
    pub maker: &'a str,
    /// Its model, as ScMon knows it, and the top view.
    pub look: &'a Look,
    pub hull: Option<f32>,
    /// Shield level per face, as the game lists them; `None` without shields.
    pub faces: Option<&'a [f32]>,
    pub shield: Option<f32>,
    /// The ship's systems, most important first: caption, lamp, flashing.
    pub status: &'a [(&'static str, Lamp, bool)],
}

/// Where each face sits round the ship (start, end angle; 0 = right, clockwise, nose up): one
/// face all round; two the front and rear halves; four front, rear, left, right (the game does
/// not name them: the usual guess); any other number equal sectors clockwise from the nose.
fn face_spans(n: usize) -> Vec<(f32, f32)> {
    let gap = 3f32.to_radians();
    match n {
        0 => vec![],
        1 => vec![(-PI / 2.0, 1.5 * PI)],
        2 => vec![(-PI + gap, -gap), (gap, PI - gap)],
        _ => {
            let step = TAU / n as f32;
            // On screen clockwise from the nose: front, right, rear, left.
            let slot = |f: usize| if n == 4 { [0, 2, 3, 1][f] } else { f };
            (0..n)
                .map(|f| {
                    let a0 = -PI / 2.0 - step / 2.0 + slot(f) as f32 * step;
                    (a0 + gap, a0 + step - gap)
                })
                .collect()
        }
    }
}

fn face_label(n: usize, f: usize) -> Option<&'static str> {
    match n {
        2 => ["FRONT", "REAR"].get(f).copied(),
        4 => ["FRONT", "REAR", "LEFT", "RIGHT"].get(f).copied(),
        _ => None,
    }
}

fn shield_color(v: f32) -> Color32 {
    if v >= 0.5 {
        col::glow()
    } else {
        level_color(v)
    }
}

fn arc(p: &Painter, c: Pos2, r: f32, a0: f32, a1: f32, w: f32, color: Color32) {
    if a1 > a0 {
        p.add(Shape::line(arc_points(c, r, a0, a1), Stroke::new(w, color)));
    }
}

/// One face's hit tracking: a recent high it is compared with (value, when), the last hit.
#[derive(Clone, Copy)]
struct Face {
    high: f32,
    since: f64,
    hit: f64,
}

/// Updates the tracking with this frame's faces; true for each face outlined as just hit.
fn track(state: &mut Vec<Face>, faces: &[f32], t: f64) -> Vec<bool> {
    if state.len() != faces.len() {
        *state = faces
            .iter()
            .map(|&f| Face {
                high: f,
                since: t,
                hit: f64::NEG_INFINITY,
            })
            .collect();
    }
    for (s, &f) in state.iter_mut().zip(faces) {
        if s.high - f > HIT_DROP {
            s.hit = t;
            (s.high, s.since) = (f, t);
        } else if f >= s.high || t - s.since > HIT_WINDOW_S {
            (s.high, s.since) = (f, t);
        }
    }
    state.iter().map(|s| t - s.hit < HIT_S).collect()
}

/// [`track`] with its state kept across frames.
fn hits(ctx: &egui::Context, faces: &[f32], t: f64) -> Vec<bool> {
    let id = egui::Id::unique("sccopilot-ship-hits");
    let mut state: Vec<Face> = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let out = track(&mut state, faces, t);
    ctx.data_mut(|d| d.insert_temp(id, state));
    if out.iter().any(|&h| h) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    out
}

/// The name at the top of `r`, as large as 1.5 `fs` allows, the manufacturer small under it;
/// returns the width of the wider one.
fn title(p: &egui::Painter, r: Rect, maker: &str, name: &str, fs: f32) -> f32 {
    let name = name.to_uppercase();
    let mut g = p.layout_no_wrap(name.clone(), FontId::proportional(fs * 1.5), col::text());
    if g.size().x > r.width() && g.size().x > 0.0 {
        let size = (fs * 1.5 * r.width() / g.size().x).max(fs * 0.7);
        g = p.layout_no_wrap(name, FontId::proportional(size), col::text());
    }
    let width = g.size().x;
    p.galley(
        pos2(
            r.center().x - g.size().x / 2.0,
            r.top() + fs * 0.8 - g.size().y / 2.0,
        ),
        g,
        col::text(),
    );
    let maker = p.text(
        pos2(r.center().x, r.top() + fs * 1.95),
        Align2::CENTER_CENTER,
        maker.trim().to_uppercase(),
        FontId::proportional((fs * 0.7).max(9.0)),
        col::muted(),
    );
    width.max(maker.width())
}

/// A small caption with its value under it, `at` their top left, or right with `right`.
fn fact(p: &Painter, at: Pos2, right: bool, label: &str, value: &str, fs: f32, room: f32) {
    let mut y = at.y;
    for (text, size, color) in [
        (label, (fs * 0.85).max(8.0), col::muted()),
        (value, fs * 1.4, col::text()),
    ] {
        let g = fit(p, text, size, color, room);
        let x = if right { at.x - g.size().x } else { at.x };
        let h = g.size().y;
        p.galley(pos2(x, y), g, color);
        y += h;
    }
}

/// What is known of the model in the corners the rings leave free: the role top right (`room`
/// wide), size and crew bottom left, the length bottom right.
fn corners(p: &Painter, r: Rect, bottom: f32, model: &VehicleModel, room: f32, fs: f32) {
    let pad = fs * 0.4;
    let x = r.right() - pad;
    let mut y = r.top() + fs * 0.2;
    let mut line = |text: &str, size: f32, color: Color32| {
        let g = fit(p, text, size, color, room);
        let h = g.size().y;
        p.galley(pos2(x - g.size().x, y), g, color);
        y += h;
    };
    if let Some(roles) = &model.role {
        line("ROLE", (fs * 0.85).max(8.0), col::muted());
        for role in roles.split(" / ") {
            line(role, fs * 1.3, col::text());
        }
    }
    if let Some(career) = &model.career {
        line(career, fs * 1.05, col::glow());
    }

    let top = bottom - fs * 2.9;
    let left = r.left() + pad;
    for (x, label, value) in [
        (left, "SIZE", model.size),
        (left + fs * 3.4, "CREW", model.crew),
    ] {
        if let Some(v) = value {
            fact(p, pos2(x, top), false, label, &v.to_string(), fs, fs * 3.0);
        }
    }
    let units = crate::units::current();
    if let Some(l) = model.length_m {
        fact(
            p,
            pos2(x, top),
            true,
            "LENGTH",
            &format!("{} {}", units.size(l), units.height().1),
            fs,
            fs * 7.0,
        );
    }
}

/// Draws the page in `r`; `fs` the MFD's text size.
pub fn ship_page(ui: &egui::Ui, r: Rect, d: &ShipData, fs: f32, t: f64) {
    let p = ui.painter_at(r);
    let font = |k: f32| FontId::proportional(fs * k);

    // Title: the name, the manufacturer under it.
    let title_w = title(&p, r, d.maker, d.name, fs);

    // The ship's systems along the bottom, most important first, in two rows.
    let lamp_h = fs * 2.0;
    let lgap = fs * 0.4;
    let per_row = d.status.len().div_ceil(2).max(1);
    let lw = (r.width() - (per_row as f32 - 1.0) * lgap) / per_row as f32;
    let rows = d.status.len().div_ceil(per_row).max(1) as f32;
    let lamps_top = r.bottom() - rows * lamp_h - (rows - 1.0) * lgap;
    for (i, &(text, lamp, flashing)) in d.status.iter().enumerate() {
        let (ri, ci) = (i / per_row, i % per_row);
        let b = Rect::from_min_size(
            pos2(
                r.left() + ci as f32 * (lw + lgap),
                lamps_top + ri as f32 * (lamp_h + lgap),
            ),
            vec2(lw, lamp_h),
        );
        crate::widgets::lamp(&p, b, text, fs * 0.85, lamp, flashing, t);
    }
    if d.status.iter().any(|s| s.2) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }

    // The shield and the hull above them, one line each (no armour value from the game yet).
    let box_h = fs * 2.4;
    let row = Rect::from_min_size(
        pos2(r.left(), lamps_top - fs * 0.5 - box_h),
        vec2(r.width(), box_h),
    );
    let gap = fs * 0.5;
    let bw = (row.width() - gap) / 2.0;
    let n = d.faces.map_or(0, <[f32]>::len);
    let pct = |v: Option<f32>| v.map_or("—".to_string(), |v| format!("{:.0}%", v * 100.0));
    let cols = [
        (
            "SHIELD",
            pct(d.shield),
            d.shield.map_or(col::line_strong(), shield_color),
        ),
        (
            "HULL",
            pct(d.hull),
            d.hull.map_or(col::line_strong(), level_color),
        ),
    ];
    for (i, (label, value, color)) in cols.into_iter().enumerate() {
        let b = Rect::from_min_size(
            pos2(row.left() + i as f32 * (bw + gap), row.top()),
            vec2(bw, box_h),
        );
        p.skin_fill(b, 2.0, col::deep());
        p.skin_frame(b, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
        let pad = fs * 0.7;
        p.text(
            pos2(b.left() + pad, b.center().y),
            Align2::LEFT_CENTER,
            label,
            font(0.9),
            col::muted(),
        );
        p.text(
            pos2(b.right() - pad, b.center().y),
            Align2::RIGHT_CENTER,
            value,
            font(1.45),
            color,
        );
    }

    // The rings, with room round them for the face labels.
    let area = Rect::from_min_max(
        pos2(r.left(), r.top() + fs * 2.6),
        pos2(r.right(), row.top() - fs * 0.6),
    );
    let c = area.center();
    let label_room = if matches!(n, 2 | 4) {
        fs * 3.2
    } else {
        fs * 0.6
    };
    let outer = ((area.width().min(area.height())) / 2.0 - label_room).max(fs * 4.0);
    let w = (outer * 0.055).clamp(3.0, fs * 1.1);
    let step = w * 1.9;

    if let Some(model) = &d.look.model {
        // Beside the title, or under it when a long name leaves too little.
        let beside = (r.width() - title_w) / 2.0 - fs * 1.4;
        let (top, room) = if beside >= fs * 8.5 {
            (r.top(), beside)
        } else {
            (area.top(), fs * 8.5)
        };
        corners(
            &p,
            Rect::from_min_max(pos2(r.left(), top), r.max),
            area.bottom(),
            model,
            room,
            fs,
        );
    }

    // Shields.
    let spans = face_spans(n);
    let hit = d.faces.map(|f| hits(ui.ctx(), f, t)).unwrap_or_default();
    if n == 0 {
        arc(&p, c, outer, 0.0, TAU, w, col::line());
    }
    for (f, &(a0, a1)) in spans.iter().enumerate() {
        let v = d
            .faces
            .and_then(|fs| fs.get(f))
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        arc(&p, c, outer, a0, a1, w, col::line());
        // Fills from the middle of its arc outwards.
        let (mid, half) = ((a0 + a1) / 2.0, (a1 - a0) / 2.0 * v);
        arc(&p, c, outer, mid - half, mid + half, w, shield_color(v));
        if hit.get(f).copied().unwrap_or(false) {
            let blink = ((t * 6.0).sin() * 0.5 + 0.5) as f32;
            let col = col::bad().gamma_multiply(0.4 + 0.6 * blink);
            for rr in [outer + w * 0.5 + w * 0.4, outer - w * 0.5 - w * 0.4] {
                arc(&p, c, rr, a0, a1, (w * 0.25).max(1.0), col);
            }
        }
        if let Some(label) = face_label(n, f) {
            let m = (a0 + a1) / 2.0;
            let at = c + vec2(m.cos(), m.sin()) * (outer + w + fs * 1.2);
            p.text(
                at - vec2(0.0, fs * 0.55),
                Align2::CENTER_CENTER,
                label,
                font(0.85),
                col::muted(),
            );
            p.text(
                at + vec2(0.0, fs * 0.55),
                Align2::CENTER_CENTER,
                format!("{:.0}", v * 100.0),
                font(1.2),
                shield_color(v),
            );
        }
    }

    // Armour: no data yet, its place kept by a dashed ring.
    let armour = outer - step;
    let dashes = 64;
    for i in 0..dashes {
        let a = i as f32 * TAU / dashes as f32;
        arc(
            &p,
            c,
            armour,
            a,
            a + TAU / dashes as f32 * 0.45,
            (w * 0.3).max(1.0),
            col::line(),
        );
    }

    // Hull: one ring, filled clockwise from the nose.
    let hull_r = armour - step;
    arc(&p, c, hull_r, 0.0, TAU, w, col::line());
    if let Some(h) = d.hull {
        let h = h.clamp(0.0, 1.0);
        arc(
            &p,
            c,
            hull_r,
            -PI / 2.0,
            -PI / 2.0 + TAU * h,
            w,
            level_color(h),
        );
    }
    p.line_segment(
        [c - vec2(0.0, hull_r + w), c - vec2(0.0, hull_r - w)],
        Stroke::new(1.5, col::muted()),
    );

    // The ship, inside the hull ring.
    let room = (hull_r - w) * 2.0 * 0.86;
    match &d.look.top {
        Picture::Ready(tex) => {
            let size = tex.size_vec2();
            let k = room / size.x.max(size.y);
            p.image(
                tex.id(),
                Rect::from_center_size(c, size * k),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                sc_ui::col::mode(),
            );
        }
        Picture::Missing => no_image(&p, c, hull_r - w, d.name.trim().is_empty(), fs),
        Picture::Waiting => {}
    }
}

/// The message in the rings without an image of the ship, `r` the free radius: its second line
/// only while there is no ship at all, and where it can be read.
fn no_image(p: &Painter, c: Pos2, r: f32, waiting: bool, fs: f32) {
    // The second line is about 11 times as wide as `fs`: kept inside the hull ring.
    let fs = fs.min(r / 7.5);
    let sub = waiting && fs >= 7.0;
    let lines: &[(f32, &str, f32, Color32)] = if sub {
        &[
            (-0.8, "NO DATA", 2.0, col::text()),
            (1.0, "WAITING FOR THE SHIP", 0.9, col::muted()),
        ]
    } else {
        &[(-0.1, "NO DATA", 2.0, col::text())]
    };
    for &(y, text, k, color) in lines {
        p.text(
            c + vec2(0.0, fs * y),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(fs * k),
            color,
        );
    }
    for y in [-2.6, 2.4] {
        p.line_segment(
            [c + vec2(-r * 0.5, fs * y), c + vec2(r * 0.5, fs * y)],
            Stroke::new(1.0, col::line_strong()),
        );
    }
}

/// A measure beside a view: its line with an end mark at each end, and the text at its middle,
/// left of an upright one and under a level one.
fn measure(p: &Painter, a: Pos2, b: Pos2, text: &str, fs: f32) {
    let stroke = Stroke::new(1.0, col::glow());
    let upright = a.x == b.x;
    let end = if upright {
        vec2(fs * 0.35, 0.0)
    } else {
        vec2(0.0, fs * 0.35)
    };
    p.line_segment([a, b], stroke);
    p.line_segment([a - end, a + end], stroke);
    p.line_segment([b - end, b + end], stroke);
    let g = p.layout_no_wrap(text.into(), FontId::proportional(fs), col::text());
    let mid = a + (b - a) / 2.0;
    if upright {
        // Turned to read upwards: its left end is at the bottom.
        let at = pos2(mid.x - fs * 0.5 - g.size().y, mid.y + g.size().x / 2.0);
        p.add(egui::epaint::TextShape::new(at, g, col::text()).with_angle(-PI / 2.0));
    } else {
        p.galley(
            pos2(mid.x - g.size().x / 2.0, mid.y + fs * 0.35),
            g,
            col::text(),
        );
    }
}

/// Draws the SHIP page in `r`: the top, side and front views with the dimensions, over the facts.
pub fn ship_card(
    ui: &egui::Ui,
    r: Rect,
    vehicle: Option<&scmon_model::Vehicle>,
    look: &Look,
    fs: f32,
) {
    let p = ui.painter_at(r);
    let Some(v) = vehicle else {
        no_image(&p, r.center(), r.width() * 0.4, true, fs);
        return;
    };
    title(&p, r, &v.manufacturer, &v.name, fs);
    let none = VehicleModel::default();
    let m = look.model.as_ref().unwrap_or(&none);
    let units = crate::units::current();
    let unit = units.height().1;
    let measured = |d: Option<f32>| d.map(|d| format!("{} {unit}", units.size(d)));

    // The facts, two rows along the bottom.
    let row = fs * 3.5;
    let facts = Rect::from_min_max(pos2(r.left(), r.bottom() - row * 2.0), r.max);
    let line = Stroke::new(1.0, col::line());
    for i in 0..2 {
        p.hline(facts.x_range(), facts.top() + row * i as f32, line);
    }
    p.vline(facts.center().x, facts.y_range(), line);
    let or_dash = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    let dims = [m.length_m, m.width_m, m.height_m];
    let dims = dims.iter().any(Option::is_some).then(|| {
        let all = dims.map(|d| or_dash(d.map(|d| units.size(d))));
        format!("{} {unit}", all.join(" × "))
    });
    let half = facts.width() / 2.0;
    let cell = |x: f32, y: usize, room: f32, label: &str, value: Option<String>| {
        let at = facts.min + vec2(half * x + fs * 0.6, row * y as f32 + fs * 0.45);
        fact(&p, at, false, label, &or_dash(value), fs, room - fs);
    };
    cell(0.0, 0, half, "ROLE", m.role.clone());
    cell(1.0, 0, half, "CAREER", m.career.clone());
    cell(0.0, 1, half / 2.0, "SIZE", m.size.map(|s| s.to_string()));
    cell(0.5, 1, half / 2.0, "CREW", m.crew.map(|c| c.to_string()));
    cell(1.0, 1, half, "LENGTH × WIDTH × HEIGHT", dims);

    // The views over them.
    let area = Rect::from_min_max(
        pos2(r.left(), r.top() + fs * 3.0),
        pos2(r.right(), facts.top() - fs * 0.4),
    );
    if matches!(look.top, Picture::Missing) {
        no_image(&p, area.center(), area.height() / 2.0, false, fs);
        return;
    }
    let caption = |view: Rect, text: &str| {
        p.text(
            pos2(view.center().x, view.top()),
            Align2::CENTER_TOP,
            text,
            FontId::proportional((fs * 0.7).max(7.0)),
            col::muted(),
        );
    };
    // The view as large as `room` allows, in its middle; returns where it is.
    let draw = |view: &Picture, room: Rect| {
        let Picture::Ready(tex) = view else {
            return None;
        };
        let size = tex.size_vec2();
        let k = (room.width() / size.x).min(room.height() / size.y);
        let at = Rect::from_center_size(room.center(), size * k);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        p.image(tex.id(), at, uv, col::mode());
        Some(at)
    };
    let dim = fs * 2.5;
    let cut = area.left() + area.width() * 0.52;
    let top = Rect::from_min_max(area.min, pos2(cut, area.bottom()));
    let side = Rect::from_min_max(
        pos2(cut + fs, area.top()),
        pos2(area.right() - fs * 0.4, area.center().y),
    );
    let front = Rect::from_min_max(
        pos2(cut + fs, area.center().y + fs * 0.4),
        pos2(area.right() - fs * 0.4, area.bottom()),
    );
    let gap = fs * 0.7;
    // Room for the caption over a view, and the measures left of it and under it.
    let inside = |view: Rect, left: f32, under: f32| {
        Rect::from_min_max(view.min + vec2(left, fs * 1.4), view.max - vec2(0.0, under))
    };
    if let Some(at) = draw(&look.top, inside(top, dim, dim)) {
        caption(top, "TOP");
        if let Some(l) = measured(m.length_m) {
            let x = at.left() - gap;
            measure(&p, pos2(x, at.top()), pos2(x, at.bottom()), &l, fs);
        }
        if let Some(w) = measured(m.width_m) {
            let y = at.bottom() + gap;
            measure(&p, pos2(at.left(), y), pos2(at.right(), y), &w, fs);
        }
    }
    if draw(&look.side, inside(side, 0.0, 0.0)).is_some() {
        caption(side, "SIDE");
    }
    if let Some(at) = draw(&look.front, inside(front, dim, 0.0)) {
        caption(front, "FRONT");
        if let Some(h) = measured(m.height_m) {
            let x = at.left() - gap;
            measure(&p, pos2(x, at.top()), pos2(x, at.bottom()), &h, fs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sharp_drop_is_a_hit_a_slow_drain_is_not() {
        let mut s = Vec::new();
        assert_eq!(track(&mut s, &[1.0, 1.0], 0.0), [false, false]);
        // The rear face drains 1 % a second: never a hit.
        for i in 1..=40 {
            let t = i as f64 * 0.05;
            assert_eq!(
                track(&mut s, &[1.0, 1.0 - 0.01 * t as f32], t),
                [false, false]
            );
        }
        // The front loses 10 % at once: outlined, then not after HIT_S.
        assert_eq!(track(&mut s, &[0.9, 0.98], 2.05), [true, false]);
        assert_eq!(track(&mut s, &[0.9, 0.98], 3.0), [true, false]);
        assert_eq!(track(&mut s, &[0.9, 0.98], 3.6), [false, false]);
    }

    #[test]
    fn four_faces_front_top_right_right() {
        let s = face_spans(4);
        let mid = |i: usize| ((s[i].0 + s[i].1) / 2.0).to_degrees().round();
        assert_eq!([mid(0), mid(1), mid(2), mid(3)], [-90.0, 90.0, 180.0, 0.0]);
    }
}
