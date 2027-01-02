//! The quantum travel display: the FLT page of the MFD while the game reports the quantum drive
//! traveling (`vehicle/quantum`); the flight display comes back with cooldown. Spooling and
//! calibration are drawn over the flight display (spool_rings), the jump's interruption watched
//! (JumpWatch).
//!
//! Mode strip (QUANTUM, the phase) on top; below it a tunnel of streaks around the
//! target. Spooling (over the flight display, spool_rings) and aligning: spool (outer ring) and
//! calibration (inner ring), READY when both are full. Traveling: the outer ring fills with the
//! progress (against the distance at the start of the jump, the telemetry has no total), the ETA
//! and the speed inside it, the distance left under it. The heading tape stays.

use egui::{Align2, Color32, FontId, Painter, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};
use scmon_model::{Quantum, QuantumState};

/// Whether the FLT page shows the quantum display: only the jump itself; spooling and calibration
/// stay on the flight display (spool_rings).
pub fn active(q: Option<&Quantum>) -> bool {
    q.is_some_and(|q| q.state == QuantumState::Traveling)
}

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

/// `42 s`, `3:07`, `1:02:09`.
pub fn fmt_eta(s: f32) -> String {
    let s = s.max(0.0).round() as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    }
}

/// Share of the jump done, from the distance left and the distance at its start.
pub fn progress(start_m: f64, left_m: f64) -> f32 {
    if start_m <= 0.0 || !start_m.is_finite() || !left_m.is_finite() {
        return 0.0;
    }
    (1.0 - left_m / start_m).clamp(0.0, 1.0) as f32
}

/// The distance at the start of this jump: the largest seen while traveling, kept in egui's
/// memory and forgotten when the display closes.
fn start_distance(ctx: &egui::Context, q: &Quantum) -> Option<f64> {
    let id = start_id();
    let left = q.distance_m.filter(|d| d.is_finite())?;
    let start = ctx
        .data(|d| d.get_temp::<f64>(id))
        .map_or(left, |s| s.max(left));
    ctx.data_mut(|d| d.insert_temp(id, start));
    Some(start)
}

fn start_id() -> egui::Id {
    egui::Id::unique("sccopilot-qtd-start")
}

/// Forgets the start distance (called while the flight display is shown).
pub fn reset(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<f64>(start_id()));
}

/// Forgets everything kept about the jump when the flight display was not drawn for a while
/// (another MFD page, minimized): the jump seen then may have ended and another begun. The same
/// jump still under way (traveling to the same destination) keeps its progress. `q`: the quantum
/// state shown now.
pub fn forget_if_unseen(ctx: &egui::Context, q: Option<&Quantum>, t: f64) {
    let seen = egui::Id::unique("sccopilot-qtd-seen");
    let last = ctx.data(|d| d.get_temp::<f64>(seen));
    let kept = ctx.data(|d| d.get_temp::<Quantum>(last_id()));
    let same_jump = match (kept.as_ref(), q) {
        (Some(k), Some(q)) => {
            k.state == QuantumState::Traveling
                && q.state == QuantumState::Traveling
                && k.destination == q.destination
        }
        _ => false,
    };
    ctx.data_mut(|d| {
        d.insert_temp(seen, t);
        if !same_jump && last.is_some_and(|l| t - l > 1.0) {
            d.remove::<f64>(start_id());
            d.remove::<f64>(jump_id());
            d.remove::<JumpWatch>(watch_id());
            d.remove::<Quantum>(last_id());
        }
    });
}

fn jump_id() -> egui::Id {
    egui::Id::unique("sccopilot-qtd-jump")
}

fn watch_id() -> egui::Id {
    egui::Id::unique("sccopilot-qtd-watch")
}

fn last_id() -> egui::Id {
    egui::Id::unique("sccopilot-qtd-last")
}

