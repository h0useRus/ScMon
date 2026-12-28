//! The primary flight display, shown on the FLT page of the MFD, laid out like an airliner glass
//! cockpit: mode strip (IFCS assists) on top, then from the left the G gauge, the speed tape with
//! its trend arrow, the attitude, the altitude tape with the ground and the vertical speed scale;
//! the heading tape below.
//!
//! The telemetry has no pitch or roll. In space the ball turns by the pilot's stick when ScMon
//! sends it (its `joystick` option). The horizon follows the flight path angle (the climb or
//! descent against the horizontal speed) and stays wings level; it is labeled FPA. A missing value
//! holds the last horizon 3 s, then a level one (FPA —). Without any flight data the page shows
//! the player's seat (role, vehicle, seat) instead.
//!
//! Ground vehicles, grav-lev bikes and boats get a drive display instead: G, speed in km/h, a
//! compass rose with the grade of the slope, and the elevation.
//!
//! While the quantum drive aligns or travels, the quantum display (crate::qtd) takes the page.

use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2,
};
use sc_ui::{Skinned as _, col};
use scmon_model::{
    Assist, Assists, Boost, Controls, CrewRole, Flight, HeadingMarker, Quantum, Shields,
    VehicleKind,
};

use crate::messages::{Message, Shown};

use crate::flight::fmt_dist;

/// What the display shows; every part copes with missing data.
pub struct PfdData<'a> {
    pub flight: Option<&'a Flight>,
    pub assists: Option<&'a Assists>,
    pub landed: Option<bool>,
    pub kind: VehicleKind,
    /// Aligning or traveling: the quantum display replaces the flight display (crate::qtd).
    pub quantum: Option<&'a Quantum>,
    pub quantum_fuel: Option<f32>,
    /// Hydrogen (flight) fuel 0..1, in the mode row outside quantum travel.
    pub hydrogen_fuel: Option<f32>,
    /// The player is in the QT operator mode (the quantum UI shows over the flight display).
    pub qt_mode: bool,
    /// The heading marker set through ScMon's API (purple diamond on the heading tape).
    pub marker: Option<&'a HeadingMarker>,
    /// The terrain message in force.
    pub terrain: Option<Message>,
    /// The operator mode's short name (QT, FLT, GUN...), the first cell of the mode row.
    pub op_mode: Option<&'static str>,
    /// In space: boost reserve and shields.
    pub boost: Option<&'a Boost>,
    pub shields: Option<&'a Shields>,
    /// Power plant and engines on; landed with them off is standby.
    pub engines: Option<bool>,
    /// Where the player sits: shown instead of the display while the game sends no flight data
    /// (a gunner or passenger seat, flight systems not reporting).
    pub seat: Seat<'a>,
}

/// The player's seat, for the seat screen.
#[derive(Default)]
pub struct Seat<'a> {
    pub vehicle: Option<&'a str>,
    pub role: CrewRole,
    pub name: Option<&'a str>,
}

pub(crate) fn mode_box_size(p: &Painter, label: &str, fs: f32) -> egui::Vec2 {
    let g = p.layout_no_wrap(label.to_string(), font(fs), sc_ui::col::mode());
    g.size() + vec2(fs * 0.8, fs * 0.3)
}

/// The operator mode boxed in cyan, its top left corner at `at`, like a cockpit MFD's mode.
/// Returns the box.
pub fn mode_box(p: &Painter, at: egui::Pos2, label: &str, fs: f32) -> Rect {
    let g = p.layout_no_wrap(label.to_string(), font(fs), sc_ui::col::mode());
    let b = Rect::from_min_size(at, mode_box_size(p, label, fs));
    p.skin_fill(b, 2.0, col::deep());
    p.skin_frame(
        b,
        2.0,
        Stroke::new(1.5, sc_ui::col::mode()),
        egui::StrokeKind::Inside,
    );
    p.galley(b.center() - g.size() / 2.0, g, sc_ui::col::mode());
    b
}

/// The horizon's sky and ground in the skin's tones.
fn sky() -> Color32 {
    sc_ui::skin::current().sky_fill()
}

fn earth() -> Color32 {
    sc_ui::skin::current().earth_fill()
}

