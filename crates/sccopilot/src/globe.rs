//! The globe: a nav ball in the middle of the flight display in space, turned by the pilot's
//! stick. Replaced by the moving aircraft symbol (pfd.rs) and kept for later: only in builds
//! with the feature `globe`, never in a release. The tests compile it too, so it keeps working.

use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col};
use scmon_model::Controls;

use crate::pfd::{
    PfdData, earth, font, fuel_color, marker_offset, mode_box, path_angle_deg, readout, sky,
    smooth, wings,
};

/// The middle of the flight display in space (`mid`: everything between the mode row and the
/// heading tape).
#[allow(clippy::too_many_arguments)]
pub fn space(
    ctx: &egui::Context,
    p: &Painter,
    mid: Rect,
    d: &PfdData,
    speed: Option<f32>,
    heading_deg: Option<f32>,
    fs: f32,
    t: f64,
) {
    let f = d.flight;
    // The climb or descent (against the nearest body, when the game gives one) tilts the
    // ball; level without it.
    let vs = f
        .map(|f| f.vertical_speed_mps)
        .filter(|v| v.is_finite())
        .map(|v| smooth(ctx, "vs", v, false));
    let pitch = speed.zip(vs).map_or(0.0, |(s, v)| path_angle_deg(s, v));
    let level = Attitude::level(heading_deg.unwrap_or(0.0), pitch.clamp(-89.0, 89.0));
    // Without engines the ship does not follow the stick.
    let ball = match f.and_then(|f| f.controls) {
        Some(_) if d.engines == Some(false) => {
            (stick_attitude(ctx, &Controls::default(), level, t), true)
        }
        Some(c) => (stick_attitude(ctx, &c, level, t), true),
        None => (level, false),
    };
    navball(p, mid, d, speed, heading_deg, ball, fs);
    if let Some(q) = d
        .quantum
        .filter(|q| crate::qtd::spooling(Some(q), d.qt_mode))
    {
        let rad = (mid.height() * 0.5 - fs * 0.9).min(mid.width() * 0.5 - fs);
        let ball = Rect::from_center_size(mid.center(), vec2(rad * 2.0, rad * 2.0));
        crate::qtd::spool_rings(p, mid, ball, q, false, true, fs, t);
    }
}

/// Speed and its unit: m/s, km/s from 1 km/s.
fn speed_parts(s: f32) -> (String, &'static str) {
    if s >= 1000.0 {
        (format!("{:.2}", s / 1000.0), "km/s")
    } else {
        (format!("{s:.0}"), "m/s")
    }
}

/// How the ship lies: the rows turn a direction (east, up, north) into the pilot's view (right,
/// up, ahead).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attitude([[f32; 3]; 3]);

impl Attitude {
    /// Wings level, the nose at heading `hdg` and elevation `pitch` (degrees).
    pub fn level(hdg: f32, pitch: f32) -> Self {
        Self([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]).turned(pitch, 0.0, hdg)
    }

    /// Turned from there about the ship's own axes (degrees): nose to the right, then up, then
    /// a roll to the right.
    pub fn turned(self, pitch: f32, roll: f32, yaw: f32) -> Self {
        let mix = |a: [f32; 3], x: f32, b: [f32; 3], y: f32| -> [f32; 3] {
            std::array::from_fn(|i| a[i] * x + b[i] * y)
        };
        let [r, u, f] = self.0;
        let (s, c) = yaw.to_radians().sin_cos();
        let (r, f) = (mix(r, c, f, -s), mix(r, s, f, c));
        let (s, c) = pitch.to_radians().sin_cos();
        let (u, f) = (mix(u, c, f, -s), mix(u, s, f, c));
        let (s, c) = roll.to_radians().sin_cos();
        Self([mix(r, c, u, -s), mix(r, s, u, c), f])
    }

    /// Takes out what rounding adds up to over many turns.
    fn squared(self) -> Self {
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let unit = |a: [f32; 3]| {
            let l = dot(a, a).sqrt().max(1e-6);
            a.map(|x| x / l)
        };
        let f = unit(self.0[2]);
        let k = dot(self.0[1], f);
        let u = unit(std::array::from_fn(|i| self.0[1][i] - f[i] * k));
        // Right = up x ahead.
        let r = [
            u[1] * f[2] - u[2] * f[1],
            u[2] * f[0] - u[0] * f[2],
            u[0] * f[1] - u[1] * f[0],
        ];
        Self([r, u, f])
    }

    /// The heading of the nose, degrees.
    fn heading(&self) -> f32 {
        let f = self.0[2];
        f[0].atan2(f[2]).to_degrees()
    }
}

/// The fastest turns a full stick stands for, degrees per second: a middling ship's. The game
/// does not say what the ship does.
const PITCH_RATE: f32 = 40.0;
const YAW_RATE: f32 = 35.0;
const ROLL_RATE: f32 = 90.0;