/// Draws the display in the `body` part of the FLT page (the heading tape is drawn by the
/// flight display below it). `attitude`: the flight display's centre column (the rings fit it,
/// as they do while spooling). `speed` in m/s.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &egui::Ui,
    p: &Painter,
    fma: Rect,
    body: Rect,
    attitude: Rect,
    q: &Quantum,
    interrupted: bool,
    speed: Option<f32>,
    fs: f32,
    t: f64,
) {
    let traveling = q.state == QuantumState::Traveling;
    strip(p, fma, q, interrupted, fs);

    // Tunnel background: the streaks pick up where the spool band left them (SPOOL_TUNNEL) and
    // speed up over a second and a half into the jump.
    p.skin_fill(body, 2.0, col::deep());
    let since = jump_time(ui.ctx(), traveling, t).map(|s| (t - s) as f32);
    let ramp = since.map_or(0.0, |s| {
        let x = (s / 1.5).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    });
    // An interrupted jump: the streaks slow to a stop.
    let running = ui.ctx().animate_bool_with_time(
        egui::Id::unique("sccopilot-qtd-running"),
        !interrupted,
        1.5,
    );
    let k = (SPOOL_TUNNEL + (1.0 - SPOOL_TUNNEL) * ramp) * running;
    tunnel(p, body, k, 0.3 + 0.7 * running, t);
    // Jump: a flash from the centre, then the readouts fade in.
    if let Some(s) = since {
        flash(p, body, s);
    }
    p.skin_frame(body, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);

    destination(p, body, attitude, q, fs);

    if traveling {
        let mut tp = p.clone();
        tp.multiply_opacity(since.map_or(1.0, |s| (s / 0.4).clamp(0.0, 1.0)));
        travel(ui, &tp, body, attitude, q, interrupted, speed, fs);
    } else {
        align(p, body, attitude, q, fs, t);
    }
}

/// Tunnel speed at the end of the spool, where the quantum display starts.
const SPOOL_TUNNEL: f32 = 0.25;

/// When this jump began (egui time), kept in egui's memory while traveling.
fn jump_time(ctx: &egui::Context, traveling: bool, t: f64) -> Option<f64> {
    let id = jump_id();
    if !traveling {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return None;
    }
    let start = ctx.data(|d| d.get_temp::<f64>(id)).unwrap_or(t);
    ctx.data_mut(|d| d.insert_temp(id, start));
    Some(start)
}

/// The jump flash: a bright disc growing out of the centre and fading, `s` seconds in.
fn flash(p: &Painter, r: Rect, s: f32) {
    const LEN: f32 = 0.9;
    if !(0.0..LEN).contains(&s) {
        return;
    }
    let k = s / LEN;
    let clip = p.with_clip_rect(r.shrink(1.0));
    let reach = r.size().length() / 2.0;
    let fade = (1.0 - k) * (1.0 - k);
    // Soft disc as rings of falling brightness, then a white core.
    for i in 0..24 {
        let f = i as f32 / 24.0;
        clip.circle_filled(
            r.center(),
            reach * (0.1 + 1.0 * k) * (1.0 - f * 0.85),
            col::glow().gamma_multiply(0.035 * fade),
        );
    }
    for i in 0..8 {
        let f = i as f32 / 8.0;
        clip.circle_filled(
            r.center(),
            reach * 0.12 * (1.0 - k) * (1.0 - f * 0.8),
            Color32::WHITE.gamma_multiply(0.09 * fade),
        );
    }
}

/// The quantum UI over the flight display (spool_rings): while the player is in the QT operator
/// mode (NAV master mode has QT, FLT, SCN...; the drive spools on entering it), and always while
/// the drive aligns. Other operator modes hide it, even with the drive spooled (in NAV it stays
/// spooled at 1.0) or calibrated.
pub fn spooling(q: Option<&Quantum>, qt_mode: bool) -> bool {
    q.is_some_and(|q| {
        q.state == QuantumState::Aligning || (qt_mode && q.state != QuantumState::Traveling)
    })
}
/// Over the flight display while the drive spools and calibrates: the attitude dims, the tunnel
/// streaks fade in with the spool, the destination on top and the spool and calibration rings
/// where the quantum display draws its jump rings, so that it takes over without a jump. `body` is the area the quantum display
/// will use, `attitude` the flight display's centre column.
/// `landed`: no streaks (they look like flight); the rings still show the drive spooling.
#[allow(clippy::too_many_arguments)]
pub fn spool_rings(
    p: &Painter,
    body: Rect,
    attitude: Rect,
    q: &Quantum,
    landed: bool,
    round: bool,
    fs: f32,
    t: f64,
) {
    let s = q.spool_ratio.clamp(0.0, 1.0);
    // Dim what is under the rings: the attitude column, or the nav ball (`round`, in space).
    let dim = col::deep().gamma_multiply(0.7 * (s * 2.0).min(1.0));
    if round {
        p.circle_filled(attitude.center(), attitude.width() / 2.0, dim);
    } else {
        p.rect_filled(attitude, 0.0, dim);
    }
    if !landed {
        tunnel(p, attitude, SPOOL_TUNNEL * s, s, t);
    }
    // Fade the rings in over the first few percent.
    let mut rp = p.clone();
    rp.multiply_opacity(if q.state == QuantumState::Aligning {
        1.0
    } else {
        (s * 8.0).min(1.0)
    });
    destination(&rp, body, attitude, q, fs);
    align(&rp, body, attitude, q, fs, t);
}