/// The mode row's background.
pub(crate) const ROW_FILL: Color32 = Color32::from_black_alpha(80);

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

    let mut fma = Rect::from_min_size(rect.min, vec2(rect.width(), fs * 2.0));
    // The mode row's background; the operator mode is its first cell (cyan), the strip's cells
    // (flight or quantum) after it.
    p.skin_fill(fma, 4.0, ROW_FILL);
    if let Some(m) = d.op_mode {
        let cell = Rect::from_min_size(fma.min, vec2(fma.width() / 6.0, fma.height()));
        // Boxed in cyan, centred in its cell: always in the same place.
        mode_box(&p, cell.center() - mode_box_size(&p, m, fs) / 2.0, m, fs);
        p.line_segment(
            [
                pos2(cell.right(), cell.top() + 4.0),
                pos2(cell.right(), cell.bottom() - 4.0),
            ],
            Stroke::new(1.0, col::line()),
        );
        fma.min.x = cell.right();
    }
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

    let ctx = ui.ctx().clone();
    // The telemetry comes 20 times a second; the readouts glide between frames.
    let speed = f
        .map(|f| f.speed_mps)
        .filter(|s| s.is_finite())
        .map(|v| smooth(&ctx, "spd", v, false));
    let heading_deg = f
        .map(|f| f.heading_deg)
        .filter(|h| h.is_finite())
        .map(|v| smooth(&ctx, "hdg", v, true));
    let hdg = Rect::from_min_max(
        pos2(centre.left(), rect.bottom() - hdg_h),
        pos2(centre.right(), rect.bottom()),
    );
    // Right of the heading tape: the fuel readout.
    let fuel_r = Rect::from_min_max(
        pos2(hdg.right(), hdg.top()),
        pos2(rect.right(), hdg.bottom()),
    );
    // The quantum display fades in over the flight display (and out after the jump).
    let q_live = d
        .quantum
        .filter(|q| !ground_view && crate::qtd::active(Some(q)));
    crate::qtd::forget_if_unseen(&ctx, q_live, t);
    let q_shown = crate::qtd::remember(&ctx, q_live);
    // An interrupted jump stays on screen a few seconds after the drive drops out.
    let watch = crate::qtd::watch(&ctx, q_live, speed, t);
    let hold = watch.holding(t);
    let interrupted = watch.interrupted() && (hold || q_live.is_some());
    let fade = ctx.animate_bool_with_time(
        egui::Id::unique("sccopilot-pfd-qtd-fade"),
        q_live.is_some() || hold,
        0.6,
    );
    let q_full = q_live.cloned().or_else(|| q_shown.clone().filter(|_| hold));
    if fade >= 1.0
        && let Some(q) = q_full.as_ref()
    {
        crate::qtd::draw(ui, &p, fma, mid, centre, q, interrupted, speed, fs, t);
        heading(&p, hdg, heading_deg, d.marker, fs);
        fuel_readout(&p, fuel_r, d, fs);
        return;
    }
    if q_live.is_none() {
        crate::qtd::reset(&ctx);
    }
    let overlay = |ui: &egui::Ui, p: &Painter| {
        if fade > 0.0
            && let Some(q) = q_shown.as_ref()
        {
            let mut qp = p.clone();
            qp.multiply_opacity(fade);
            qp.rect_filled(fma.union(mid), 0.0, col::deep());
            qp.rect_filled(fma, 0.0, ROW_FILL);
            crate::qtd::draw(ui, &qp, fma, mid, centre, q, interrupted, speed, fs, t);
        }
    };

    mode_strip(&p, fma, d, fs);

    // No flight data at all: where the player sits, instead of empty tapes.
    if f.is_none() {
        let body = Rect::from_min_max(pos2(rect.left(), fma.bottom()), rect.max);
        seat_screen(&p, body, d, fs);
        overlay(ui, &p);
        return;
    }

    let altitude = f
        .and_then(|f| f.altitude_m)
        .filter(|a| a.is_finite())
        .map(|v| smooth(&ctx, "alt", v, false));
    // In space (no altitude, flying): the nav ball with readouts round it instead of the tapes.
    let space = !ground_view && f.is_some() && altitude.is_none() && d.landed != Some(true);
    if space {
        // The climb or descent (against the nearest body, when the game gives one) tilts the
        // ball; level without it.
        let vs = f
            .map(|f| f.vertical_speed_mps)
            .filter(|v| v.is_finite())
            .map(|v| smooth(&ctx, "vs", v, false));
        let pitch = speed.zip(vs).map_or(0.0, |(s, v)| path_angle_deg(s, v));
        let level = Attitude::level(heading_deg.unwrap_or(0.0), pitch.clamp(-89.0, 89.0));
        // Without engines the ship does not follow the stick.
        let ball = match f.and_then(|f| f.controls) {
            Some(_) if d.engines == Some(false) => {
                (stick_attitude(&ctx, &Controls::default(), level, t), true)
            }
            Some(c) => (stick_attitude(&ctx, &c, level, t), true),
            None => (level, false),
        };
        navball(&p, mid, d, speed, heading_deg, ball, fs);
        if let Some(q) = d
            .quantum
            .filter(|q| crate::qtd::spooling(Some(q), d.qt_mode))
        {
            let rad = (mid.height() * 0.5 - fs * 0.9).min(mid.width() * 0.5 - fs);
            let ball = Rect::from_center_size(mid.center(), vec2(rad * 2.0, rad * 2.0));
            crate::qtd::spool_rings(&p, mid, ball, q, false, true, fs, t);
        }
        heading(&p, hdg, heading_deg, d.marker, fs);
        fuel_readout(&p, fuel_r, d, fs);
        overlay(ui, &p);
        return;
    }
    g_gauge(&p, g_r, f, fs, t);

    // Speed tape (km/h on the ground) and trend arrow.
    let acc = speed.map_or(0.0, |s| speed_trend(ui.ctx(), t, s));
    let (unit, title) = if ground_view {
        (3.6, "SPD km/h")
    } else {
        (1.0, "SPD m/s")
    };
    let shown = speed.map(|s| s * unit);
    tape(&p, spd, shown, Side::Speed, fs, None, title, 10.0);
    // The speed limiter on: SPD boxed in cyan under the speed tape (the game may send it active
    // without enabled).
    if d.assists
        .and_then(|a| a.speed_limiter)
        .is_some_and(|x| x.active)
    {
        let size = mode_box_size(&p, "SPD", fs);
        let y = if ground_view {
            spd.bottom() - size.y - 4.0
        } else {
            hdg.center().y - size.y / 2.0
        };
        mode_box(&p, pos2(spd.center().x - size.x / 2.0, y), "SPD", fs);
    }
    if let Some(s) = shown {
        let step = nice_step(s, 10.0);
        let ppu = (spd.height() - fs * 1.5) / (7.0 * step);
        let dy = (acc * unit * 10.0 * ppu).clamp(-spd.height() * 0.4, spd.height() * 0.4);
        if dy.abs() > 6.0 {
            let x = spd.right() - 4.0;
            let (a, b) = (pos2(x, spd.center().y), pos2(x, spd.center().y - dy));
            p.line_segment([a, b], Stroke::new(2.0, col::glow()));
            let dir = if dy > 0.0 { 1.0 } else { -1.0 };
            p.add(Shape::convex_polygon(
                vec![b, b + vec2(-4.0, 7.0 * dir), b + vec2(4.0, 7.0 * dir)],
                col::glow(),
                Stroke::NONE,
            ));
        }
    }

    // Altitude tape with the ground under it (elevation on the ground).
    let radar = f
        .and_then(|f| f.radar_altitude_m)
        .filter(|a| a.is_finite() && *a >= 0.0)
        .map(|v| smooth(&ctx, "radar", v, false));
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

    let vs = f
        .map(|f| f.vertical_speed_mps)
        .filter(|v| v.is_finite())
        .map(|v| smooth(&ctx, "vs", v, false));
    if ground_view {
        let slope = speed.zip(vs).map(|(s, v)| path_angle_deg(s, v));
        ground_panel(&p, centre, heading_deg, slope, radar, d.kind, fs);
        return;
    }
    vertical_speed(&p, vsi, vs, radar, fs);
    let raw = match (speed, vs, altitude) {
        (Some(s), Some(v), Some(_)) => Some(path_angle_deg(s, v)),
        _ => None,
    };
    // Landed without a flight path: LANDED, or STANDBY with the engines off. Flying, a missing
    // value keeps the last horizon a moment, then a level one with the angle unknown.
    let landed = d.landed == Some(true);
    let (pitch, known) = if landed && raw.is_none() {
        (None, true)
    } else {
        held_pitch(&ctx, raw, t)
    };
    let label = if d.engines == Some(false) {
        "STANDBY"
    } else {
        "LANDED"
    };
    attitude(&p, centre, pitch, known, radar, fs, label);
    if let Some(q) = d
        .quantum
        .filter(|q| crate::qtd::spooling(Some(q), d.qt_mode))
    {
        crate::qtd::spool_rings(&p, mid, centre, q, d.landed == Some(true), false, fs, t);
    }
    if let Some(c) = d.terrain {
        terrain_box(&p, centre, c, fs);
    }
    heading(&p, hdg, heading_deg, d.marker, fs);
    fuel_readout(&p, fuel_r, d, fs);
    overlay(ui, &p);
}

