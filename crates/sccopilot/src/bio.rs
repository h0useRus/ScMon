//! The biometrics display, an MFD's page, and its parts one by one for a canvas ([part]): the body
//! figure with its injuries, rings for health, pulse, hydration, nutrition, body temperature,
//! oxygen, radiation and intoxication, and the environment readouts.

use std::f32::consts::PI;

use egui::{Align2, Color32, FontId, Painter, Rect, Response, Sense, Stroke, pos2, vec2};
use sc_ui::{Skinned as _, col, icon, level_color};
use scmon_model::{Air, BodyPart, Environment, Gauge, Locomotion, Vitals};

use crate::pfd::{ROW_FILL, mode_box, mode_box_size, readout};
use crate::telemetry::card_frame;
use crate::widgets as w;

/// What the display shows; every part copes with missing data.
pub struct BioData {
    pub vitals: Option<Vitals>,
    pub environment: Option<Environment>,
    pub locomotion: Locomotion,
}

fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

fn ratio(g: Option<Gauge>) -> Option<f32> {
    g.and_then(|g| g.ratio)
}

fn figure(ui: &mut egui::Ui, r: Rect, d: &BioData, t: f64) -> (Response, Option<BodyPart>) {
    let v = d.vitals.as_ref();
    let resp = ui.interact(r, ui.scope_id().with("mfd-bio-figure"), Sense::hover());
    let part = w::body_figure_in(
        ui,
        r,
        &resp,
        ratio(v.and_then(|v| v.health)),
        v.and_then(|v| v.injuries.as_ref()),
        bpm(v).unwrap_or(70.0),
        t,
    );
    (resp, part)
}

fn bpm(v: Option<&Vitals>) -> Option<f32> {
    v.map(|v| v.heart_rate_bpm).filter(|b| *b > 0.0)
}

/// Health, pulse, hydration, nutrition, body temperature, oxygen, radiation and intoxication.
fn rings(d: &BioData) -> [Ring; 8] {
    let v = d.vitals.as_ref();
    let env = d.environment.as_ref();
    [
        Ring::level("HEALTH", icon::PLUS, ratio(v.and_then(|v| v.health))),
        Ring::pulse(bpm(v)),
        Ring::level("HYDRATION", icon::DROP, ratio(v.and_then(|v| v.thirst))),
        Ring::level(
            "NUTRITION",
            icon::FORK_KNIFE,
            ratio(v.and_then(|v| v.hunger)),
        ),
        Ring::temperature(v.and_then(|v| v.body_temperature_c).map(|g| g.current)),
        Ring::level("OXYGEN", "O₂", ratio(v.and_then(|v| v.oxygen))),
        Ring::radiation(env.map(|e| e.radiation_rate)),
        Ring::intoxication(v.map(|v| v.intoxication_level)),
    ]
}

/// Outside temperature, gravity, pressure: the title, the value with its unit and its color.
fn readouts(d: &BioData) -> [(&'static str, String, &'static str, Color32); 3] {
    let v = d.vitals.as_ref();
    let env = d.environment.as_ref();
    let ext = env.map(|e| e.external_temperature_c);
    let grav = v.map(|v| v.gravity_g);
    let pres = v.map(|v| hpa(v.pressure));
    let dash = || "—".to_string();
    let units = crate::units::current();
    [
        (
            "EXT",
            ext.map_or_else(dash, |c| format!("{:.0}", units.temperature(c))),
            units.temperature_unit(),
            ext.map_or(col::muted(), |c| {
                if (-20.0..=45.0).contains(&c) {
                    col::text()
                } else {
                    col::warn()
                }
            }),
        ),
        (
            "GRAV",
            grav.map_or_else(dash, |g| format!("{g:.2}")),
            "g",
            grav.map_or(col::muted(), |_| col::text()),
        ),
        (
            "PRESS",
            pres.map_or_else(dash, |p| units.pressure(p).0),
            units.pressure(0.0).1,
            pres.map_or(col::muted(), |_| col::text()),
        ),
    ]
}

/// On foot, in EVA or in a seat, and what the air is like: icon, text, color.
fn states(d: &BioData) -> [(&'static str, &'static str, Color32); 2] {
    let (sign, loco) = match d.locomotion {
        Locomotion::Eva => (icon::PERSON_SIMPLE_WALK, "EVA"),
        Locomotion::OnFoot => (icon::PERSON_SIMPLE_WALK, "ON FOOT"),
        Locomotion::Seated => (icon::SEAT, "SEATED"),
        Locomotion::Unknown => (icon::PERSON_SIMPLE_WALK, "—"),
    };
    let air = d.environment.as_ref().map(|e| match (e.air, e.breathable) {
        (Some(air), _) => air,
        // An older ScMon.
        (None, true) => Air::Breathable,
        (None, false) => Air::Unbreathable,
    });
    let (air, air_c) = match air {
        Some(Air::Breathable) => ("BREATHABLE", col::ok()),
        Some(Air::Unbreathable) => ("NOT BREATHABLE", col::warn()),
        Some(Air::Vacuum) => ("VACUUM", col::warn()),
        None => ("AIR —", col::muted()),
    };
    [(sign, loco, col::glow()), (icon::WIND, air, air_c)]
}