/// Centre and radius of the rings (spool, calibration, jump progress) in `body`.
/// `attitude`: the flight display's centre column, which the rings must fit while spooling.
fn rings(body: Rect, attitude: Rect, fs: f32) -> (egui::Pos2, f32) {
    let c = body.center() + vec2(0.0, fs * 0.6);
    let r = (body.height() * 0.30)
        .min(body.width() * 0.22)
        .min(attitude.width() * 0.5 - fs * 0.6);
    (pos2(attitude.center().x, c.y), r.max(fs * 2.0))
}

/// Watches the jumps for an interruption (interdiction, obstruction): the quantum speed falls
/// below DROP of the jump's top speed with more than ETA_LEFT_S still to go, or the travel ends
/// with more than END_ETA_S to go. A normal arrival slows down only in its last seconds.
#[derive(Debug, Clone, Default)]
pub struct JumpWatch {
    traveling: bool,
    peak_mps: f32,
    eta_s: Option<f32>,
    interrupted_at: Option<f64>,
    ended_at: Option<f64>,
}

const DROP: f32 = 0.7;
const MIN_PEAK_MPS: f32 = 1000.0;
const ETA_LEFT_S: f32 = 5.0;
const END_ETA_S: f32 = 3.0;
/// How long the quantum display stays up after an interrupted jump, to show it.
const HOLD_S: f64 = 4.0;

impl JumpWatch {
    pub fn update(&mut self, traveling: bool, eta_s: Option<f32>, speed: Option<f32>, t: f64) {
        if traveling {
            if !self.traveling {
                *self = Self::default();
            }
            if let Some(s) = speed.filter(|s| s.is_finite()) {
                self.peak_mps = self.peak_mps.max(s);
                if self.interrupted_at.is_none()
                    && self.peak_mps > MIN_PEAK_MPS
                    && s < self.peak_mps * DROP
                    && eta_s.is_some_and(|e| e > ETA_LEFT_S)
                {
                    self.interrupted_at = Some(t);
                }
            }
            self.eta_s = eta_s.or(self.eta_s);
        } else if self.traveling {
            self.ended_at = Some(t);
            if self.interrupted_at.is_none() && self.eta_s.is_some_and(|e| e > END_ETA_S) {
                self.interrupted_at = Some(t);
            }
        }
        self.traveling = traveling;
    }

    /// This jump (or the one that just ended) was interrupted.
    pub fn interrupted(&self) -> bool {
        self.interrupted_at.is_some()
    }

    /// The jump ended interrupted a moment ago: keep showing it.
    pub fn holding(&self, t: f64) -> bool {
        !self.traveling && self.interrupted() && self.ended_at.is_some_and(|e| t - e < HOLD_S)
    }
}

/// The jump watch, fed each frame and kept in egui's memory.
pub fn watch(ctx: &egui::Context, q: Option<&Quantum>, speed: Option<f32>, t: f64) -> JumpWatch {
    let id = watch_id();
    let mut w = ctx
        .data(|d| d.get_temp::<JumpWatch>(id))
        .unwrap_or_default();
    let traveling = q.is_some_and(|q| q.state == QuantumState::Traveling);
    w.update(traveling, q.and_then(|q| q.eta_s), speed, t);
    ctx.data_mut(|d| d.insert_temp(id, w.clone()));
    w
}

/// The last quantum state that showed the quantum display, kept in egui's memory so that the
/// display can fade out after the jump.
pub fn remember(ctx: &egui::Context, q: Option<&Quantum>) -> Option<Quantum> {
    let id = last_id();
    match q {
        Some(q) => {
            ctx.data_mut(|d| d.insert_temp(id, q.clone()));
            Some(q.clone())
        }
        None => ctx.data(|d| d.get_temp::<Quantum>(id)),
    }
}