/// A readout eased toward the latest telemetry value (time constant 60 ms), kept in egui's
/// memory per `key`. `wrap`: degrees, eased the short way round. Jumps (a new vehicle, a
/// teleport) are taken at once.
fn smooth(ctx: &egui::Context, key: &str, target: f32, wrap: bool) -> f32 {
    let id = egui::Id::unique(("sccopilot-pfd-smooth", key));
    let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
    let prev = ctx.data(|d| d.get_temp::<f32>(id));
    let next = match prev {
        Some(v) if v.is_finite() => {
            let mut diff = target - v;
            if wrap {
                diff = (diff + 540.0).rem_euclid(360.0) - 180.0;
            }
            if diff.abs() > target.abs().max(100.0) * 2.0 && !wrap {
                target
            } else {
                let k = 1.0 - (-dt / 0.06).exp();
                let v = v + diff * k;
                if wrap { v.rem_euclid(360.0) } else { v }
            }
        }
        _ => target,
    };
    ctx.data_mut(|d| d.insert_temp(id, next));
    next
}

/// The ground proximity warning in the lower half of the attitude: red PULL UP, amber caution.
fn terrain_box(p: &Painter, r: Rect, m: Message, fs: f32) {
    let color = message_color(m);
    let size = fs * 1.6;
    let galley = p.layout_no_wrap(m.label().to_string(), font(size), color);
    let at = pos2(r.center().x, r.top() + r.height() * 0.72);
    let b = Rect::from_center_size(at, galley.size() + vec2(size * 0.9, size * 0.45));
    p.skin_fill(b, 3.0, col::deep());
    p.skin_frame(b, 3.0, Stroke::new(2.0, color), StrokeKind::Inside);
    p.galley(b.center() - galley.size() / 2.0, galley, color);
}