/// One part of the display alone in `r`, by its place in [crate::canvas::BIO].
pub fn part(
    ui: &mut egui::Ui,
    r: Rect,
    d: &BioData,
    i: usize,
    t: f64,
) -> Option<(Response, BodyPart)> {
    let p = ui.painter_at(r);
    match i {
        0 => {
            card_frame(&p, r);
            let (resp, part) = figure(ui, r, d, t);
            return part.map(|part| (resp, part));
        }
        1..=8 => {
            card_frame(&p, r);
            ring_row(&p, r, &rings(d)[i - 1], r.size().min_elem() * 0.1, t);
        }
        9..=11 => {
            let (title, value, unit, color) = readouts(d)[i - 9].clone();
            let fs = (r.height() / 3.6).min(r.width() / 8.0);
            readout(&p, r, title, value, unit, color, fs);
        }
        _ => {
            card_frame(&p, r);
            let (sign, text, color) = states(d)[(i - 12).min(1)];
            let text = format!("{sign}  {text}");
            // As if it had ten letters at least: ON FOOT and EVA in one size.
            let long = text.chars().count().max(10) as f32;
            let fs = (r.height() * 0.4).min(r.width() / (long * 0.72));
            p.text(r.center(), Align2::CENTER_CENTER, text, font(fs), color);
        }
    }
    None
}

/// Draws the display in `rect`; returns the figure's response and the body part under the
/// pointer (the caller names it in a tooltip).
pub fn bio(ui: &mut egui::Ui, rect: Rect, d: &BioData, t: f64) -> (Response, Option<BodyPart>) {
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter_at(rect);
    let fs = (rect.height() / 30.0)
        .min(rect.width() / 32.0)
        .clamp(8.0, 15.0);
    let gap = fs * 0.6;

    // Mode row: BIO boxed in cyan in the first cell, the locomotion and the pulse after it.
    let row = Rect::from_min_size(rect.min, vec2(rect.width(), fs * 2.0));
    p.skin_fill(row, 4.0, ROW_FILL);
    let cell = Rect::from_min_size(row.min, vec2(row.width() / 6.0, row.height()));
    mode_box(
        &p,
        cell.center() - mode_box_size(&p, "BIO", fs) / 2.0,
        "BIO",
        fs,
    );
    p.line_segment(
        [
            pos2(cell.right(), cell.top() + 4.0),
            pos2(cell.right(), cell.bottom() - 4.0),
        ],
        Stroke::new(1.0, col::line()),
    );
    let [(sign, loco, loco_c), (wind, air, air_c)] = states(d);
    p.text(
        pos2(cell.right() + fs, row.center().y),
        Align2::LEFT_CENTER,
        format!("{sign}  {loco}"),
        font(fs),
        loco_c,
    );
    p.text(
        pos2(row.right() - fs, row.center().y),
        Align2::RIGHT_CENTER,
        format!("{wind}  {air}"),
        font(fs),
        air_c,
    );

    // The readouts along the bottom.
    let ro_r = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - fs * 3.4),
        rect.right_bottom(),
    );
    let main = Rect::from_min_max(
        pos2(rect.left(), row.bottom() + gap),
        pos2(rect.right(), ro_r.top() - gap),
    );

    // The figure on the left.
    let fig = Rect::from_min_max(
        main.min,
        pos2(main.left() + main.width() * 0.46, main.bottom()),
    );
    let (resp, part) = figure(ui, fig, d, t);

    // The rings on the right, two a row: health, pulse, hydration, nutrition, body temperature,
    // oxygen, radiation and intoxication (an odd last one centred).
    let col = Rect::from_min_max(pos2(fig.right() + gap * 2.0, main.top()), main.max);
    let rings = rings(d);
    let (cols, rows) = (2, rings.len().div_ceil(2));
    let cw = col.width() / cols as f32;
    let rh = col.height() / rows as f32;
    for (i, ring) in rings.iter().enumerate() {
        let alone = i + 1 == rings.len() && i % cols == 0;
        let x = if alone {
            col.center().x - cw / 2.0
        } else {
            col.left() + cw * (i % cols) as f32
        };
        let cell = Rect::from_min_size(pos2(x, col.top() + rh * (i / cols) as f32), vec2(cw, rh));
        ring_row(&p, cell, ring, fs, t);
    }

    // Readouts: outside temperature, gravity, pressure.
    let items = readouts(d);
    let n = items.len() as f32;
    let bw = (ro_r.width() - gap * (n - 1.0)) / n;
    for (i, (title, value, unit, color)) in items.into_iter().enumerate() {
        let b = Rect::from_min_size(
            pos2(ro_r.left() + (bw + gap) * i as f32, ro_r.top()),
            vec2(bw, ro_r.height()),
        );
        readout(&p, b, title, value, unit, color, fs * 0.9);
    }

    (resp, part)
}