/// The attitude in space, from the pilot's stick: the game sends no rotation. It starts level at
/// `start` and turns as long as the display is seen.
fn stick_attitude(ctx: &egui::Context, c: &Controls, start: Attitude, t: f64) -> Attitude {
    let id = egui::Id::unique("sccopilot-pfd-stick");
    let last = ctx.data(|d| d.get_temp::<(Attitude, [f32; 3], f64)>(id));
    let (att, rate, at) = last
        .filter(|(_, _, at)| t - at < 2.0)
        .unwrap_or((start, [0.0; 3], t));
    let dt = (t - at).clamp(0.0, 0.1) as f32;
    // A ship takes a moment to start and stop turning.
    let k = 1.0 - (-dt / 0.25).exp();
    let want = [c.pitch * PITCH_RATE, c.roll * ROLL_RATE, c.yaw * YAW_RATE];
    let rate: [f32; 3] = std::array::from_fn(|i| rate[i] + (want[i] - rate[i]) * k);
    let att = att
        .turned(rate[0] * dt, rate[1] * dt, rate[2] * dt)
        .squared();
    ctx.data_mut(|d| d.insert_temp(id, (att, rate, t)));
    if rate.iter().any(|r| r.abs() > 0.05) {
        ctx.request_repaint();
    }
    att
}

/// Where a point of the ball (heading `lon`, elevation `lat`, degrees) shows with the ship at
/// `att`: the nose is the middle of the ball, so the ball turns under it. Returns the offset
/// from the centre and the depth (> 0: the front side).
pub fn ball_point(lon: f32, lat: f32, att: &Attitude, radius: f32) -> (egui::Vec2, f32) {
    let (lon, lat) = (lon.to_radians(), lat.to_radians());
    let w = [lon.sin() * lat.cos(), lat.sin(), lon.cos() * lat.cos()];
    let [x, y, z] = att.0.map(|r| r[0] * w[0] + r[1] * w[1] + r[2] * w[2]);
    (vec2(x, -y) * radius, z)
}

/// A line over the ball through `pts` (heading, elevation), only its front side (broken where
/// it goes round the back).
fn ball_line(
    p: &Painter,
    c: Pos2,
    pts: impl Iterator<Item = (f32, f32)>,
    att: &Attitude,
    rad: f32,
    stroke: Stroke,
) {
    let mut run: Vec<Pos2> = Vec::new();
    for (lon, lat) in pts {
        let (v, z) = ball_point(lon, lat, att, rad);
        if z > 0.0 {
            run.push(c + v);
        } else if run.len() > 1 {
            p.add(Shape::line(std::mem::take(&mut run), stroke));
        } else {
            run.clear();
        }
    }
    if run.len() > 1 {
        p.add(Shape::line(run, stroke));
    }
}

