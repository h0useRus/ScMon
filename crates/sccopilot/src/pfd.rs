//! The primary flight display, shown on the FLT page of the MFD, laid out like an airliner glass
//! cockpit: mode strip (IFCS assists) on top, then from the left the G gauge, the speed tape with
//! its trend arrow, the attitude, the altitude tape with the ground and the vertical speed scale;
//! the heading tape below.
//!
//! The telemetry has no pitch or roll. The horizon follows the flight path angle (the climb or
//! descent against the horizontal speed) and stays wings level; it is labeled FPA.
//!
//! Ground vehicles, grav-lev bikes and boats get a drive display instead: G, speed in km/h, a
//! compass rose with the grade of the slope, and the elevation.

use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2,
};
use sc_ui::{ACCENT, BAD, BG_DEEP, GLOW, LINE, LINE_STRONG, MUTED, OK, TEXT, WARN};
use scmon_model::{Assist, Assists, Flight, VehicleKind};

use crate::flight::fmt_dist;

/// What the display shows; every part copes with missing data.
pub struct PfdData<'a> {
    pub flight: Option<&'a Flight>,
    pub assists: Option<&'a Assists>,
    pub landed: Option<bool>,
    pub kind: VehicleKind,
}

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Vehicles that drive (or float, or hover) rather than fly.
pub fn is_ground(kind: VehicleKind) -> bool {
    matches!(
        kind,
        VehicleKind::Ground | VehicleKind::Gravlev | VehicleKind::Boat
    )
}

/// Flight path angle in degrees: positive when climbing. 0 below 1 m/s.
pub fn path_angle_deg(speed: f32, vertical: f32) -> f32 {
    if speed.is_nan() || speed < 1.0 || !vertical.is_finite() {
        return 0.0;
    }
    let v = vertical.clamp(-speed, speed);
    let h = (speed * speed - v * v).max(0.0).sqrt();
    v.atan2(h).to_degrees()
}

/// Grade of a slope in percent from its angle (rise over run), within ±999 %.
pub fn grade_pct(angle_deg: f32) -> f32 {
    // tan() of a rounded ±90° can flip sign: stay below it.
    (angle_deg.clamp(-89.0, 89.0).to_radians().tan() * 100.0).clamp(-999.0, 999.0)
}

/// A round label step (1, 2, 5 x 10^n) so that a tape shows about seven labels around `v`.
pub fn nice_step(v: f32, min: f32) -> f32 {
    let raw = (v.abs() / 8.0).max(min);
    let p = 10f32.powf(raw.log10().floor());
    let m = raw / p;
    let n = if m >= 5.0 {
        5.0
    } else if m >= 2.0 {
        2.0
    } else {
        1.0
    };
    n * p
}

/// Vertical speed scale: 0 at the middle, ±1 at ±50 m/s, roughly logarithmic.
pub fn vsi_pos(v: f32) -> f32 {
    let a = (1.0 + v.abs().min(50.0) / 2.0).ln() / 26f32.ln();
    a.copysign(v)
}

/// Acceleration (m/s²) from the speed samples, smoothed; kept in egui's memory.
fn speed_trend(ctx: &egui::Context, t: f64, speed: f32) -> f32 {
    let id = egui::Id::unique("sccopilot-pfd-speed-trend");
    // (time of the last new sample, its speed, smoothed acceleration)
    let (lt, ls, acc) = ctx
        .data(|d| d.get_temp::<(f64, f32, f32)>(id))
        .unwrap_or((t, speed, 0.0));
    let dt = (t - lt) as f32;
    let next = if speed == ls {
        // Same sample as before (the screen repaints faster than the telemetry): keep, and let
        // the arrow fade when the data stops.
        (lt, ls, if dt > 1.5 { 0.0 } else { acc })
    } else if dt > 0.0 && dt < 1.5 {
        let a = (speed - ls) / dt;
        let k = (dt / 0.8).min(1.0);
        (t, speed, acc + (a - acc) * k)
    } else {
        (t, speed, 0.0)
    };
    ctx.data_mut(|d| d.insert_temp(id, next));
    next.2
}