/// Mode strip. Flight: coupling, ESP, G-safe, cruise / speed limiter, landed. Ground: the kind
/// of vehicle and the assists it has. Green active, gray off.
/// The mode row's cells in `r` (`pfd` draws the row's background).
fn mode_strip(p: &Painter, r: Rect, d: &PfdData, fs: f32) {
    let a = d.assists;
    // The game may send an assist active without enabled (the speed limiter does): active means
    // the vehicle has it.
    let on = |x: Option<Assist>| x.filter(|x| x.enabled || x.active).map(|x| x.active);
    let flag = |x: Option<Assist>, name: &'static str| match on(x) {
        Some(true) => (name, col::ok()),
        _ => (name, col::line_strong()),
    };
    let mut cells: Vec<(&str, Color32)> = Vec::new();
    if is_ground(d.kind) {
        cells.push((
            match d.kind {
                VehicleKind::Gravlev => "GRAV-LEV",
                VehicleKind::Boat => "BOAT",
                _ => "GROUND",
            },
            col::accent(),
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
            Some(true) => cells.push(("COUPLED", col::ok())),
            Some(false) => cells.push(("DECOUPLED", col::warn())),
            None => cells.push(("—", col::muted())),
        }
        cells.push(flag(a.and_then(|a| a.esp), "ESP"));
        cells.push(flag(a.and_then(|a| a.g_safe), "G-SAFE"));
        if a.and_then(|a| on(a.cruise)) == Some(true) {
            cells.push(("CRUISE", col::accent()));
        } else {
            cells.push(flag(a.and_then(|a| a.speed_limiter), "SPD LIM"));
        }
        cells.push(match d.landed {
            Some(true) => ("LANDED", col::accent()),
            Some(false) => ("AIRBORNE", col::ok()),
            None => ("—", col::muted()),
        });
    }
    let cw = r.width() / cells.len() as f32;
    for (i, (text, c)) in cells.iter().enumerate() {
        let x = r.left() + cw * i as f32;
        if i > 0 {
            p.line_segment(
                [pos2(x, r.top() + 4.0), pos2(x, r.bottom() - 4.0)],
                Stroke::new(1.0, col::line()),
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

/// Both fuels in small text right of the heading tape, always: hydrogen above, quantum below.
fn fuel_readout(p: &Painter, r: Rect, d: &PfdData, fs: f32) {
    if r.width() < fs * 3.0 {
        return;
    }
    let line = |label: &str, v: Option<f32>| match v.filter(|f| f.is_finite()) {
        Some(f) => (format!("{label} {:.0} %", f * 100.0), fuel_color(f)),
        None => (format!("{label} —"), col::muted()),
    };
    // The icons of the power page: a fuel pump for hydrogen, the atom for the quantum drive.
    let rows = [
        line(sc_ui::icon::GAS_PUMP, d.hydrogen_fuel),
        line(sc_ui::icon::ATOM, d.quantum_fuel),
    ];
    let size = fs + 1.0;
    let x = r.left() + fs * 0.6;
    for (i, (text, c)) in rows.into_iter().enumerate() {
        let y = r.center().y + (i as f32 - 0.5) * size * 1.3;
        p.text(pos2(x, y), Align2::LEFT_CENTER, text, font(size), c);
    }
}

/// Amber for a caution, red for a warning.
pub fn message_color(m: Message) -> Color32 {
    if m.is_caution() {
        col::warn()
    } else {
        col::bad()
    }
}

/// The warning area of a display: a bold border around `display` (red, or amber when there are
/// only cautions) and the warnings in boxes in the top half of `area` (one under another; flashing ones blink). Empty: nothing.
pub fn warning_area(p: &Painter, display: Rect, area: Rect, warnings: &[Shown], fs: f32, t: f64) {
    if warnings.is_empty() {
        return;
    }
    let worst = warnings.iter().find(|w| !w.message.is_caution());
    p.skin_frame(
        display,
        4.0,
        Stroke::new(3.0, message_color(worst.unwrap_or(&warnings[0]).message)),
        StrokeKind::Outside,
    );
    let blink_off = (t * 2.5).fract() > 0.6;
    let size = fs * 1.4;
    let mut y = area.top() + area.height() * 0.22;
    for w in warnings {
        let c = message_color(w.message);
        let g = p.layout_no_wrap(w.message.label().to_string(), font(size), c);
        let b = Rect::from_center_size(pos2(area.center().x, y), g.size() + vec2(size, size * 0.5));
        if !(w.flashing && blink_off) {
            p.skin_fill(b, 3.0, Color32::from_black_alpha(200));
            p.skin_frame(b, 3.0, Stroke::new(2.0, c), StrokeKind::Inside);
            p.galley(b.center() - g.size() / 2.0, g, c);
        }
        y += b.height() + size * 0.4;
    }
}

/// A fuel level's colour: red below 10 %, amber below 25 %, else green.
pub fn fuel_color(f: f32) -> Color32 {
    if f < 0.1 {
        col::bad()
    } else if f < 0.25 {
        col::warn()
    } else {
        col::ok()
    }
}

/// The end of the G scale and whether it is the ship's own limit. The game sends absurd limits for
/// some ships (628.8 G for the Drake Golem OX): these, like none, get a common scale.
fn g_scale(limit: Option<f32>) -> (f32, bool) {
    const BELIEVABLE: std::ops::RangeInclusive<f32> = 1.0..=30.0;
    match limit {
        Some(m) if BELIEVABLE.contains(&m) => (m, true),
        _ => (9.0, false),
    }
}

/// G gauge: a vertical scale from 0 to the ship's limit with green, amber (half the limit) and
/// red (80 %) bands, a bar up to the current load and its value at the bottom.
fn g_gauge(p: &Painter, r: Rect, f: Option<&Flight>, fs: f32, t: f64) {
    p.skin_fill(r, 2.0, Color32::from_black_alpha(90));
    p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let g = f.and_then(|f| f.g_load).filter(|g| g.is_finite());
    let (max, own_limit) = g_scale(f.and_then(|f| f.g_load_max));
    let ratio = g.map(|g| g.abs() / max);
    let color = match ratio {
        None => col::muted(),
        Some(r) if r > 0.8 => {
            // Over 80 % of the limit: blink.
            if (t * 3.0).fract() < 0.5 {
                col::bad()
            } else {
                col::bad().gamma_multiply(0.4)
            }
        }
        Some(r) if r > 0.5 => col::warn(),
        Some(_) => col::glow(),
    };
    let readout_h = fs * 3.0;
    let scale = Rect::from_min_max(
        pos2(r.left(), r.top() + fs * 2.4),
        pos2(r.right(), r.bottom() - readout_h - fs * 0.6),
    );
    let y = |v: f32| scale.bottom() - (v / max).clamp(0.0, 1.0) * scale.height();
    // Bands along the left edge.
    let bx = r.left() + 4.0;
    for (lo, hi, c) in [
        (0.0, 0.5, col::ok()),
        (0.5, 0.8, col::warn()),
        (0.8, 1.0, col::bad()),
    ] {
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
            Stroke::new(1.0, col::text()),
        );
        if major {
            p.text(
                pos2(r.right() - 3.0, yy),
                Align2::RIGHT_CENTER,
                format!("{v:.0}"),
                font(fs * 0.7),
                col::muted(),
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
    p.skin_fill(b, 2.0, col::deep());
    p.skin_frame(b, 2.0, Stroke::new(1.5, color), StrokeKind::Inside);
    p.text(
        if own_limit {
            pos2(b.center().x, b.top() + fs * 1.05)
        } else {
            b.center()
        },
        Align2::CENTER_CENTER,
        g.map_or("—".into(), |g| format!("{g:.1}")),
        font(fs * 1.25),
        if ratio.is_some() { color } else { col::muted() },
    );
    if own_limit {
        p.text(
            pos2(b.center().x, b.bottom() - fs * 0.6),
            Align2::CENTER_CENTER,
            format!("MAX {max:.0}"),
            font(fs * 0.62),
            col::muted(),
        );
    }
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
    p.skin_fill(r, 2.0, Color32::from_black_alpha(60));
    p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let rose_h = r.height() * 0.62;
    let rad = ((r.width() - fs * 2.0).min(rose_h - fs * 3.0) / 2.0).max(10.0);
    let c = pos2(r.center().x, r.top() + fs * 2.2 + rad);
    p.circle_filled(c, rad, col::deep());
    p.circle_stroke(c, rad, Stroke::new(1.0, col::line_strong()));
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
                    Stroke::new(1.2, col::text()),
                );
                if major {
                    let text = match d as i32 {
                        0 => "N".to_string(),
                        90 => "E".into(),
                        180 => "S".into(),
                        270 => "W".into(),
                        n => (n / 10).to_string(),
                    };
                    let col = if d == 0.0 { col::warn() } else { col::text() };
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
                col::glow(),
            );
            p.text(
                c + vec2(0.0, fs * 1.6),
                Align2::CENTER_CENTER,
                "HDG",
                font(fs * 0.75),
                col::muted(),
            );
        }
        None => {
            p.text(
                c,
                Align2::CENTER_CENTER,
                "HDG —",
                font(fs * 1.2),
                col::muted(),
            );
        }
    }
    // Lubber mark above the rose.
    let top = c - vec2(0.0, rad);
    p.add(Shape::convex_polygon(
        vec![top, top + vec2(-6.0, -10.0), top + vec2(6.0, -10.0)],
        col::warn(),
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
    let col = if slope.is_some() {
        col::text()
    } else {
        col::muted()
    };
    p.line_segment(
        [sc - along * len, sc + along * len],
        Stroke::new(2.0, col::warn().gamma_multiply(0.8)),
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
                p.line_segment([at(x, 0.42), at(x, 0.2)], Stroke::new(1.0, col::glow()));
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
        Some(g) if g.abs() > 40.0 => col::bad(),
        Some(g) if g.abs() > 20.0 => col::warn(),
        Some(_) => col::glow(),
        None => col::muted(),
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
        col::muted(),
    );
    if kind == VehicleKind::Gravlev
        && let Some(h) = radar
    {
        p.text(
            pos2(r.right() - 6.0, sr.top()),
            Align2::RIGHT_TOP,
            format!("HOVER {h:.1} m"),
            font(fs * 0.85),
            col::ok(),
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
    p.skin_fill(r, 2.0, Color32::from_black_alpha(90));
    p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let Some(v) = value else {
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            "—",
            font(fs * 1.6),
            col::muted(),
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
            clip.rect_filled(band, 0.0, col::warn().gamma_multiply(0.28));
            let mut x = band.left() - band.height();
            while x < band.right() {
                clip.line_segment(
                    [pos2(x, band.bottom()), pos2(x + band.height(), band.top())],
                    Stroke::new(1.0, col::warn().gamma_multiply(0.35)),
                );
                x += 8.0;
            }
            clip.line_segment(
                [pos2(r.left(), gy), pos2(r.right(), gy)],
                Stroke::new(2.0, col::bad()),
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
        clip.line_segment([pos2(x0, yy), pos2(x1, yy)], Stroke::new(1.2, col::text()));
        if major {
            let (pos, align) = match side {
                Side::Speed => (pos2(x0 - 4.0, yy), Align2::RIGHT_CENTER),
                Side::Altitude => (pos2(x1 + 4.0, yy), Align2::LEFT_CENTER),
            };
            clip.text(pos, align, label(u), font(fs * 0.95), col::text());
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
    p.add(Shape::convex_polygon(
        pts.clone(),
        col::deep(),
        Stroke::NONE,
    ));
    p.add(Shape::closed_line(pts, Stroke::new(1.5, col::glow())));
    let tx = match side {
        Side::Speed => (l + rr - k) / 2.0,
        Side::Altitude => (l + k + rr) / 2.0,
    };
    p.text(
        pos2(tx, c),
        Align2::CENTER_CENTER,
        label(v),
        font(fs * 1.35),
        col::text(),
    );
    title_band(p, r, title, fs);
}

/// The name of a scale in a band over its top, so that moving labels pass under it.
fn title_band(p: &Painter, r: Rect, title: &str, fs: f32) {
    let band = Rect::from_min_size(r.min, vec2(r.width(), fs * 1.5));
    p.skin_fill(band, 2.0, col::deep());
    p.line_segment(
        [band.left_bottom(), band.right_bottom()],
        Stroke::new(1.0, col::line()),
    );
    p.text(
        band.center(),
        Align2::CENTER_CENTER,
        title,
        font(fs * 0.75),
        col::muted(),
    );
}

/// Vertical speed: a needle from a pivot right of the scale, values at the ends.
fn vertical_speed(p: &Painter, r: Rect, vs: Option<f32>, radar: Option<f32>, fs: f32) {
    p.skin_fill(r, 2.0, Color32::from_black_alpha(90));
    let c = r.center().y;
    // Room for the title band above and the values at both ends.
    let half = (r.height() / 2.0 - fs * 3.4).max(10.0);
    for m in [5.0f32, 10.0, 20.0, 50.0] {
        for s in [1.0f32, -1.0] {
            let y = c - vsi_pos(m * s) * half;
            p.line_segment(
                [pos2(r.left() + 2.0, y), pos2(r.left() + 8.0, y)],
                Stroke::new(1.0, col::text()),
            );
            p.text(
                pos2(r.left() + 10.0, y),
                Align2::LEFT_CENTER,
                format!("{m:.0}"),
                font(fs * 0.7),
                col::muted(),
            );
        }
    }
    p.line_segment(
        [pos2(r.left(), c), pos2(r.left() + 12.0, c)],
        Stroke::new(2.0, col::text()),
    );
    title_band(p, r, "V/S", fs);
    let Some(v) = vs else {
        return;
    };
    // Sinking fast close to the ground: red.
    let sink = v < -10.0 && radar.is_some_and(|r| r < 300.0);
    let color = if sink { col::bad() } else { col::glow() };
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
/// How long a missing flight path angle keeps the last one.
const PITCH_HOLD_S: f64 = 3.0;

/// The flight path angle to draw: `raw` when known; else the last one for [`PITCH_HOLD_S`], then
/// level. The flag: whether the angle is known (or held).
fn held_pitch(ctx: &egui::Context, raw: Option<f32>, t: f64) -> (Option<f32>, bool) {
    let id = egui::Id::unique("sccopilot-pfd-pitch-hold");
    if let Some(v) = raw {
        ctx.data_mut(|d| d.insert_temp(id, (v, t)));
        return (Some(v), true);
    }
    match ctx.data(|d| d.get_temp::<(f32, f64)>(id)) {
        Some((v, at)) if t - at < PITCH_HOLD_S => (Some(v), true),
        _ => (Some(0.0), false),
    }
}

/// The seat screen: the role big, the vehicle and the seat under it; LANDED or STANDBY when the
/// ship says so.
fn seat_screen(p: &Painter, r: Rect, d: &PfdData, fs: f32) {
    p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let role = match d.seat.role {
        CrewRole::Pilot => "PILOT",
        CrewRole::Gunner => "GUNNER",
        CrewRole::Crew => "CREW",
        CrewRole::None => "PASSENGER",
    };
    let c = r.center();
    p.text(
        c - vec2(0.0, fs * 2.4),
        Align2::CENTER_CENTER,
        role,
        font(fs * 3.0),
        col::glow(),
    );
    if let Some(v) = d.seat.vehicle.filter(|v| !v.is_empty()) {
        p.text(
            c + vec2(0.0, fs * 0.4),
            Align2::CENTER_CENTER,
            v.to_uppercase(),
            font(fs * 1.5),
            col::text(),
        );
    }
    if let Some(n) = d.seat.name.filter(|n| !n.is_empty()) {
        p.text(
            c + vec2(0.0, fs * 2.2),
            Align2::CENTER_CENTER,
            n.to_uppercase(),
            font(fs),
            col::muted(),
        );
    }
    let state = match (d.landed, d.engines) {
        (Some(true), Some(false)) => Some("STANDBY"),
        (Some(true), _) => Some("LANDED"),
        _ => None,
    };
    if let Some(s) = state {
        let g = p.layout_no_wrap(s.into(), font(fs * 1.1), col::warn());
        let b = Rect::from_center_size(c + vec2(0.0, fs * 4.6), g.size() + vec2(12.0, 6.0));
        p.skin_fill(b, 2.0, col::deep());
        p.skin_frame(b, 2.0, Stroke::new(1.0, col::warn()), StrokeKind::Inside);
        p.galley(b.center() - g.size() / 2.0, g, col::warn());
    }
}

fn attitude(
    p: &Painter,
    r: Rect,
    pitch: Option<f32>,
    known: bool,
    radar: Option<f32>,
    fs: f32,
    label: &str,
) {
    let clip = p.with_clip_rect(r);
    let (sky, earth) = (sky(), earth());
    let c = r.center();
    let ppd = r.height() / 50.0;
    match pitch {
        Some(pitch) => {
            let hy = (c.y + pitch * ppd).clamp(r.top(), r.bottom());
            clip.rect_filled(Rect::from_min_max(r.min, pos2(r.right(), hy)), 0.0, sky);
            clip.rect_filled(Rect::from_min_max(pos2(r.left(), hy), r.max), 0.0, earth);
            clip.line_segment(
                [pos2(r.left(), hy), pos2(r.right(), hy)],
                Stroke::new(2.0, col::text()),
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
                            Stroke::new(1.4, col::text()),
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
                                    col::text(),
                                );
                            }
                        }
                    }
                }
                d += 2.5;
            }
            let (text, color) = if known {
                (format!("FPA {pitch:+.1}°"), col::text())
            } else {
                ("FPA —".to_string(), col::warn())
            };
            p.text(
                pos2(r.left() + 6.0, r.bottom() - 6.0),
                Align2::LEFT_BOTTOM,
                text,
                font(fs * 0.8),
                color,
            );
        }
        None => {
            clip.rect_filled(r, 0.0, sky.gamma_multiply(0.5));
            let pos = pos2(c.x, r.top() + r.height() * 0.3);
            let g = p.layout_no_wrap(label.into(), font(fs * 1.1), col::warn());
            let b = Rect::from_center_size(pos, g.size() + vec2(12.0, 6.0));
            p.skin_fill(b, 2.0, col::deep());
            p.skin_frame(b, 2.0, Stroke::new(1.0, col::warn()), StrokeKind::Inside);
            p.galley(b.center() - g.size() / 2.0, g, col::warn());
        }
    }
    p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    wings(p, r, fs);

    // Radar altitude below 750 m: green, amber below 30 m.
    if let Some(ra) = radar.filter(|a| *a < 750.0) {
        let color = if ra < 30.0 { col::warn() } else { col::ok() };
        p.text(
            pos2(r.center().x, r.bottom() - fs * 1.6),
            Align2::CENTER_CENTER,
            format!("{ra:.0}"),
            font(fs * 1.6),
            color,
        );
    }
}

/// A readout box: its title small above the value, the unit small after it (as the wallet).
pub(crate) fn readout(
    p: &Painter,
    r: Rect,
    title: &str,
    value: String,
    unit: &str,
    color: Color32,
    fs: f32,
) {
    p.skin_fill(r, 4.0, col::deep());
    p.skin_frame(
        r,
        4.0,
        Stroke::new(1.0, col::line_strong()),
        StrokeKind::Inside,
    );
    p.text(
        pos2(r.center().x, r.top() + r.height() * 0.3),
        Align2::CENTER_CENTER,
        title,
        font(fs * 0.75),
        col::muted(),
    );
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &value,
        0.0,
        egui::TextFormat::simple(font(fs * 1.25), color),
    );
    if !unit.is_empty() && value != "—" {
        job.append(
            unit,
            fs * 0.3,
            egui::TextFormat::simple(font(fs * 0.85), col::muted()),
        );
    }
    let g = p.layout_job(job);
    let at = pos2(r.center().x, r.top() + r.height() * 0.68) - g.size() / 2.0;
    p.galley(at, g, color);
}

/// Speed and its unit: m/s, km/s from 1 km/s.
pub fn speed_parts(s: f32) -> (String, &'static str) {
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
    wings(p, Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0)), fs);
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

/// Aircraft symbol in the middle of `r`: amber wings with a dark outline, centre square.
fn wings(p: &Painter, r: Rect, fs: f32) {
    let c = r.center();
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
        p.add(Shape::line(pts, Stroke::new(3.5, col::warn())));
    }
    let sq = Rect::from_center_size(c, vec2(7.0, 7.0));
    p.rect_filled(sq.expand(1.5), 0.0, Color32::BLACK);
    p.rect_filled(sq, 0.0, col::warn());
}

/// Heading tape: ±35°, labels every 10° (N, E, S, W at the cardinal points); the heading marker
/// as a filled purple diamond (an outline on the edge with an arrow the short way when off the
/// tape).
fn heading(p: &Painter, r: Rect, hdg: Option<f32>, marker: Option<&HeadingMarker>, fs: f32) {
    p.skin_fill(r, 2.0, Color32::from_black_alpha(90));
    p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let Some(h) = hdg else {
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            "HDG —",
            font(fs),
            col::muted(),
        );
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
        clip.line_segment(
            [pos2(x, base), pos2(x, base + len)],
            Stroke::new(1.2, col::text()),
        );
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
                col::text(),
            );
        }
        d += 5.0;
    }
    if let Some(m) = marker {
        heading_marker(p, r, h, ppd, m, fs);
    }
    // Lubber line and readout.
    let c = r.center().x;
    let lub = [pos2(c, r.top()), pos2(c, base + fs * 0.9)];
    p.line_segment(lub, Stroke::new(3.0, col::warn()));
    let g = p.layout_no_wrap(
        format!("{:03.0}°", h.round() % 360.0),
        font(fs * 1.05),
        col::glow(),
    );
    let b = Rect::from_center_size(
        pos2(c, r.top() + g.size().y / 2.0 + 1.0),
        g.size() + vec2(10.0, 2.0),
    );
    let b = b.translate(vec2(b.width() / 2.0 + 6.0, 0.0));
    p.skin_fill(b, 2.0, col::deep());
    p.skin_frame(b, 2.0, Stroke::new(1.0, col::glow()), StrokeKind::Inside);
    p.galley(b.center() - g.size() / 2.0, g, col::glow());
}