/// Space: a nav ball in the middle that turns under the ship's nose (heading round the
/// equator, the climb or descent up and down it; the telemetry has no roll), the heading boxed
/// on top, and speed, G load, boost reserve and shields in the corners. With `by_stick` it
/// turns by the pilot's stick instead: an estimate, so it is marked EST and has no numbers.
fn navball(
    p: &Painter,
    r: Rect,
    d: &PfdData,
    speed: Option<f32>,
    heading: Option<f32>,
    (att, by_stick): (Attitude, bool),
    fs: f32,
) {
    let bw = (r.width() * 0.25).max(fs * 6.0);
    let bh = fs * 3.0;
    let c = r.center();
    let rad = (r.height() * 0.5 - fs * 0.9).min(r.width() * 0.5 - fs);
    let att = &att;
    let h = att.heading();
    // Opaque (one is drawn over the other).
    let sky = col::deep().blend(sky());
    let ground = col::deep().blend(earth());

    // Sky and ground split by the horizon (the equator seen from the nose): the disk in the
    // colour below the nose's side, the other side as one convex shape over it.
    // `up` is the sky's middle in the pilot's view; the horizon runs from rim to rim square to it.
    let up = [att.0[0][1], att.0[1][1], att.0[2][1]];
    let tilt = up[0].hypot(up[1]);
    let nose_up = up[2] >= 0.0;
    p.circle_filled(c, rad, if nose_up { ground } else { sky });
    if tilt < 0.01 {
        // Straight up or down: one colour.
        p.circle_filled(c, rad, if nose_up { sky } else { ground });
    } else {
        // Along the horizon, then back on the rim of the side drawn.
        let along = vec2(up[1], up[0]) / tilt;
        let bulge = vec2(-up[0], up[1]) / tilt * up[2];
        let side = vec2(up[0], -up[1]) / tilt * if nose_up { 1.0 } else { -1.0 };
        let half = |dir: egui::Vec2, back: f32| {
            (0..=48).map(move |i| {
                let (s, co) = (std::f32::consts::PI * i as f32 / 48.0).sin_cos();
                c + (along * co * back + dir * s) * rad
            })
        };
        let shape: Vec<Pos2> = half(bulge, 1.0).chain(half(side, -1.0)).collect();
        let color = if nose_up { sky } else { ground };
        p.add(Shape::convex_polygon(shape, color, Stroke::NONE));
    }
    for k in 0..8 {
        let w = rad * 0.025;
        p.circle_stroke(
            c,
            rad - w * (k as f32 + 0.5),
            Stroke::new(w, Color32::from_black_alpha(90 - k * 11)),
        );
    }
    // Lines of heading every 10° (stronger every 30°), elevation every 10°.
    for lon in (0..360).step_by(10) {
        let lon = lon as f32;
        let major = lon % 30.0 == 0.0;
        let stroke = Stroke::new(
            if major { 1.4 } else { 1.0 },
            col::text().gamma_multiply(if major { 0.55 } else { 0.22 }),
        );
        ball_line(
            p,
            c,
            (-18..=18).map(|j| (lon, j as f32 * 5.0)),
            att,
            rad,
            stroke,
        );
        let (v, z) = ball_point(lon, -6.0, att, rad);
        if major && z > 0.3 && !by_stick {
            let deg = lon as i32 % 360;
            let text = match deg {
                0 => "N".to_string(),
                90 => "E".into(),
                180 => "S".into(),
                270 => "W".into(),
                _ => format!("{deg:03}"),
            };
            p.text(
                c + v,
                Align2::CENTER_CENTER,
                text,
                font(fs * 0.85),
                col::text().gamma_multiply(z),
            );
        }
    }
    for lat in (-80i32..=80).step_by(10) {
        let lat_f = lat as f32;
        let stroke = if lat == 0 {
            Stroke::new(2.0, col::text())
        } else {
            Stroke::new(1.0, col::text().gamma_multiply(0.22))
        };
        ball_line(
            p,
            c,
            (0..=72).map(|j| (h - 180.0 + j as f32 * 5.0, lat_f)),
            att,
            rad,
            stroke,
        );
        // Elevations written a little left of the nose's heading.
        let (v, z) = ball_point(h - 14.0, lat_f, att, rad);
        if lat != 0 && z > 0.3 && !by_stick {
            p.text(
                c + v,
                Align2::CENTER_CENTER,
                format!("{}", lat.abs()),
                font(fs * 0.7),
                col::text().gamma_multiply(0.5 * z),
            );
        }
    }
    p.circle_stroke(c, rad, Stroke::new(2.0, col::line_strong()));
    // Marks left and right at the nose's level.
    for s in [-1.0f32, 1.0] {
        let x = c.x + s * (rad + 2.0);
        p.add(Shape::convex_polygon(
            vec![
                pos2(x, c.y),
                pos2(x + s * fs * 0.7, c.y - fs * 0.45),
                pos2(x + s * fs * 0.7, c.y + fs * 0.45),
            ],
            col::warn(),
            Stroke::NONE,
        ));
    }

    // The heading marker set through the API: a purple diamond on the horizon at its heading;
    // behind the ball an outline on the rim, on the side to turn to.
    if let Some(m) = d.marker.filter(|_| !by_stick) {
        let off = marker_offset(h, m.heading_deg);
        let s = fs * 0.6;
        let (v, z) = ball_point(m.heading_deg, 0.0, att, rad);
        let (at, filled) = if z > 0.17 {
            (c + v, true)
        } else {
            (c + vec2(off.signum() * (rad - s * 1.5), v.y), false)
        };
        let pts = vec![
            at + vec2(0.0, -s),
            at + vec2(s, 0.0),
            at + vec2(0.0, s),
            at + vec2(-s, 0.0),
        ];
        if filled {
            p.add(Shape::convex_polygon(
                pts,
                col::marker(),
                Stroke::new(1.0, col::deep()),
            ));
        } else {
            p.add(Shape::closed_line(pts, Stroke::new(2.0, col::marker())));
        }
    }

    // The ship: wings fixed in the middle, the nose marker on them with the heading and the
    // elevation under it.
    wings(
        p,
        Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0)),
        fs,
        vec2(0.0, 0.0),
        0.0,
    );
    nose_marker(p, c, fs);
    if let Some(hd) = heading.filter(|_| !by_stick) {
        let pitch = att.0[2][1].clamp(-1.0, 1.0).asin().to_degrees();
        p.text(
            c + vec2(0.0, fs * 2.2),
            Align2::CENTER_CENTER,
            format!("{:03.0}° {pitch:+.0}°", hd.rem_euclid(360.0)),
            font(fs * 0.9),
            col::ok(),
        );
    }

    // Heading boxed on the top of the ball.
    let hb = Rect::from_center_size(pos2(c.x, c.y - rad), vec2(fs * 5.2, fs * 1.9));
    p.skin_fill(hb, 4.0, col::deep());
    p.skin_frame(hb, 4.0, Stroke::new(1.5, col::text()), StrokeKind::Inside);
    p.text(
        hb.center(),
        Align2::CENTER_CENTER,
        match (by_stick, heading) {
            (true, _) => "EST".into(),
            (false, Some(h)) => format!("{:05.1}°", h.rem_euclid(360.0)),
            (false, None) => "—".to_string(),
        },
        font(fs * 1.2),
        if by_stick { col::muted() } else { col::ok() },
    );

    // The corners.
    let corner = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(bw, bh));
    let (left, right, top, bottom) = (r.left(), r.right() - bw, r.top(), r.bottom() - bh);
    let (spd, spd_unit) = speed.map_or(("—".into(), ""), speed_parts);
    readout(
        p,
        corner(left, top),
        "SPEED",
        spd,
        spd_unit,
        col::text(),
        fs,
    );
    let g = d.flight.and_then(|f| f.g_load).filter(|g| g.is_finite());
    readout(
        p,
        corner(right, top),
        "G LOAD",
        g.map_or("—".into(), |g| format!("{g:.1}")),
        "g",
        col::text(),
        fs,
    );
    let (boost, bc) = match d.boost {
        Some(b) => (
            format!("{:.0}", b.reserves_ratio * 100.0),
            if b.critical {
                col::bad()
            } else if b.engaged {
                col::glow()
            } else {
                col::text()
            },
        ),
        None => ("—".into(), col::muted()),
    };
    readout(p, corner(left, bottom), "BOOST", boost, "%", bc, fs);
    let (shld, sc) = match d.shields {
        Some(s) => (
            format!("{:.0}", s.level_ratio * 100.0),
            fuel_color(s.level_ratio * 0.5),
        ),
        None => ("—".into(), col::muted()),
    };
    readout(p, corner(right, bottom), "SHIELDS", shld, "%", sc, fs);
    // The speed limiter on: SPD boxed in cyan under the speed.
    if d.assists
        .and_then(|a| a.speed_limiter)
        .is_some_and(|x| x.active)
    {
        mode_box(p, pos2(left + fs * 0.3, top + bh + fs * 0.4), "SPD", fs);
    }
}