/// Draws the display in `rect`.
pub fn pfd(ui: &mut egui::Ui, rect: Rect, d: &PfdData, t: f64) {
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter_at(rect);
    let fs = (rect.height() / 30.0)
        .min(rect.width() / 32.0)
        .clamp(8.0, 15.0);
    let f = d.flight;
    let ground_view = is_ground(d.kind);

    let fma = Rect::from_min_size(rect.min, vec2(rect.width(), fs * 2.0));
    let hdg_h = if ground_view { 0.0 } else { fs * 3.4 };
    let mid = Rect::from_min_max(
        pos2(rect.left(), fma.bottom() + 6.0),
        pos2(
            rect.right(),
            rect.bottom() - hdg_h - if ground_view { 0.0 } else { 6.0 },
        ),
    );
    // Columns: G | SPD | centre | ALT | V/S (no V/S on the ground).
    let w = mid.width();
    let gap = (w * 0.012).clamp(3.0, 6.0);
    let g_w = (w * 0.075).max(fs * 2.8);
    let spd_w = (w * 0.15).max(fs * 4.4);
    let alt_w = (w * 0.16).max(fs * 5.2);
    let vsi_w = if ground_view {
        0.0
    } else {
        (w * 0.07).max(fs * 2.6)
    };
    let col = |x0: f32, x1: f32| Rect::from_min_max(pos2(x0, mid.top()), pos2(x1, mid.bottom()));
    let g_r = col(mid.left(), mid.left() + g_w);
    let spd = col(g_r.right() + gap, g_r.right() + gap + spd_w);
    let vsi = col(mid.right() - vsi_w, mid.right());
    let alt_right = if ground_view {
        mid.right()
    } else {
        vsi.left() - gap
    };
    let alt = col(alt_right - alt_w, alt_right);
    let centre = col(spd.right() + gap, alt.left() - gap);

    mode_strip(&p, fma, d, fs);
    g_gauge(&p, g_r, f, fs, t);

    // Speed tape (km/h on the ground) and trend arrow.
    let speed = f.map(|f| f.speed_mps).filter(|s| s.is_finite());
    let acc = speed.map_or(0.0, |s| speed_trend(ui.ctx(), t, s));
    let (unit, title) = if ground_view {
        (3.6, "SPD km/h")
    } else {
        (1.0, "SPD m/s")
    };
    let shown = speed.map(|s| s * unit);
    tape(&p, spd, shown, Side::Speed, fs, None, title, 10.0);
    if let Some(s) = shown {
        let step = nice_step(s, 10.0);
        let ppu = (spd.height() - fs * 1.5) / (7.0 * step);
        let dy = (acc * unit * 10.0 * ppu).clamp(-spd.height() * 0.4, spd.height() * 0.4);
        if dy.abs() > 6.0 {
            let x = spd.right() - 4.0;
            let (a, b) = (pos2(x, spd.center().y), pos2(x, spd.center().y - dy));
            p.line_segment([a, b], Stroke::new(2.0, GLOW));
            let dir = if dy > 0.0 { 1.0 } else { -1.0 };
            p.add(Shape::convex_polygon(
                vec![b, b + vec2(-4.0, 7.0 * dir), b + vec2(4.0, 7.0 * dir)],
                GLOW,
                Stroke::NONE,
            ));
        }
    }

    // Altitude tape with the ground under it (elevation on the ground).
    let altitude = f.and_then(|f| f.altitude_m).filter(|a| a.is_finite());
    let radar = f
        .and_then(|f| f.radar_altitude_m)
        .filter(|a| a.is_finite() && *a >= 0.0);
    let terrain = if ground_view {
        None
    } else {
        altitude.zip(radar).map(|(a, r)| a - r)
    };
    let alt_title = if ground_view { "ELEV m" } else { "ALT m" };
    tape(
        &p,
        alt,
        altitude,
        Side::Altitude,
        fs,
        terrain,
        alt_title,
        20.0,
    );

    let vs = f.map(|f| f.vertical_speed_mps).filter(|v| v.is_finite());
    let heading_deg = f.map(|f| f.heading_deg).filter(|h| h.is_finite());
    if ground_view {
        let slope = speed.zip(vs).map(|(s, v)| path_angle_deg(s, v));
        ground_panel(&p, centre, heading_deg, slope, radar, d.kind, fs);
        return;
    }
    vertical_speed(&p, vsi, vs, radar, fs);
    let pitch = match (speed, vs, altitude) {
        (Some(s), Some(v), Some(_)) => Some(path_angle_deg(s, v)),
        _ => None,
    };
    attitude(&p, centre, pitch, radar, fs, d.landed == Some(true));
    let hdg = Rect::from_min_max(
        pos2(centre.left(), rect.bottom() - hdg_h),
        pos2(centre.right(), rect.bottom()),
    );
    heading(&p, hdg, heading_deg, fs);
}