/// QUANTUM and the phase (the fuel is right of the heading tape).
fn strip(p: &Painter, r: Rect, q: &Quantum, interrupted: bool, fs: f32) {
    // The row's background comes from pfd.
    let phase = match q.state {
        _ if interrupted => ("INTERRUPTED", col::bad()),
        QuantumState::Traveling => ("TRAVEL", col::glow()),
        _ if q.spool_ratio >= 1.0 && q.calibration_ratio >= 1.0 => ("READY", col::ok()),
        _ => ("ALIGN", col::warn()),
    };
    let cells = [
        ("QUANTUM".to_string(), col::accent()),
        (phase.0.to_string(), phase.1),
    ];
    let cw = r.width() / cells.len() as f32;
    for (i, (text, col)) in cells.iter().enumerate() {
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
            text,
            font(fs * 0.95),
            *col,
        );
    }
}

/// Streaks flying out of the centre; `speed` 0..1 scales how fast and how many, `alpha` 0..1
/// fades them all.
fn tunnel(p: &Painter, r: Rect, speed: f32, alpha: f32, t: f64) {
    let clip = p.with_clip_rect(r.shrink(1.0));
    let c = r.center();
    let reach = r.size().length() / 2.0;
    let n = (24.0 + 40.0 * speed) as usize;
    for i in 0..n {
        // Fixed pseudo-random angle and phase per streak.
        let h = (i as f32 * 12.9898).sin() * 43_758.547;
        let angle = h.fract().abs() * std::f32::consts::TAU;
        let offset = (h * 7.13).fract().abs();
        let phase = ((t as f32) * (0.15 + 0.6 * speed) + offset).fract();
        let d0 = phase * phase * reach;
        let len = (6.0 + 90.0 * speed) * phase;
        let dir = vec2(angle.cos(), angle.sin());
        let a = c + dir * (d0 + reach * 0.06);
        let b = a + dir * len;
        let a_mul = alpha;
        let alpha = (phase * 1.4).min(1.0) * (0.35 + 0.45 * speed) * a_mul;
        clip.line_segment(
            [a, b],
            Stroke::new(1.0 + phase * 1.5, col::glow().gamma_multiply(alpha)),
        );
    }
}

/// Aligning: spool on the outer ring, calibration on the inner one, the target cross in the
/// middle (green when both are full).
fn align(p: &Painter, body: Rect, attitude: Rect, q: &Quantum, fs: f32, t: f64) {
    let (c, r) = rings(body, attitude, fs);
    let ready = q.spool_ratio >= 1.0 && q.calibration_ratio >= 1.0;
    let rings = [
        (r, q.spool_ratio, "SPOOL"),
        (r * 0.72, q.calibration_ratio, "CAL"),
    ];
    // Readouts under the rings: spool left, calibration right.
    let ly = c.y + r + fs * 1.4;
    for (i, (radius, v, name)) in rings.into_iter().enumerate() {
        let v = v.clamp(0.0, 1.0);
        let col = if v >= 1.0 { col::ok() } else { col::glow() };
        dial(p, c, radius, fs * 0.45, v, col, false);
        let (x, align) = if i == 0 {
            (c.x - fs * 0.8, Align2::RIGHT_CENTER)
        } else {
            (c.x + fs * 0.8, Align2::LEFT_CENTER)
        };
        p.text(
            pos2(x, ly),
            align,
            format!("{name} {:.0} %", v * 100.0),
            font(fs),
            col,
        );
    }
    // Target cross, pulsing until ready.
    let k = if ready {
        1.0
    } else {
        0.6 + 0.4 * (t * 3.0).sin().abs() as f32
    };
    let col = if ready {
        col::ok()
    } else {
        col::warn().gamma_multiply(k)
    };
    let s = r * 0.32;
    for (a, b) in [
        (vec2(-s, 0.0), vec2(-s * 0.35, 0.0)),
        (vec2(s * 0.35, 0.0), vec2(s, 0.0)),
        (vec2(0.0, -s), vec2(0.0, -s * 0.35)),
        (vec2(0.0, s * 0.35), vec2(0.0, s)),
    ] {
        p.line_segment([c + a, c + b], Stroke::new(2.0, col));
    }
    p.circle_filled(c, 3.0, col);
    if ready {
        p.text(
            pos2(c.x, body.bottom() - fs * 1.6),
            Align2::CENTER_CENTER,
            "READY TO JUMP",
            font(fs * 1.3),
            col::ok(),
        );
    }
}