/// The game gives atmospheres.
fn hpa(atm: f32) -> f32 {
    atm * 1013.25
}

/// One ring: what it fills, the value inside, its icon and name under it.
struct Ring {
    title: &'static str,
    glyph: &'static str,
    fill: Option<f32>,
    value: String,
    color: Color32,
    /// Critical: the ring blinks.
    blink: bool,
}

impl Ring {
    /// A level 0..1 in percent: amber below a half, red and blinking below a quarter.
    fn level(title: &'static str, glyph: &'static str, r: Option<f32>) -> Self {
        Ring {
            title,
            glyph,
            fill: r,
            value: r.map_or("—".into(), |r| format!("{:.0}", r * 100.0)),
            color: r.map_or(col::muted(), level_color),
            blink: r.is_some_and(|r| r < 0.25),
        }
    }

    /// Body temperature on a 30..42 °C ring.
    fn temperature(c: Option<f32>) -> Self {
        let color = temp_color(c);
        Ring {
            title: "BODY TEMP",
            glyph: icon::THERMOMETER,
            fill: c.map(|c| ((c - 30.0) / 12.0).clamp(0.0, 1.0)),
            value: c.map_or("—".into(), |c| {
                format!("{:.1}°", crate::units::current().temperature(c))
            }),
            color,
            blink: color == col::bad(),
        }
    }

    /// Heart rate on a 40..200 bpm ring.
    fn pulse(bpm: Option<f32>) -> Self {
        let color = pulse_color(bpm);
        Ring {
            title: "PULSE BPM",
            glyph: icon::HEARTBEAT,
            fill: bpm.map(|b| ((b - 40.0) / 160.0).clamp(0.0, 1.0)),
            value: bpm.map_or("—".into(), |b| format!("{b:.0}")),
            color,
            blink: color == col::bad(),
        }
    }

    /// Intoxication level 0..100: amber when above 0, red from 75.
    fn intoxication(level: Option<i32>) -> Self {
        let color = match level {
            None => col::muted(),
            Some(l) if l >= 75 => col::bad(),
            Some(l) if l > 0 => col::warn(),
            Some(_) => col::ok(),
        };
        Ring {
            title: "INTOX",
            glyph: icon::PILL,
            fill: level.map(|l| (l as f32 / 100.0).clamp(0.0, 1.0)),
            value: level.map_or("—".into(), |l| l.to_string()),
            color,
            blink: color == col::bad(),
        }
    }

    /// Radiation (R/s) on a 0..1 ring.
    fn radiation(rate: Option<f32>) -> Self {
        let color = rad_color(rate);
        Ring {
            title: "RAD R/s",
            glyph: icon::RADIOACTIVE,
            fill: rate.map(|r| r.clamp(0.0, 1.0)),
            value: rate.map_or("—".into(), |r| format!("{r:.2}")),
            color,
            blink: color == col::bad(),
        }
    }
}

/// A body temperature's colour (°C): 35 to 38.5 nominal, amber outside, red below 33 or above
/// 40.
fn temp_color(c: Option<f32>) -> Color32 {
    match c {
        None => col::muted(),
        Some(c) if !(33.0..=40.0).contains(&c) => col::bad(),
        Some(c) if !(35.0..=38.5).contains(&c) => col::warn(),
        Some(_) => col::ok(),
    }
}

/// A heart rate's colour (bpm): 50 to 120 nominal, amber outside, red below 40 or above 160.
fn pulse_color(bpm: Option<f32>) -> Color32 {
    match bpm {
        None => col::muted(),
        Some(b) if !(40.0..=160.0).contains(&b) => col::bad(),
        Some(b) if !(50.0..=120.0).contains(&b) => col::warn(),
        Some(_) => col::ok(),
    }
}

/// A radiation rate's colour (R/s): amber from 0.05, red from 0.5.
fn rad_color(rate: Option<f32>) -> Color32 {
    match rate {
        None => col::muted(),
        Some(r) if r >= 0.5 => col::bad(),
        Some(r) if r > 0.05 => col::warn(),
        Some(_) => col::ok(),
    }
}