/// Mode strip. Flight: coupling, ESP, G-safe, cruise / speed limiter, landed. Ground: the kind
/// of vehicle and the assists it has. Green active, gray off.
fn mode_strip(p: &Painter, r: Rect, d: &PfdData, fs: f32) {
    p.rect_filled(r, 4.0, Color32::from_black_alpha(80));
    let a = d.assists;
    let on = |x: Option<Assist>| x.filter(|x| x.enabled).map(|x| x.active);
    let flag = |x: Option<Assist>, name: &'static str| match on(x) {
        Some(true) => (name, OK),
        _ => (name, LINE_STRONG),
    };
    let mut cells: Vec<(&str, Color32)> = Vec::new();
    if is_ground(d.kind) {
        cells.push((
            match d.kind {
                VehicleKind::Gravlev => "GRAV-LEV",
                VehicleKind::Boat => "BOAT",
                _ => "GROUND",
            },
            ACCENT,
        ));
        for (x, name) in [
            (a.and_then(|a| a.esp), "ESP"),
            (a.and_then(|a| a.speed_limiter), "SPD LIM"),
            (a.and_then(|a| a.cruise), "CRUISE"),
        ] {
            if on(x).is_some() {
                cells.push(flag(x, name));
            }
        }
    } else {
        match a.and_then(|a| on(a.coupled)) {
            Some(true) => cells.push(("COUPLED", OK)),
            Some(false) => cells.push(("DECOUPLED", WARN)),
            None => cells.push(("—", MUTED)),
        }
        cells.push(flag(a.and_then(|a| a.esp), "ESP"));
        cells.push(flag(a.and_then(|a| a.g_safe), "G-SAFE"));
        if a.and_then(|a| on(a.cruise)) == Some(true) {
            cells.push(("CRUISE", ACCENT));
        } else {
            cells.push(flag(a.and_then(|a| a.speed_limiter), "SPD LIM"));
        }
        cells.push(match d.landed {
            Some(true) => ("LANDED", ACCENT),
            Some(false) => ("AIRBORNE", OK),
            None => ("—", MUTED),
        });
    }
    let cw = r.width() / cells.len() as f32;
    for (i, (text, c)) in cells.iter().enumerate() {
        let x = r.left() + cw * i as f32;
        if i > 0 {
            p.line_segment(
                [pos2(x, r.top() + 4.0), pos2(x, r.bottom() - 4.0)],
                Stroke::new(1.0, LINE),
            );
        }
        p.text(
            pos2(x + cw / 2.0, r.center().y),
            Align2::CENTER_CENTER,
            *text,
            font(fs * 0.95),
            *c,
        );
    }
}