/// The one ring of the quantum displays (spool, calibration, jump progress): a track and a fill
/// of `v` of a full turn clockwise from the top, both on the same path so the fill lies exactly
/// on the track; `head` puts a bright dot on the end of the fill.
fn dial(p: &Painter, c: egui::Pos2, r: f32, w: f32, v: f32, fill: Color32, head: bool) {
    const STEPS: usize = 96;
    let at = |a: f32| {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * a;
        c + vec2(a.cos(), a.sin()) * r
    };
    let track = (0..STEPS).map(|i| at(i as f32 / STEPS as f32)).collect();
    p.add(Shape::closed_line(track, Stroke::new(w, col::line())));
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0 {
        return;
    }
    if v >= 1.0 {
        let full = (0..STEPS).map(|i| at(i as f32 / STEPS as f32)).collect();
        p.add(Shape::closed_line(full, Stroke::new(w, fill)));
        return;
    }
    let n = ((STEPS as f32 * v).ceil() as usize).max(2);
    let pts = (0..=n).map(|i| at(v * i as f32 / n as f32)).collect();
    p.add(Shape::line(pts, Stroke::new(w, fill)));
    if head {
        p.circle_filled(at(v), w * 0.9, Color32::WHITE);
    }
}

/// Traveling: the progress ring where the spool ring was, filling as the distance closes, with
/// the ETA and the speed inside; the distance left and the share done under it.
#[allow(clippy::too_many_arguments)]
fn travel(
    ui: &egui::Ui,
    p: &Painter,
    body: Rect,
    attitude: Rect,
    q: &Quantum,
    interrupted: bool,
    speed: Option<f32>,
    fs: f32,
) {
    let units = crate::units::current();
    let (c, r) = rings(body, attitude, fs);
    let w = fs * 0.45;
    // The same two dials as while aligning: the outer one now fills with the jump, the inner one
    // (calibration) stays full. A dark disc inside keeps the readouts clear of the streaks.
    p.circle_filled(c, r * 0.72 - w / 2.0, col::deep().gamma_multiply(0.9));
    dial(p, c, r * 0.72, w, 1.0, col::ok(), false);
    let start = start_distance(ui.ctx(), q);
    let done = match (start, q.distance_m) {
        (Some(s), Some(left)) => Some(progress(s, left)),
        _ => None,
    };
    // Eased, the distance comes 20 times a second.
    let shown = done.map(|d| {
        ui.ctx()
            .animate_value_with_time(egui::Id::unique("sccopilot-qtd-progress"), d, 0.3)
    });
    let fill = if interrupted { col::bad() } else { col::glow() };
    dial(p, c, r, w, shown.unwrap_or(0.0), fill, !interrupted);
    if interrupted {
        p.text(
            pos2(c.x, c.y - r * 0.36),
            Align2::CENTER_CENTER,
            "QUANTUM",
            font(fs * 0.85),
            col::muted(),
        );
        p.text(
            pos2(c.x, c.y - r * 0.08),
            Align2::CENTER_CENTER,
            "INTERRUPTED",
            font((r * 0.16).clamp(fs * 0.9, fs * 1.5)),
            col::bad(),
        );
    } else {
        p.text(
            pos2(c.x, c.y - r * 0.36),
            Align2::CENTER_CENTER,
            "ETA",
            font(fs * 0.85),
            col::muted(),
        );
        p.text(
            pos2(c.x, c.y - r * 0.08),
            Align2::CENTER_CENTER,
            q.eta_s
                .filter(|s| s.is_finite())
                .map_or("—".into(), fmt_eta),
            font((r * 0.28).clamp(fs * 1.3, fs * 2.4)),
            col::glow(),
        );
    }
    p.text(
        pos2(c.x, c.y + r * 0.3),
        Align2::CENTER_CENTER,
        speed
            .filter(|s| s.is_finite())
            .map_or("—".into(), |s| format!("{}/s", units.distance(s))),
        font(fs * 0.95),
        col::text(),
    );
    // Under the ring, where the spool and calibration readouts were.
    let ly = c.y + r + fs * 1.4;
    p.text(
        pos2(c.x - fs * 0.8, ly),
        Align2::RIGHT_CENTER,
        format!(
            "LEFT {}",
            q.distance_m
                .map_or("—".into(), |d| units.distance(d as f32))
        ),
        font(fs),
        col::text(),
    );
    p.text(
        pos2(c.x + fs * 0.8, ly),
        Align2::LEFT_CENTER,
        done.map_or("—".into(), |d| format!("{:.0} %", d * 100.0)),
        font(fs),
        col::glow(),
    );
}