/// A 270° ring centred in `cell`, the value inside, the icon above the gap at the bottom and the
/// name in it; a critical one blinks.
fn ring_row(p: &Painter, cell: Rect, ring: &Ring, fs: f32, t: f64) {
    let d = (cell.height() * 0.92).min(cell.width() * 0.9);
    let c = cell.center();
    let rad = d * 0.42;
    let width = (d * 0.07).max(3.0);
    let color = ring.color;
    let start = PI * 0.75;
    let sweep = PI * 1.5;
    p.add(egui::Shape::line(
        w::arc_points(c, rad, start, start + sweep),
        Stroke::new(width, col::line_strong()),
    ));
    let blink_off = ring.blink && (t * 2.0).fract() > 0.6;
    if let Some(v) = ring.fill.map(|v| v.clamp(0.0, 1.0))
        && v > 0.002
        && !blink_off
    {
        w::glow_line(
            p,
            w::arc_points(c, rad, start, start + sweep * v),
            width,
            color,
        );
    }
    let big = if ring.value.chars().count() > 3 {
        0.2
    } else {
        0.25
    };
    p.text(
        c - vec2(0.0, rad * 0.14),
        Align2::CENTER_CENTER,
        &ring.value,
        font(d * big),
        if ring.fill.is_some() {
            col::text()
        } else {
            col::muted()
        },
    );
    let at = c + vec2(0.0, rad * 0.5);
    if ring.glyph == icon::PLUS {
        // Health: a solid medical cross rather than the thin plus glyph.
        let (len, bar) = (d * 0.13, d * 0.045);
        p.rect_filled(Rect::from_center_size(at, vec2(len, bar)), 1.0, color);
        p.rect_filled(Rect::from_center_size(at, vec2(bar, len)), 1.0, color);
    } else {
        p.text(at, Align2::CENTER_CENTER, ring.glyph, font(d * 0.14), color);
    }
    p.text(
        c + vec2(0.0, rad * 0.98),
        Align2::CENTER_CENTER,
        ring.title,
        font((d * 0.085).clamp(fs * 0.7, fs)),
        col::muted(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_in_hectopascals() {
        assert_eq!(format!("{:.0}", hpa(1.0)), "1013");
        assert_eq!(hpa(0.0), 0.0);
    }

    #[test]
    fn the_canvas_names_the_parts_in_their_order() {
        let d = BioData {
            vitals: None,
            environment: None,
            locomotion: Locomotion::OnFoot,
        };
        // The figure, then the rings and the readouts by their titles, then the two states.
        let names = crate::canvas::BIO.map(|b| b.1);
        let titles = rings(&d).map(|r| r.title);
        let same = |name: &str, title: &str| title.starts_with(name.get(..4).unwrap_or(name));
        assert!(
            names[1..9]
                .iter()
                .zip(titles)
                .all(|(n, t)| { same(n, t) || (*n, t) == ("RADIATION", "RAD R/s") })
        );
        let titles = readouts(&d).map(|r| r.0);
        assert_eq!(titles, ["EXT", "GRAV", "PRESS"]);
        assert_eq!(names[9..12], ["OUTSIDE TEMP", "GRAVITY", "PRESSURE"]);
        assert_eq!(names.len(), 14);
    }

    #[test]
    fn ring_colours() {
        assert_eq!(Ring::level("", "", Some(0.1)).color, col::bad());
        assert!(Ring::level("", "", Some(0.1)).blink);
        assert_eq!(Ring::level("", "", Some(0.3)).color, col::warn());
        assert_eq!(Ring::level("", "", None).color, col::muted());
        assert_eq!(temp_color(Some(37.0)), col::ok());
        assert_eq!(temp_color(Some(34.0)), col::warn());
        assert_eq!(temp_color(Some(39.0)), col::warn());
        assert_eq!(temp_color(Some(41.0)), col::bad());
        assert_eq!(temp_color(Some(32.0)), col::bad());
        assert_eq!(rad_color(Some(0.01)), col::ok());
        assert_eq!(rad_color(Some(0.2)), col::warn());
        assert!(Ring::radiation(Some(0.8)).blink);
        assert_eq!(pulse_color(Some(72.0)), col::ok());
        assert_eq!(pulse_color(Some(130.0)), col::warn());
        assert_eq!(pulse_color(Some(170.0)), col::bad());
        assert_eq!(Ring::intoxication(Some(0)).color, col::ok());
        assert_eq!(Ring::intoxication(Some(30)).color, col::warn());
        assert!(Ring::intoxication(Some(80)).blink);
    }
}