/// Where the marker sits from the heading `h`: degrees the short way round, -180..180.
pub fn marker_offset(h: f32, marker: f32) -> f32 {
    (marker - h + 540.0).rem_euclid(360.0) - 180.0
}

/// The purple diamond at the marker's heading (no text).
fn heading_marker(p: &Painter, r: Rect, h: f32, ppd: f32, m: &HeadingMarker, fs: f32) {
    let off = marker_offset(h, m.heading_deg);
    let s = fs * 0.55;
    let y = r.top() + s + 2.0;
    let edge = r.width() / 2.0 - s - 3.0;
    let dx = off * ppd;
    let diamond = |x: f32| {
        vec![
            pos2(x, y - s),
            pos2(x + s, y),
            pos2(x, y + s),
            pos2(x - s, y),
        ]
    };
    // On the tape: filled. Off the tape: an outline on the edge, with an arrow the short way.
    let x = r.center().x + dx.clamp(-edge, edge);
    if dx.abs() <= edge {
        p.add(Shape::convex_polygon(
            diamond(x),
            col::marker(),
            Stroke::new(1.0, col::deep()),
        ));
    } else {
        p.add(Shape::closed_line(
            diamond(x),
            Stroke::new(1.5, col::marker()),
        ));
        let dir = off.signum();
        let tip = pos2(x + dir * (s + 1.0), y);
        p.add(Shape::convex_polygon(
            vec![
                tip + vec2(dir * s * 0.8, 0.0),
                tip + vec2(0.0, -s * 0.6),
                tip + vec2(0.0, s * 0.6),
            ],
            col::marker(),
            Stroke::NONE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_path_angle_holds_then_levels() {
        let ctx = egui::Context::default();
        assert_eq!(held_pitch(&ctx, Some(-12.0), 0.0), (Some(-12.0), true));
        // Missing: the last one for a while, then level and unknown.
        assert_eq!(held_pitch(&ctx, None, 2.0), (Some(-12.0), true));
        assert_eq!(held_pitch(&ctx, None, 3.5), (Some(0.0), false));
        assert_eq!(held_pitch(&ctx, Some(4.0), 4.0), (Some(4.0), true));
    }

    #[test]
    fn absurd_g_limits_get_the_common_scale() {
        assert_eq!(g_scale(Some(12.4)), (12.4, true));
        for odd in [Some(628.7927), Some(0.0), Some(-3.0), Some(f32::NAN), None] {
            assert_eq!(g_scale(odd), (9.0, false), "{odd:?}");
        }
    }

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

    #[test]
    fn marker_short_way() {
        assert_eq!(marker_offset(350.0, 10.0), 20.0);
        assert_eq!(marker_offset(10.0, 350.0), -20.0);
        assert_eq!(marker_offset(90.0, 90.0), 0.0);
        assert_eq!(marker_offset(0.0, 200.0), -160.0);
    }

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