/// The destination with a map pin, just above the outer ring (every phase, same place).
fn destination(p: &Painter, body: Rect, attitude: Rect, q: &Quantum, fs: f32) {
    let (c, r) = rings(body, attitude, fs);
    let (text, color) = match q.destination.as_ref() {
        Some(d) => (format!("{} {}", icon::MAP_PIN, d.name), col::text()),
        None if q.target_selected => (format!("{} TARGET SET", icon::MAP_PIN), col::text()),
        None => ("NO TARGET".to_string(), col::muted()),
    };
    p.text(
        pos2(c.x, c.y - r - fs * 1.4),
        Align2::CENTER_CENTER,
        text,
        font(fs * 1.1),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eta() {
        assert_eq!(fmt_eta(41.6), "42 s");
        assert_eq!(fmt_eta(187.0), "3:07");
        assert_eq!(fmt_eta(3729.0), "1:02:09");
        assert_eq!(fmt_eta(-3.0), "0 s");
    }

    #[test]
    fn progress_share() {
        assert_eq!(progress(100.0, 100.0), 0.0);
        assert_eq!(progress(100.0, 25.0), 0.75);
        assert_eq!(progress(0.0, 5.0), 0.0);
        assert_eq!(progress(100.0, 150.0), 0.0);
    }

    #[test]
    fn arrival_is_not_an_interruption() {
        let mut w = JumpWatch::default();
        // 20 s at full speed, slowing only in the last 2 s, then out.
        for i in 0..200 {
            let t = i as f64 * 0.1;
            let eta = 20.0 - t as f32;
            let speed = if eta < 2.0 {
                120_000.0 * eta / 2.0
            } else {
                120_000.0
            };
            w.update(true, Some(eta.max(0.0)), Some(speed), t);
        }
        w.update(false, None, Some(200.0), 20.1);
        assert!(!w.interrupted());
        assert!(!w.holding(20.5));
    }

    #[test]
    fn speed_drop_mid_jump_is_an_interruption() {
        let mut w = JumpWatch::default();
        for i in 0..50 {
            w.update(
                true,
                Some(20.0 - i as f32 * 0.1),
                Some(120_000.0),
                i as f64 * 0.1,
            );
        }
        // Speed falls with 15 s still to go.
        w.update(true, Some(15.0), Some(60_000.0), 5.1);
        assert!(w.interrupted());
        w.update(false, None, Some(300.0), 6.5);
        assert!(w.holding(8.0));
        assert!(!w.holding(11.0));
        // The next jump starts clean.
        w.update(true, Some(30.0), Some(120_000.0), 40.0);
        assert!(!w.interrupted());
    }

    #[test]
    fn dropping_out_early_is_an_interruption() {
        let mut w = JumpWatch::default();
        w.update(true, Some(12.0), Some(120_000.0), 0.0);
        w.update(false, None, None, 0.1);
        assert!(w.interrupted());
    }

    #[test]
    fn active_phases() {
        let q = |state| Quantum {
            state,
            ..Default::default()
        };
        assert!(!active(Some(&q(QuantumState::Aligning))));
        assert!(spooling(Some(&q(QuantumState::Aligning)), false));
        // The QT operator mode shows it, any other hides it, spooled or not.
        let idle = Quantum {
            state: QuantumState::Idle,
            spool_ratio: 1.0,
            calibration_ratio: 0.4,
            ..Default::default()
        };
        assert!(spooling(Some(&idle), true));
        assert!(!spooling(Some(&idle), false));
        assert!(!spooling(Some(&q(QuantumState::Traveling)), true));
        assert!(active(Some(&q(QuantumState::Traveling))));
        assert!(!active(Some(&q(QuantumState::Idle))));
        assert!(!active(Some(&q(QuantumState::Cooldown))));
        assert!(!active(None));
    }
}