/// G gauge: a vertical scale from 0 to the ship's limit with green, amber (half the limit) and
/// red (80 %) bands, a bar up to the current load and its value at the bottom.
fn g_gauge(p: &Painter, r: Rect, f: Option<&Flight>, fs: f32, t: f64) {
    p.rect_filled(r, 2.0, Color32::from_black_alpha(90));
    p.rect_stroke(r, 2.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let g = f.and_then(|f| f.g_load).filter(|g| g.is_finite());
    let max = f
        .and_then(|f| f.g_load_max)
        .filter(|m| m.is_finite() && *m > 0.0)
        .unwrap_or(9.0);
    let ratio = g.map(|g| g.abs() / max);
    let color = match ratio {
        None => MUTED,
        Some(r) if r > 0.8 => {
            // Over 80 % of the limit: blink.
            if (t * 3.0).fract() < 0.5 {
                BAD
            } else {
                BAD.gamma_multiply(0.4)
            }
        }
        Some(r) if r > 0.5 => WARN,
        Some(_) => GLOW,
    };
    let readout_h = fs * 3.0;
    let scale = Rect::from_min_max(
        pos2(r.left(), r.top() + fs * 2.4),
        pos2(r.right(), r.bottom() - readout_h - fs * 0.6),
    );
    let y = |v: f32| scale.bottom() - (v / max).clamp(0.0, 1.0) * scale.height();
    // Bands along the left edge.
    let bx = r.left() + 4.0;
    for (lo, hi, c) in [(0.0, 0.5, OK), (0.5, 0.8, WARN), (0.8, 1.0, BAD)] {
        p.rect_filled(
            Rect::from_min_max(pos2(bx, y(max * hi)), pos2(bx + 3.0, y(max * lo))),
            0.0,
            c.gamma_multiply(0.8),
        );
    }
    // Ticks every 1 G (2 G for big limits), labels every other tick.
    let step = if max > 12.0 { 2.0 } else { 1.0 };
    let mut v = 0.0;
    while v <= max + 0.01 {
        let yy = y(v);
        let major = ((v / step).round() as i32) % 2 == 0;
        let len = if major { 7.0 } else { 4.0 };
        p.line_segment(
            [pos2(bx + 5.0, yy), pos2(bx + 5.0 + len, yy)],
            Stroke::new(1.0, TEXT),
        );
        if major {
            p.text(
                pos2(r.right() - 3.0, yy),
                Align2::RIGHT_CENTER,
                format!("{v:.0}"),
                font(fs * 0.7),
                MUTED,
            );
        }
        v += step;
    }
    // Bar and pointer.
    if let Some(g) = g {
        let bar = Rect::from_min_max(pos2(bx + 14.0, y(g.abs())), pos2(bx + 20.0, y(0.0)));
        p.rect_filled(bar, 1.0, color);
        let py = y(g.abs());
        p.add(Shape::convex_polygon(
            vec![
                pos2(bx + 21.0, py),
                pos2(bx + 28.0, py - 4.5),
                pos2(bx + 28.0, py + 4.5),
            ],
            color,
            Stroke::NONE,
        ));
    }
    // Value and limit.
    let b = Rect::from_min_max(
        pos2(r.left() + 2.0, r.bottom() - readout_h),
        pos2(r.right() - 2.0, r.bottom() - 2.0),
    );
    p.rect_filled(b, 2.0, BG_DEEP);
    p.rect_stroke(b, 2.0, Stroke::new(1.5, color), StrokeKind::Inside);
    p.text(
        pos2(b.center().x, b.top() + fs * 1.05),
        Align2::CENTER_CENTER,
        g.map_or("—".into(), |g| format!("{g:.1}")),
        font(fs * 1.25),
        if ratio.is_some() { color } else { MUTED },
    );
    p.text(
        pos2(b.center().x, b.bottom() - fs * 0.6),
        Align2::CENTER_CENTER,
        format!("MAX {max:.0}"),
        font(fs * 0.62),
        MUTED,
    );
    title_band(p, r, "G", fs);
}

/// Ground centre: a compass rose turning with the heading, and the grade of the slope with the
/// vehicle drawn on it (our own simple silhouette). Grav-lev bikes also get the hover height.
fn ground_panel(
    p: &Painter,
    r: Rect,
    heading: Option<f32>,
    slope: Option<f32>,
    radar: Option<f32>,
    kind: VehicleKind,
    fs: f32,
) {
    p.rect_filled(r, 2.0, Color32::from_black_alpha(60));
    p.rect_stroke(r, 2.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let rose_h = r.height() * 0.62;
    let rad = ((r.width() - fs * 2.0).min(rose_h - fs * 3.0) / 2.0).max(10.0);
    let c = pos2(r.center().x, r.top() + fs * 2.2 + rad);
    p.circle_filled(c, rad, BG_DEEP);
    p.circle_stroke(c, rad, Stroke::new(1.0, LINE_STRONG));
    match heading {
        Some(h) => {
            let h = h.rem_euclid(360.0);
            let mut d = 0.0f32;
            while d < 360.0 {
                let a = (d - h).to_radians();
                let dir = vec2(a.sin(), -a.cos());
                let major = (d % 30.0) == 0.0;
                let len = if major {
                    fs * 0.9
                } else if (d % 10.0) == 0.0 {
                    fs * 0.55
                } else {
                    fs * 0.3
                };
                p.line_segment(
                    [c + dir * rad, c + dir * (rad - len)],
                    Stroke::new(1.2, TEXT),
                );
                if major {
                    let text = match d as i32 {
                        0 => "N".to_string(),
                        90 => "E".into(),
                        180 => "S".into(),
                        270 => "W".into(),
                        n => (n / 10).to_string(),
                    };
                    let col = if d == 0.0 { WARN } else { TEXT };
                    p.text(
                        c + dir * (rad - fs * 1.9),
                        Align2::CENTER_CENTER,
                        text,
                        font(fs * 1.0),
                        col,
                    );
                }
                d += 5.0;
            }
            p.text(
                c,
                Align2::CENTER_CENTER,
                format!("{:03.0}°", h.round() % 360.0),
                font(fs * 1.7),
                GLOW,
            );
            p.text(
                c + vec2(0.0, fs * 1.6),
                Align2::CENTER_CENTER,
                "HDG",
                font(fs * 0.75),
                MUTED,
            );
        }
        None => {
            p.text(c, Align2::CENTER_CENTER, "HDG —", font(fs * 1.2), MUTED);
        }
    }
    // Lubber mark above the rose.
    let top = c - vec2(0.0, rad);
    p.add(Shape::convex_polygon(
        vec![top, top + vec2(-6.0, -10.0), top + vec2(6.0, -10.0)],
        WARN,
        Stroke::NONE,
    ));

    // The slope: ground line and vehicle tilted by the grade.
    let sr = Rect::from_min_max(pos2(r.left(), r.top() + rose_h + fs), r.max);
    let ang = slope.unwrap_or(0.0).clamp(-35.0, 35.0);
    let a = -ang.to_radians(); // screen y grows downwards
    let sc = pos2(sr.center().x, sr.top() + sr.height() * 0.45);
    let len = (sr.width() * 0.42).min(sr.height() * 1.2);
    let along = vec2(a.cos(), a.sin());
    let up = vec2(along.y, -along.x);
    let col = if slope.is_some() { TEXT } else { MUTED };
    p.line_segment(
        [sc - along * len, sc + along * len],
        Stroke::new(2.0, WARN.gamma_multiply(0.8)),
    );
    let s = (len / 4.0).min(fs * 2.2);
    let at = |x: f32, y: f32| -> Pos2 { sc + along * (x * s) + up * (y * s) };
    match kind {
        VehicleKind::Boat => {
            p.add(Shape::closed_line(
                vec![at(-1.4, 0.55), at(1.6, 0.55), at(1.1, 0.0), at(-1.2, 0.0)],
                Stroke::new(1.6, col),
            ));
            p.add(Shape::closed_line(
                vec![at(-0.6, 0.55), at(0.4, 0.55), at(0.2, 1.0), at(-0.5, 1.0)],
                Stroke::new(1.4, col),
            ));
        }
        VehicleKind::Gravlev => {
            p.add(Shape::closed_line(
                vec![
                    at(-1.4, 0.5),
                    at(1.5, 0.5),
                    at(1.2, 0.85),
                    at(0.2, 0.95),
                    at(-1.3, 0.8),
                ],
                Stroke::new(1.6, col),
            ));
            for x in [-0.8, 0.0, 0.8] {
                p.line_segment([at(x, 0.42), at(x, 0.2)], Stroke::new(1.0, GLOW));
            }
        }
        _ => {
            p.add(Shape::closed_line(
                vec![
                    at(-1.5, 0.35),
                    at(1.5, 0.35),
                    at(1.5, 0.85),
                    at(0.7, 0.85),
                    at(0.4, 1.3),
                    at(-0.9, 1.3),
                    at(-1.5, 0.85),
                ],
                Stroke::new(1.6, col),
            ));
            for x in [-0.95, 0.95] {
                let wc = at(x, 0.3);
                p.circle_stroke(wc, s * 0.3, Stroke::new(1.6, col));
            }
        }
    }
    let grade = slope.map(grade_pct);
    let gcol = match grade {
        Some(g) if g.abs() > 40.0 => BAD,
        Some(g) if g.abs() > 20.0 => WARN,
        Some(_) => GLOW,
        None => MUTED,
    };
    p.text(
        pos2(sr.center().x, sr.bottom() - fs * 1.9),
        Align2::CENTER_CENTER,
        grade.map_or("GRADE —".into(), |g| format!("GRADE {g:+.0} %")),
        font(fs * 1.25),
        gcol,
    );
    p.text(
        pos2(sr.center().x, sr.bottom() - fs * 0.7),
        Align2::CENTER_CENTER,
        slope.map_or(String::new(), |s| format!("{s:+.1}°")),
        font(fs * 0.8),
        MUTED,
    );
    if kind == VehicleKind::Gravlev
        && let Some(h) = radar
    {
        p.text(
            pos2(r.right() - 6.0, sr.top()),
            Align2::RIGHT_TOP,
            format!("HOVER {h:.1} m"),
            font(fs * 0.85),
            OK,
        );
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Speed,
    Altitude,
}

/// A moving tape: the value stays in the middle, in a readout box pointing at the attitude.
#[allow(clippy::too_many_arguments)]
fn tape(
    p: &Painter,
    r: Rect,
    value: Option<f32>,
    side: Side,
    fs: f32,
    ground: Option<f32>,
    title: &str,
    min_step: f32,
) {
    p.rect_filled(r, 2.0, Color32::from_black_alpha(90));
    p.rect_stroke(r, 2.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let Some(v) = value else {
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            "—",
            font(fs * 1.6),
            MUTED,
        );
        title_band(p, r, title, fs);
        return;
    };
    let clip = p.with_clip_rect(r);
    let step = nice_step(v, min_step);
    // The scale is centred under the title band.
    let ppu = (r.height() - fs * 1.5) / (7.0 * step);
    let y = |u: f32| r.center().y - (u - v) * ppu;
    let label = |u: f32| {
        if u.abs() >= 100_000.0 {
            fmt_dist(u)
        } else {
            format!("{u:.0}")
        }
    };

    // The ground: an amber band with a red edge below the terrain height.
    if let Some(g) = ground {
        let gy = y(g).clamp(r.top(), r.bottom());
        if gy < r.bottom() {
            let band = Rect::from_min_max(pos2(r.left(), gy), r.max);
            clip.rect_filled(band, 0.0, WARN.gamma_multiply(0.28));
            let mut x = band.left() - band.height();
            while x < band.right() {
                clip.line_segment(
                    [pos2(x, band.bottom()), pos2(x + band.height(), band.top())],
                    Stroke::new(1.0, WARN.gamma_multiply(0.35)),
                );
                x += 8.0;
            }
            clip.line_segment(
                [pos2(r.left(), gy), pos2(r.right(), gy)],
                Stroke::new(2.0, BAD),
            );
        }
    }

    let half = step / 2.0;
    let mut u = ((v - 3.8 * step) / half).floor() * half;
    while u <= v + 3.8 * step {
        if side == Side::Speed && u < 0.0 {
            u += half;
            continue;
        }
        let yy = y(u);
        let major = (u / step).round() * step == u;
        let len = if major {
            r.width() * 0.22
        } else {
            r.width() * 0.11
        };
        let (x0, x1) = match side {
            Side::Speed => (r.right() - len, r.right()),
            Side::Altitude => (r.left(), r.left() + len),
        };
        clip.line_segment([pos2(x0, yy), pos2(x1, yy)], Stroke::new(1.2, TEXT));
        if major {
            let (pos, align) = match side {
                Side::Speed => (pos2(x0 - 4.0, yy), Align2::RIGHT_CENTER),
                Side::Altitude => (pos2(x1 + 4.0, yy), Align2::LEFT_CENTER),
            };
            clip.text(pos, align, label(u), font(fs * 0.95), TEXT);
        }
        u += half;
    }

    // Readout box with a pointer towards the attitude.
    let bh = fs * 2.3;
    let c = r.center().y;
    let (l, rr) = (r.left() + 2.0, r.right() - 2.0);
    let k = fs * 0.7;
    let pts = match side {
        Side::Speed => vec![
            pos2(l, c - bh / 2.0),
            pos2(rr - k, c - bh / 2.0),
            pos2(rr - k, c - k * 0.7),
            pos2(rr, c),
            pos2(rr - k, c + k * 0.7),
            pos2(rr - k, c + bh / 2.0),
            pos2(l, c + bh / 2.0),
        ],
        Side::Altitude => vec![
            pos2(rr, c - bh / 2.0),
            pos2(l + k, c - bh / 2.0),
            pos2(l + k, c - k * 0.7),
            pos2(l, c),
            pos2(l + k, c + k * 0.7),
            pos2(l + k, c + bh / 2.0),
            pos2(rr, c + bh / 2.0),
        ],
    };
    p.add(Shape::convex_polygon(pts.clone(), BG_DEEP, Stroke::NONE));
    p.add(Shape::closed_line(pts, Stroke::new(1.5, GLOW)));
    let tx = match side {
        Side::Speed => (l + rr - k) / 2.0,
        Side::Altitude => (l + k + rr) / 2.0,
    };
    p.text(
        pos2(tx, c),
        Align2::CENTER_CENTER,
        label(v),
        font(fs * 1.35),
        TEXT,
    );
    title_band(p, r, title, fs);
}

/// The name of a scale in a band over its top, so that moving labels pass under it.
fn title_band(p: &Painter, r: Rect, title: &str, fs: f32) {
    let band = Rect::from_min_size(r.min, vec2(r.width(), fs * 1.5));
    p.rect_filled(band, 2.0, BG_DEEP);
    p.line_segment(
        [band.left_bottom(), band.right_bottom()],
        Stroke::new(1.0, LINE),
    );
    p.text(
        band.center(),
        Align2::CENTER_CENTER,
        title,
        font(fs * 0.75),
        MUTED,
    );
}

/// Vertical speed: a needle from a pivot right of the scale, values at the ends.
fn vertical_speed(p: &Painter, r: Rect, vs: Option<f32>, radar: Option<f32>, fs: f32) {
    p.rect_filled(r, 2.0, Color32::from_black_alpha(90));
    let c = r.center().y;
    // Room for the title band above and the values at both ends.
    let half = (r.height() / 2.0 - fs * 3.4).max(10.0);
    for m in [5.0f32, 10.0, 20.0, 50.0] {
        for s in [1.0f32, -1.0] {
            let y = c - vsi_pos(m * s) * half;
            p.line_segment(
                [pos2(r.left() + 2.0, y), pos2(r.left() + 8.0, y)],
                Stroke::new(1.0, TEXT),
            );
            p.text(
                pos2(r.left() + 10.0, y),
                Align2::LEFT_CENTER,
                format!("{m:.0}"),
                font(fs * 0.7),
                MUTED,
            );
        }
    }
    p.line_segment(
        [pos2(r.left(), c), pos2(r.left() + 12.0, c)],
        Stroke::new(2.0, TEXT),
    );
    title_band(p, r, "V/S", fs);
    let Some(v) = vs else {
        return;
    };
    // Sinking fast close to the ground: red.
    let sink = v < -10.0 && radar.is_some_and(|r| r < 300.0);
    let color = if sink { BAD } else { GLOW };
    let tip = pos2(r.left() + 3.0, c - vsi_pos(v) * half);
    let pivot = pos2(r.right() + r.width() * 1.5, c);
    let clip = p.with_clip_rect(r);
    let dir = (tip - pivot).normalized();
    let from = tip - dir * (r.width() * 0.9);
    clip.line_segment([from, tip], Stroke::new(3.0, color));
    if v.abs() >= 0.5 {
        let y = if v > 0.0 {
            r.top() + fs * 2.4
        } else {
            r.bottom() - fs
        };
        p.text(
            pos2(r.center().x, y),
            Align2::CENTER_CENTER,
            format!("{v:+.0}"),
            font(fs * 0.9),
            color,
        );
    }
}

/// Attitude: sky over ground split by the horizon at the flight path angle, pitch ladder,
/// aircraft symbol, radar altitude when close to the ground.
fn attitude(p: &Painter, r: Rect, pitch: Option<f32>, radar: Option<f32>, fs: f32, landed: bool) {
    let clip = p.with_clip_rect(r);
    let sky = ACCENT.gamma_multiply(0.42);
    let earth = WARN.gamma_multiply(0.30);
    let c = r.center();
    let ppd = r.height() / 50.0;
    match pitch {
        Some(pitch) => {
            let hy = (c.y + pitch * ppd).clamp(r.top(), r.bottom());
            clip.rect_filled(Rect::from_min_max(r.min, pos2(r.right(), hy)), 0.0, sky);
            clip.rect_filled(Rect::from_min_max(pos2(r.left(), hy), r.max), 0.0, earth);
            clip.line_segment(
                [pos2(r.left(), hy), pos2(r.right(), hy)],
                Stroke::new(2.0, TEXT),
            );
            // Ladder, kept to the middle of the display.
            let inner = Rect::from_center_size(c, vec2(r.width() * 0.6, r.height() * 0.8));
            let ladder = p.with_clip_rect(inner);
            let horizon = c.y + pitch * ppd;
            let mut d = -90.0f32;
            while d <= 90.0 {
                if d != 0.0 {
                    let y = horizon - d * ppd;
                    if y > inner.top() - 10.0 && y < inner.bottom() + 10.0 {
                        let ten = (d % 10.0) == 0.0;
                        let half = if ten {
                            r.width() * 0.11
                        } else if (d % 5.0) == 0.0 {
                            r.width() * 0.06
                        } else {
                            r.width() * 0.03
                        };
                        ladder.line_segment(
                            [pos2(c.x - half, y), pos2(c.x + half, y)],
                            Stroke::new(1.4, TEXT),
                        );
                        // Numbers only where they fit whole (the lines may run under the edge).
                        if ten && y > inner.top() + fs * 0.7 && y < inner.bottom() - fs * 0.7 {
                            for (x, a) in [
                                (c.x - half - 4.0, Align2::RIGHT_CENTER),
                                (c.x + half + 4.0, Align2::LEFT_CENTER),
                            ] {
                                ladder.text(
                                    pos2(x, y),
                                    a,
                                    format!("{:.0}", d.abs()),
                                    font(fs * 0.85),
                                    TEXT,
                                );
                            }
                        }
                    }
                }
                d += 2.5;
            }
            p.text(
                pos2(r.left() + 6.0, r.bottom() - 6.0),
                Align2::LEFT_BOTTOM,
                format!("FPA {pitch:+.1}°"),
                font(fs * 0.8),
                TEXT,
            );
        }
        None => {
            clip.rect_filled(r, 0.0, sky.gamma_multiply(0.5));
            let label = if landed { "LANDED" } else { "NO HORIZON" };
            let pos = pos2(c.x, r.top() + r.height() * 0.3);
            let g = p.layout_no_wrap(label.into(), font(fs * 1.1), WARN);
            let b = Rect::from_center_size(pos, g.size() + vec2(12.0, 6.0));
            p.rect_filled(b, 2.0, BG_DEEP);
            p.rect_stroke(b, 2.0, Stroke::new(1.0, WARN), StrokeKind::Inside);
            p.galley(b.center() - g.size() / 2.0, g, WARN);
        }
    }
    p.rect_stroke(r, 2.0, Stroke::new(1.0, LINE), StrokeKind::Inside);

    // Aircraft symbol: amber wings with a dark outline, center square.
    let wing = r.width() * 0.2;
    let gap = r.width() * 0.09;
    let drop = fs * 1.1;
    for s in [-1.0f32, 1.0] {
        let pts = vec![
            pos2(c.x + s * (gap + wing), c.y),
            pos2(c.x + s * gap, c.y),
            pos2(c.x + s * gap, c.y + drop),
        ];
        p.add(Shape::line(pts.clone(), Stroke::new(6.0, Color32::BLACK)));
        p.add(Shape::line(pts, Stroke::new(3.5, WARN)));
    }
    let sq = Rect::from_center_size(c, vec2(7.0, 7.0));
    p.rect_filled(sq.expand(1.5), 0.0, Color32::BLACK);
    p.rect_filled(sq, 0.0, WARN);

    // Radar altitude below 750 m: green, amber below 30 m.
    if let Some(ra) = radar.filter(|a| *a < 750.0) {
        let color = if ra < 30.0 { WARN } else { OK };
        p.text(
            pos2(c.x, r.bottom() - fs * 1.6),
            Align2::CENTER_CENTER,
            format!("{ra:.0}"),
            font(fs * 1.6),
            color,
        );
    }
}

/// Heading tape: ±35°, labels every 10° (N, E, S, W at the cardinal points).
fn heading(p: &Painter, r: Rect, hdg: Option<f32>, fs: f32) {
    p.rect_filled(r, 2.0, Color32::from_black_alpha(90));
    p.rect_stroke(r, 2.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let Some(h) = hdg else {
        p.text(r.center(), Align2::CENTER_CENTER, "HDG —", font(fs), MUTED);
        return;
    };
    let h = h.rem_euclid(360.0);
    let clip = p.with_clip_rect(r);
    let ppd = r.width() / 70.0;
    let base = r.top() + fs * 1.4;
    let mut d = ((h - 40.0) / 5.0).floor() * 5.0;
    while d <= h + 40.0 {
        let x = r.center().x + (d - h) * ppd;
        let ten = (d.rem_euclid(10.0)).abs() < 0.01;
        let len = if ten { fs * 0.8 } else { fs * 0.45 };
        clip.line_segment([pos2(x, base), pos2(x, base + len)], Stroke::new(1.2, TEXT));
        if ten {
            let deg = d.rem_euclid(360.0).round() as i32 % 360;
            let text = match deg {
                0 => "N".to_string(),
                90 => "E".into(),
                180 => "S".into(),
                270 => "W".into(),
                _ => format!("{deg:03}"),
            };
            clip.text(
                pos2(x, base + len + 2.0),
                Align2::CENTER_TOP,
                text,
                font(fs * 0.9),
                TEXT,
            );
        }
        d += 5.0;
    }
    // Lubber line and readout.
    let c = r.center().x;
    let lub = [pos2(c, r.top()), pos2(c, base + fs * 0.9)];
    p.line_segment(lub, Stroke::new(3.0, WARN));
    let g = p.layout_no_wrap(
        format!("{:03.0}°", h.round() % 360.0),
        font(fs * 1.05),
        GLOW,
    );
    let b = Rect::from_center_size(
        pos2(c, r.top() + g.size().y / 2.0 + 1.0),
        g.size() + vec2(10.0, 2.0),
    );
    let b = b.translate(vec2(b.width() / 2.0 + 6.0, 0.0));
    p.rect_filled(b, 2.0, BG_DEEP);
    p.rect_stroke(b, 2.0, Stroke::new(1.0, GLOW), StrokeKind::Inside);
    p.galley(b.center() - g.size() / 2.0, g, GLOW);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_angle() {
        assert_eq!(path_angle_deg(0.0, 0.0), 0.0);
        assert_eq!(path_angle_deg(100.0, 0.0), 0.0);
        assert!((path_angle_deg(100.0, 50.0) - 30.0).abs() < 0.01);
        assert!((path_angle_deg(100.0, -100.0) + 90.0).abs() < 0.01);
        // Vertical speed above the total speed (separate samples): clamped.
        assert!((path_angle_deg(10.0, 20.0) - 90.0).abs() < 0.01);
        assert_eq!(path_angle_deg(f32::NAN, 1.0), 0.0);
    }

    #[test]
    fn steps() {
        assert_eq!(nice_step(0.0, 10.0), 10.0);
        assert_eq!(nice_step(200.0, 10.0), 20.0);
        assert_eq!(nice_step(1000.0, 10.0), 100.0);
        assert_eq!(nice_step(2000.0, 20.0), 200.0);
        assert_eq!(nice_step(5000.0, 20.0), 500.0);
    }

    #[test]
    fn ground_kinds() {
        assert!(is_ground(VehicleKind::Ground));
        assert!(is_ground(VehicleKind::Gravlev));
        assert!(is_ground(VehicleKind::Boat));
        assert!(!is_ground(VehicleKind::Spaceship));
        assert!(!is_ground(VehicleKind::Unknown));
    }

    #[test]
    fn grade() {
        assert_eq!(grade_pct(0.0), 0.0);
        assert!((grade_pct(45.0) - 100.0).abs() < 0.01);
        assert!((grade_pct(-5.0) + 8.75).abs() < 0.01);
        assert_eq!(grade_pct(90.0), 999.0);
    }

    #[test]
    fn vsi_scale() {
        assert_eq!(vsi_pos(0.0), 0.0);
        assert!((vsi_pos(50.0) - 1.0).abs() < 1e-6);
        assert!((vsi_pos(-50.0) + 1.0).abs() < 1e-6);
        assert_eq!(vsi_pos(500.0), vsi_pos(50.0));
        assert!(vsi_pos(5.0) > 0.3 && vsi_pos(5.0) < vsi_pos(10.0));
    }
}