/// The nose marker: a green circle with three prongs (up, left, right), outlined in black.
fn nose_marker(p: &Painter, at: Pos2, fs: f32) {
    let r = fs * 0.65;
    let prong = fs * 0.6;
    for (w, col) in [(4.5, Color32::BLACK), (2.2, col::ok())] {
        let s = Stroke::new(w, col);
        p.circle_stroke(at, r, s);
        p.line_segment([at + vec2(0.0, -r), at + vec2(0.0, -r - prong)], s);
        p.line_segment([at + vec2(-r, 0.0), at + vec2(-r - prong, 0.0)], s);
        p.line_segment([at + vec2(r, 0.0), at + vec2(r + prong, 0.0)], s);
    }
    p.circle_filled(at, 2.0, col::ok());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ball_turns_with_the_ship() {
        let near = |p: (egui::Vec2, f32), x: f32, y: f32, z: f32| {
            assert!(
                (p.0 - vec2(x, y)).length() < 0.001 && (p.1 - z).abs() < 0.001,
                "{p:?}"
            );
        };
        // The nose's heading and elevation are the middle of the ball.
        let att = Attitude::level(120.0, 30.0);
        near(ball_point(120.0, 30.0, &att, 1.0), 0.0, 0.0, 1.0);
        assert!((att.heading() - 120.0).abs() < 0.001);
        let north = Attitude::level(0.0, 0.0);
        // Nose to the right: north goes left. Nose up: it goes down (screen y down).
        assert!(ball_point(0.0, 0.0, &north.turned(0.0, 0.0, 10.0), 1.0).0.x < -0.1);
        assert!(ball_point(0.0, 0.0, &north.turned(10.0, 0.0, 0.0), 1.0).0.y > 0.1);
        // A quarter roll to the right: the sky's middle goes to the left.
        near(
            ball_point(0.0, 90.0, &north.turned(0.0, 90.0, 0.0), 1.0),
            -1.0,
            0.0,
            0.0,
        );
        // Many small turns stay a rotation: all round is back at the start.
        let round = (0..3600).fold(north, |a, _| a.turned(0.1, 0.0, 0.0).squared());
        near(ball_point(0.0, 0.0, &round, 1.0), 0.0, 0.0, 1.0);
    }
}
