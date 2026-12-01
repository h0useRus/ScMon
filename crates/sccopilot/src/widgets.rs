//! HUD widgets drawn with egui's painter: arc gauges, bars, the biometrics figure, ship
//! silhouettes with shield arcs, MFD buttons, annunciator tiles. Everything uses the launcher
//! palette from sc-ui; the drawings are our own (no game assets).

use std::f32::consts::PI;

use egui::{
    Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Vec2, pos2,
    vec2,
};
use sc_ui::{ACCENT, BAD, BG_DEEP, GLOW, LINE, LINE_STRONG, MUTED, OK, PANEL_2, TEXT, WARN};
use scmon_model::{BodyPart, BodyParts, Injury};

pub fn big(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Points along an arc (angles in radians, 0 = right, clockwise on screen).
fn arc_points(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = ((to - from).abs() * r / 3.0).clamp(8.0, 160.0) as usize;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// A line with a soft glow under it.
fn glow_line(painter: &egui::Painter, pts: Vec<Pos2>, width: f32, color: Color32) {
    painter.add(Shape::line(
        pts.clone(),
        Stroke::new(width * 3.0, color.gamma_multiply(0.12)),
    ));
    painter.add(Shape::line(pts, Stroke::new(width, color)));
}

/// 270° arc gauge with an icon in the middle and a value under it (Health, Oxygen...).
/// `ratio` None: no data (empty track).
pub fn arc_gauge(ui: &mut egui::Ui, size: f32, ratio: Option<f32>, color: Color32, glyph: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
    let c = rect.center();
    let size = size.min(rect.width());
    let r = size * 0.42;
    let p = ui.painter();
    let start = PI * 0.75;
    let sweep = PI * 1.5;
    p.add(Shape::line(
        arc_points(c, r, start, start + sweep),
        Stroke::new(5.0, LINE),
    ));
    if let Some(v) = ratio {
        let v = v.clamp(0.0, 1.0);
        if v > 0.002 {
            glow_line(p, arc_points(c, r, start, start + sweep * v), 5.0, color);
        }
    }
    p.text(
        c,
        Align2::CENTER_CENTER,
        glyph,
        big(size * 0.3),
        if ratio.is_some() { TEXT } else { MUTED },
    );
}

/// Gradient arc with a marker (Pressure, Outside temperature, Radiation): `t` in 0..1.
pub fn dial(ui: &mut egui::Ui, size: f32, t: Option<f32>, colors: &[Color32], glyph: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
    let c = rect.center();
    let size = size.min(rect.width());
    let r = size * 0.42;
    let p = ui.painter();
    let start = PI * 0.75;
    let sweep = PI * 1.5;
    let n = 48;
    for i in 0..n {
        let a0 = start + sweep * i as f32 / n as f32;
        let a1 = start + sweep * (i + 1) as f32 / n as f32;
        let col = gradient(colors, i as f32 / (n - 1) as f32);
        p.add(Shape::line(
            arc_points(c, r, a0, a1 + 0.01),
            Stroke::new(4.0, col),
        ));
    }
    if let Some(t) = t {
        let a = start + sweep * t.clamp(0.0, 1.0);
        let m = c + vec2(a.cos(), a.sin()) * r;
        p.circle_filled(m, 6.0, Color32::WHITE);
        p.circle_stroke(m, 8.0, Stroke::new(2.0, GLOW.gamma_multiply(0.5)));
    }
    p.text(
        c,
        Align2::CENTER_CENTER,
        glyph,
        big(size * 0.3),
        if t.is_some() { TEXT } else { MUTED },
    );
}

fn gradient(colors: &[Color32], t: f32) -> Color32 {
    if colors.len() == 1 {
        return colors[0];
    }
    let x = t.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let i = (x.floor() as usize).min(colors.len() - 2);
    let f = x - i as f32;
    let (a, b) = (colors[i], colors[i + 1]);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * f) as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Big number with a small unit, centered: `86 %`.
pub fn value(ui: &mut egui::Ui, text: &str, unit: &str, color: Color32) {
    ui.vertical_centered(|ui| {
        ui.horizontal(|ui| {
            let w = text.len() as f32 * 11.0 + unit.len() as f32 * 7.0;
            ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
            ui.label(
                egui::RichText::new(text)
                    .font(big(20.0))
                    .color(color)
                    .strong(),
            );
            if !unit.is_empty() {
                ui.label(egui::RichText::new(unit).small().color(MUTED));
            }
        });
    });
}

/// Horizontal bar 0..1 with a label and percentage (fuel).
pub fn bar(ui: &mut egui::Ui, label: &str, ratio: Option<f32>, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(TEXT).strong());
        let w = (ui.available_width() - 56.0).max(40.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 1.0, BG_DEEP);
        p.rect_stroke(rect, 1.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
        if let Some(r) = ratio {
            let fill = Rect::from_min_size(
                rect.min,
                vec2(rect.width() * r.clamp(0.0, 1.0), rect.height()),
            );
            p.rect_filled(fill.shrink(1.0), 0.0, color);
        }
        ui.label(
            egui::RichText::new(ratio.map_or("—".into(), |r| format!("{:.0} %", r * 100.0)))
                .color(MUTED)
                .monospace(),
        );
    });
}

/// Heart-rate trace from recent samples.
pub fn ecg(ui: &mut egui::Ui, height: f32, history: &[f32], bpm: f32, t: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let mid = rect.center().y;
    // A synthetic PQRST beat at the reported rate, scrolling.
    let beat = 60.0 / bpm.max(30.0) as f64;
    let n = 120;
    let pts: Vec<Pos2> = (0..n)
        .map(|i| {
            let x = rect.left() + rect.width() * i as f32 / (n - 1) as f32;
            let ts = t - (n - 1 - i) as f64 * 0.025;
            let ph = (ts / beat).fract() as f32;
            let y = match ph {
                v if (0.10..0.14).contains(&v) => -0.15,
                v if (0.20..0.22).contains(&v) => 0.25,
                v if (0.22..0.26).contains(&v) => -1.0,
                v if (0.26..0.29).contains(&v) => 0.45,
                v if (0.45..0.55).contains(&v) => -0.2,
                _ => 0.0,
            };
            pos2(x, mid + y * height * 0.42)
        })
        .collect();
    let _ = history;
    glow_line(p, pts, 2.0, GLOW);
}

/// Vertical thermometer: `ratio` of the column filled.
pub fn thermometer(ui: &mut egui::Ui, height: f32, ratio: Option<f32>, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let x = rect.center().x + 14.0;
    let tube = Rect::from_center_size(pos2(x, rect.center().y - 6.0), vec2(8.0, height - 26.0));
    p.rect_filled(tube, 4.0, BG_DEEP);
    p.rect_stroke(
        tube,
        4.0,
        Stroke::new(1.0, LINE_STRONG),
        StrokeKind::Outside,
    );
    let bulb = pos2(x, tube.bottom() + 6.0);
    p.circle_filled(bulb, 8.0, color);
    if let Some(r) = ratio {
        let h = tube.height() * r.clamp(0.0, 1.0);
        let fill = Rect::from_min_max(pos2(tube.left(), tube.bottom() - h), tube.right_bottom());
        p.rect_filled(fill, 4.0, color);
    }
    p.text(
        pos2(rect.center().x - 22.0, rect.center().y),
        Align2::CENTER_CENTER,
        egui_phosphor_person(),
        big(22.0),
        TEXT,
    );
}

fn egui_phosphor_person() -> &'static str {
    sc_ui::icon::PERSON
}

/// The color of an injury tier: amber, orange, red. `None` for no injury.
pub fn injury_color(injury: Injury) -> Option<Color32> {
    match injury {
        Injury::None => None,
        Injury::Minor => Some(WARN),
        Injury::Moderate => Some(WARN.lerp_to_gamma(BAD, 0.5)),
        Injury::Severe => Some(BAD),
    }
}

/// The biometrics figure: the X-ray body (assets/body/male.png) on a dot grid. It glows blue,
/// turning amber and red as health drops; each injured body part takes the color of its injury
/// tier (severe ones throb); the heart glows orange with the heart rate. Returns the response
/// and the body part under the pointer.
pub fn body_figure(
    ui: &mut egui::Ui,
    height: f32,
    health: Option<f32>,
    injuries: Option<&BodyParts>,
    bpm: f32,
    t: f64,
) -> (Response, Option<BodyPart>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(rect);
    let fr = rect.shrink(10.0);

    // Dot grid, frame corners, scale and scan line.
    let step = 14.0;
    let mut y = fr.top() + step / 2.0;
    while y < fr.bottom() {
        let mut x = fr.left() + step / 2.0;
        while x < fr.right() {
            p.circle_filled(pos2(x, y), 0.8, LINE_STRONG.gamma_multiply(0.6));
            x += step;
        }
        y += step;
    }
    let k = 14.0;
    for (c, dx, dy) in [
        (fr.left_top(), 1.0, 1.0),
        (fr.right_top(), -1.0, 1.0),
        (fr.left_bottom(), 1.0, -1.0),
        (fr.right_bottom(), -1.0, -1.0),
    ] {
        p.line_segment([c, c + vec2(k * dx, 0.0)], Stroke::new(1.5, ACCENT));
        p.line_segment([c, c + vec2(0.0, k * dy)], Stroke::new(1.5, ACCENT));
    }
    for i in 0..=20 {
        let y = fr.top() + fr.height() * i as f32 / 20.0;
        let len = if i % 5 == 0 { 8.0 } else { 4.0 };
        p.line_segment(
            [pos2(fr.left() + 4.0, y), pos2(fr.left() + 4.0 + len, y)],
            Stroke::new(1.0, LINE_STRONG),
        );
    }
    let sy = fr.top() + fr.height() * ((t * 0.25).fract() as f32);
    p.line_segment(
        [pos2(fr.left() + 16.0, sy), pos2(fr.right() - 4.0, sy)],
        Stroke::new(1.0, GLOW.gamma_multiply(0.25)),
    );

    // Heartbeat: 0..1, peaks at each beat.
    let beat = 60.0 / bpm.max(30.0) as f64;
    let ph = (t / beat).fract() as f32;
    let pulse = if health.is_some() {
        (1.0 - ph * 3.0).max(0.0)
    } else {
        0.0
    };
    // Severe injuries throb at a steady 1.25 Hz.
    let throb = 0.5 + 0.5 * (t * 1.25 * std::f64::consts::TAU).sin() as f32;

    // The figure, fitted between the scale and the right edge, keeping its aspect.
    let tex = body_textures(ui.ctx());
    let area = Rect::from_min_max(pos2(fr.left() + 16.0, fr.top()), fr.right_bottom());
    let [iw, ih] = tex.size;
    let scale = (area.width() / iw as f32).min(area.height() / ih as f32);
    let img = Rect::from_center_size(area.center(), vec2(iw as f32, ih as f32) * scale);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    // Alpha 0 in a premultiplied tint makes the pass additive.
    let additive = |c: Color32| Color32::from_rgba_premultiplied(c.r(), c.g(), c.b(), 0);
    for (part, zone) in BodyPart::ALL.iter().zip(&tex.zones) {
        let injury = injuries.map_or(Injury::None, |i| i.get(*part));
        match (injury_color(injury), health) {
            // Injured: the part in its tier's color, with an additive glow on top.
            (Some(c), _) => {
                let k = if injury == Injury::Severe {
                    0.7 + 0.3 * throb
                } else {
                    0.9
                };
                p.image(zone.mono.id(), img, uv, c.gamma_multiply(k));
                p.image(
                    zone.mono.id(),
                    img,
                    uv,
                    additive(c.gamma_multiply(0.35 * k)),
                );
            }
            // Healthy: the figure's own blue, brightening a little on each beat; a second,
            // additive pass brings back the glow of the original art.
            (None, Some(h)) if h >= 0.5 => {
                p.image(zone.color.id(), img, uv, Color32::WHITE);
                let v = (255.0 * (0.25 + 0.25 * pulse)) as u8;
                p.image(zone.color.id(), img, uv, additive(Color32::from_gray(v)));
            }
            // Low overall health: amber or red.
            (None, Some(h)) => {
                let c = if h < 0.25 { BAD } else { WARN };
                p.image(zone.mono.id(), img, uv, c.gamma_multiply(0.8 + 0.2 * pulse));
            }
            (None, None) => {
                p.image(zone.mono.id(), img, uv, MUTED.gamma_multiply(0.6));
            }
        }
    }

    // The heart: a soft orange glow on the chest, added on top, flaring with each beat.
    if health.is_some() {
        let heart = pos2(
            img.left() + img.width() * 0.54,
            img.top() + img.height() * 0.255,
        );
        let r = img.width() * 0.09;
        for i in 0..6 {
            let f = 1.0 - i as f32 / 6.0;
            let a = (0.05 + 0.20 * pulse) * (1.0 - f) + 0.02;
            let c = Color32::from_rgba_premultiplied(
                (255.0 * a) as u8,
                (140.0 * a) as u8,
                (50.0 * a) as u8,
                0,
            );
            p.circle_filled(heart, r * f * (1.0 + 0.15 * pulse), c);
        }
    }

    // The body part under the pointer, from the zone map.
    let part = resp
        .hover_pos()
        .filter(|pos| img.contains(*pos))
        .and_then(|pos| {
            let x = (((pos.x - img.left()) / scale) as usize).min(iw - 1);
            let y = (((pos.y - img.top()) / scale) as usize).min(ih - 1);
            zone_part(tex.map[y * iw + x])
        });
    (resp, part)
}

/// Zone ids of assets/body/male_zones.png: 0 none, then 1.. for these parts. The figure faces
/// the viewer, so the character's right side is on the viewer's left.
const ZONES: [BodyPart; 6] = [
    BodyPart::Head,
    BodyPart::Torso,
    BodyPart::RightArm,
    BodyPart::LeftArm,
    BodyPart::RightLeg,
    BodyPart::LeftLeg,
];

fn zone_part(id: u8) -> Option<BodyPart> {
    ZONES.get((id as usize).checked_sub(1)?).copied()
}

/// One body part of the figure: its own colors and a white mask to tint.
#[derive(Clone)]
struct ZoneTextures {
    color: egui::TextureHandle,
    mono: egui::TextureHandle,
}

/// The biometrics figure cut into body parts (in [`BodyPart::ALL`] order), and the zone map.
#[derive(Clone)]
struct BodyTextures {
    size: [usize; 2],
    zones: Vec<ZoneTextures>,
    map: std::sync::Arc<[u8]>,
}

fn body_textures(ctx: &egui::Context) -> BodyTextures {
    let id = egui::Id::unique("sccopilot-body-figure");
    if let Some(t) = ctx.data(|d| d.get_temp::<BodyTextures>(id)) {
        return t;
    }
    let rgba = image::load_from_memory(include_bytes!("../../../assets/body/male.png"))
        .expect("embedded body figure")
        .to_rgba8();
    let map = image::load_from_memory(include_bytes!("../../../assets/body/male_zones.png"))
        .expect("embedded body zones")
        .to_luma8();
    assert_eq!(
        rgba.dimensions(),
        map.dimensions(),
        "body figure and zones differ"
    );
    let size = [rgba.width() as usize, rgba.height() as usize];
    let opts = egui::TextureOptions::LINEAR;
    let zones = BodyPart::ALL
        .iter()
        .map(|part| {
            let zid = ZONES
                .iter()
                .position(|z| z == part)
                .map_or(0, |i| i as u8 + 1);
            let mut color = rgba.clone();
            let mut mono = rgba.clone();
            for ((c, m), z) in color.pixels_mut().zip(mono.pixels_mut()).zip(map.pixels()) {
                if z.0[0] == zid {
                    m.0 = [255, 255, 255, m.0[3]];
                } else {
                    c.0 = [0; 4];
                    m.0 = [0; 4];
                }
            }
            let key = part.key();
            ZoneTextures {
                color: ctx.load_texture(
                    format!("body-{key}"),
                    egui::ColorImage::from_rgba_unmultiplied(size, color.as_raw()),
                    opts,
                ),
                mono: ctx.load_texture(
                    format!("body-{key}-mono"),
                    egui::ColorImage::from_rgba_unmultiplied(size, mono.as_raw()),
                    opts,
                ),
            }
        })
        .collect();
    let t = BodyTextures {
        size,
        zones,
        map: map.into_raw().into(),
    };
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Big centered icon tile with a caption (Locomotion, Gravity, Atmosphere).
pub fn icon_tile(ui: &mut egui::Ui, size: f32, glyph: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
    let size = size.min(rect.width());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        big(size * 0.55),
        color,
    );
}

/// A text glyph drawn as the icon (O₂).
pub fn text_icon(ui: &mut egui::Ui, size: f32, text: &str, ratio: Option<f32>, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
    let c = rect.center();
    let size = size.min(rect.width());
    let r = size * 0.42;
    let p = ui.painter();
    let start = PI * 0.75;
    let sweep = PI * 1.5;
    p.add(Shape::line(
        arc_points(c, r, start, start + sweep),
        Stroke::new(5.0, LINE),
    ));
    if let Some(v) = ratio
        && v > 0.002
    {
        glow_line(
            p,
            arc_points(c, r, start, start + sweep * v.clamp(0.0, 1.0)),
            5.0,
            color,
        );
    }
    p.text(c, Align2::CENTER_CENTER, text, big(size * 0.26), TEXT);
}

// ------------------------------------------------------------------ ship

/// Our own generic fighter, top view, in a unit box (-1..1), nose up.
const TOP_VIEW: &[(f32, f32)] = &[
    (0.0, -1.0),
    (0.07, -0.72),
    (0.1, -0.35),
    (0.16, -0.18),
    (0.62, 0.12),
    (0.7, 0.26),
    (0.28, 0.24),
    (0.3, 0.62),
    (0.4, 0.78),
    (0.4, 0.9),
    (0.14, 0.86),
    (0.1, 0.96),
    (-0.1, 0.96),
    (-0.14, 0.86),
    (-0.4, 0.9),
    (-0.4, 0.78),
    (-0.3, 0.62),
    (-0.28, 0.24),
    (-0.7, 0.26),
    (-0.62, 0.12),
    (-0.16, -0.18),
    (-0.1, -0.35),
    (-0.07, -0.72),
];

/// Side view, nose right.
const SIDE_VIEW: &[(f32, f32)] = &[
    (1.0, 0.06),
    (0.75, -0.02),
    (0.45, -0.1),
    (0.2, -0.16),
    (-0.1, -0.16),
    (-0.45, -0.12),
    (-0.6, -0.42),
    (-0.78, -0.44),
    (-0.82, -0.1),
    (-0.95, -0.06),
    (-0.95, 0.1),
    (-0.6, 0.12),
    (0.4, 0.12),
    (0.8, 0.1),
];

fn outline(painter: &egui::Painter, center: Pos2, scale: Vec2, pts: &[(f32, f32)], color: Color32) {
    let mapped: Vec<Pos2> = pts
        .iter()
        .map(|(x, y)| center + vec2(x * scale.x, y * scale.y))
        .collect();
    painter.add(Shape::closed_line(
        mapped.clone(),
        Stroke::new(5.0, color.gamma_multiply(0.12)),
    ));
    painter.add(Shape::closed_line(mapped, Stroke::new(1.6, color)));
}

/// Segmented shield arc around `center` from `a0` to `a1`: lit by `level`.
fn shield_arc(painter: &egui::Painter, center: Pos2, r: f32, a0: f32, a1: f32, level: Option<f32>) {
    let segs = 14;
    let gap = 0.025;
    for i in 0..segs {
        let s0 = a0 + (a1 - a0) * i as f32 / segs as f32 + gap;
        let s1 = a0 + (a1 - a0) * (i + 1) as f32 / segs as f32 - gap;
        let col = match level {
            Some(l) if (i as f32 + 0.5) / segs as f32 <= l.max(0.02) * 1.0 + 0.0 => {
                if l < 0.25 {
                    BAD
                } else if l < 0.5 {
                    WARN
                } else {
                    GLOW
                }
            }
            Some(_) => LINE_STRONG,
            None => LINE,
        };
        painter.add(Shape::line(
            arc_points(center, r, s0, s1),
            Stroke::new(9.0, col),
        ));
    }
}

/// Top view with four shield faces (front, rear, left, right) and labels.
pub fn ship_top(ui: &mut egui::Ui, rect: Rect, faces: &[f32], labels: [&str; 4]) {
    let p = ui.painter_at(rect);
    let c = rect.center();
    let r = rect.height().min(rect.width()) * 0.44;
    let face = |i: usize| faces.get(i).copied();
    let q = PI / 4.0;
    // Front: top arc; rear: bottom; left; right (screen angles, y down).
    shield_arc(
        &p,
        c,
        r,
        -PI / 2.0 - q + 0.05,
        -PI / 2.0 + q - 0.05,
        face(0),
    );
    shield_arc(&p, c, r, PI / 2.0 - q + 0.05, PI / 2.0 + q - 0.05, face(1));
    shield_arc(&p, c, r, PI - q + 0.05, PI + q - 0.05, face(2));
    shield_arc(&p, c, r, -q + 0.05, q - 0.05, face(3));
    p.circle_stroke(c, r * 0.82, Stroke::new(1.0, LINE));
    outline(&p, c, vec2(r * 0.68, r * 0.68), TOP_VIEW, GLOW);
    let f = FontId::proportional(12.0);
    p.text(
        c + vec2(0.0, -r * 0.92),
        Align2::CENTER_CENTER,
        labels[0],
        f.clone(),
        TEXT,
    );
    p.text(
        c + vec2(0.0, r * 0.92),
        Align2::CENTER_CENTER,
        labels[1],
        f.clone(),
        TEXT,
    );
    p.text(
        c + vec2(-r * 0.92, 0.0),
        Align2::CENTER_CENTER,
        labels[2],
        f.clone(),
        TEXT,
    );
    p.text(
        c + vec2(r * 0.92, 0.0),
        Align2::CENTER_CENTER,
        labels[3],
        f,
        TEXT,
    );
}

/// Side view with the overall shield level above and below.
pub fn ship_side(ui: &mut egui::Ui, rect: Rect, level: Option<f32>, labels: [&str; 2]) {
    let p = ui.painter_at(rect);
    let c = rect.center();
    let rx = rect.width() * 0.44;
    let ry = rect.height() * 0.42;
    // Elliptic arcs: scale a circle arc.
    for (a0, a1) in [(-PI + 0.35, -0.35), (0.35, PI - 0.35)] {
        let segs = 18;
        for i in 0..segs {
            let s0 = a0 + (a1 - a0) * i as f32 / segs as f32 + 0.02;
            let s1 = a0 + (a1 - a0) * (i + 1) as f32 / segs as f32 - 0.02;
            let pts: Vec<Pos2> = arc_points(Pos2::ZERO, 1.0, s0, s1)
                .into_iter()
                .map(|q| c + vec2(q.x * rx, q.y * ry))
                .collect();
            let lit = level.is_some_and(|l| (i as f32 + 0.5) / segs as f32 <= l);
            let col = match level {
                Some(l) if lit => {
                    if l < 0.25 {
                        BAD
                    } else if l < 0.5 {
                        WARN
                    } else {
                        GLOW
                    }
                }
                Some(_) => LINE_STRONG,
                None => LINE,
            };
            p.add(Shape::line(pts, Stroke::new(8.0, col)));
        }
    }
    outline(&p, c, vec2(rx * 0.78, ry * 0.9), SIDE_VIEW, GLOW);
    let f = FontId::proportional(12.0);
    p.text(
        c + vec2(0.0, -ry * 1.12),
        Align2::CENTER_CENTER,
        labels[0],
        f.clone(),
        TEXT,
    );
    p.text(
        c + vec2(0.0, ry * 1.12),
        Align2::CENTER_CENTER,
        labels[1],
        f,
        TEXT,
    );
}

/// A square MFD bezel button; lit when `enabled`. Returns the response for clicks.
pub fn mfd_button(ui: &mut egui::Ui, pos: Pos2, enabled: bool) -> Response {
    let rect = Rect::from_center_size(pos, vec2(40.0, 40.0));
    let resp = ui.allocate_rect(
        rect,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    p.rect_filled(rect.expand(3.0), 4.0, Color32::from_rgb(0x1a, 0x22, 0x2b));
    let face = if !enabled {
        Color32::from_rgb(0x6a, 0x72, 0x7a)
    } else if resp.is_pointer_button_down_on() {
        Color32::from_rgb(0x9f, 0xb4, 0xc4)
    } else if resp.hovered() {
        Color32::from_rgb(0xf0, 0xf6, 0xfa)
    } else {
        Color32::from_rgb(0xd5, 0xe1, 0xe8)
    };
    p.rect_filled(rect, 3.0, face);
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, Color32::from_rgb(0x3a, 0x45, 0x50)),
        StrokeKind::Inside,
    );
    resp
}

/// Annunciator tile: framed caption, amber/red/green by state, flashing when asked.
#[derive(Clone, Copy, PartialEq)]
pub enum Lamp {
    Off,
    Advisory,
    Caution,
    Warning,
}

#[allow(clippy::too_many_arguments)]
pub fn annunciator(
    ui: &mut egui::Ui,
    size: Vec2,
    text: &str,
    sub: &str,
    lamp: Lamp,
    flashing: bool,
    clickable: bool,
    t: f64,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if clickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let on = !flashing || (t * 2.5).fract() < 0.6;
    let color = match lamp {
        Lamp::Off => LINE_STRONG,
        Lamp::Advisory => OK,
        Lamp::Caution => WARN,
        Lamp::Warning => BAD,
    };
    let lit = lamp != Lamp::Off && on;
    p.rect_filled(
        rect,
        3.0,
        if lit {
            color.gamma_multiply(0.12)
        } else {
            PANEL_2
        },
    );
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(if lit { 2.0 } else { 1.0 }, if lit { color } else { LINE }),
        StrokeKind::Inside,
    );
    if lit {
        p.rect_stroke(
            rect.expand(2.0),
            4.0,
            Stroke::new(3.0, color.gamma_multiply(0.15)),
            StrokeKind::Outside,
        );
    }
    let tc = if lit { TEXT } else { MUTED.gamma_multiply(0.7) };
    if sub.is_empty() {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.5),
            tc,
        );
    } else {
        p.text(
            rect.center() - vec2(0.0, 6.0),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.0),
            tc,
        );
        p.text(
            rect.center() + vec2(0.0, 8.0),
            Align2::CENTER_CENTER,
            sub,
            FontId::proportional(9.5),
            tc.gamma_multiply(0.8),
        );
    }
    if clickable && resp.hovered() {
        p.rect_stroke(rect, 3.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    }
    resp
}

/// Pill switch like the POWER panel's (lit blue when on). Returns the click response.
pub fn power_switch(ui: &mut egui::Ui, on: Option<bool>, enabled: bool) -> Response {
    let size = vec2(64.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let lit = on == Some(true);
    if lit {
        p.rect_filled(rect.expand(3.0), 16.0, GLOW.gamma_multiply(0.12));
    }
    p.rect_filled(rect, 13.0, BG_DEEP);
    p.rect_stroke(
        rect,
        13.0,
        Stroke::new(1.5, if lit { GLOW } else { LINE_STRONG }),
        StrokeKind::Inside,
    );
    let x = if lit {
        rect.right() - 13.0
    } else {
        rect.left() + 13.0
    };
    let knob = pos2(x, rect.center().y);
    p.circle_filled(
        knob,
        8.5,
        if lit {
            GLOW
        } else if on.is_none() {
            LINE
        } else {
            MUTED.gamma_multiply(0.5)
        },
    );
    if lit {
        p.circle_filled(knob, 4.0, Color32::WHITE);
    }
    if enabled && resp.hovered() {
        p.rect_stroke(
            rect.expand(1.0),
            14.0,
            Stroke::new(1.0, ACCENT),
            StrokeKind::Outside,
        );
    }
    resp
}

/// Slanted, framed action button (LANDING/DOCKING, EMERGENCY). `progress` 0..1 draws the
/// hold-to-activate fill.
pub fn slant_button(
    ui: &mut egui::Ui,
    size: Vec2,
    title: &str,
    sub: &str,
    color: Color32,
    enabled: bool,
    progress: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let p = ui.painter();
    let k = 8.0;
    let pts = vec![
        rect.left_top() + vec2(k, 0.0),
        rect.right_top(),
        rect.right_bottom() - vec2(k, 0.0),
        rect.left_bottom(),
    ];
    let fill = if enabled {
        color.gamma_multiply(0.10)
    } else {
        PANEL_2
    };
    p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    if progress > 0.0 {
        let w = rect.width() * progress.clamp(0.0, 1.0);
        let r = Rect::from_min_size(rect.min, vec2(w, rect.height()));
        p.with_clip_rect(r).add(Shape::convex_polygon(
            pts.clone(),
            color.gamma_multiply(0.45),
            Stroke::NONE,
        ));
    }
    let stroke_col = if !enabled {
        LINE
    } else if resp.hovered() {
        color
    } else {
        color.gamma_multiply(0.7)
    };
    p.add(Shape::closed_line(pts, Stroke::new(1.5, stroke_col)));
    let tc = if enabled {
        TEXT
    } else {
        MUTED.gamma_multiply(0.6)
    };
    p.text(
        rect.center() - vec2(0.0, 7.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(13.5),
        tc,
    );
    p.text(
        rect.center() + vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        sub,
        FontId::proportional(10.0),
        MUTED,
    );
    resp
}

/// Compass tape for heading.
pub fn compass(ui: &mut egui::Ui, height: f32, heading: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 3.0, BG_DEEP);
    let Some(h) = heading else {
        p.text(rect.center(), Align2::CENTER_CENTER, "—", big(16.0), MUTED);
        return;
    };
    let span = 120.0;
    let px = rect.width() / span;
    let start = (h - span / 2.0).floor() as i32;
    for d in start..=(start + span as i32 + 1) {
        let x = rect.center().x + (d as f32 - h) * px;
        let deg = d.rem_euclid(360);
        if deg % 5 != 0 {
            continue;
        }
        let long = deg % 15 == 0;
        p.line_segment(
            [
                pos2(x, rect.bottom()),
                pos2(x, rect.bottom() - if long { 12.0 } else { 6.0 }),
            ],
            Stroke::new(1.0, if long { TEXT } else { MUTED }),
        );
        if deg % 30 == 0 {
            let label = match deg {
                0 => "N".to_string(),
                90 => "E".to_string(),
                180 => "S".to_string(),
                270 => "W".to_string(),
                x => format!("{x}"),
            };
            p.text(
                pos2(x, rect.top() + 10.0),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                TEXT,
            );
        }
    }
    let c = rect.center_top();
    p.add(Shape::convex_polygon(
        vec![c + vec2(-6.0, 0.0), c + vec2(6.0, 0.0), c + vec2(0.0, 8.0)],
        GLOW,
        Stroke::NONE,
    ));
    p.text(
        rect.center() + vec2(0.0, 4.0),
        Align2::CENTER_CENTER,
        format!("{:03.0}°", h.rem_euclid(360.0)),
        big(15.0),
        GLOW,
    );
}

/// A small radial gauge with ticks (G load, speed): `t` 0..1.
pub fn radial(ui: &mut egui::Ui, size: f32, t: Option<f32>, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
    let size = size.min(rect.width());
    let c = rect.center() + vec2(0.0, size * 0.08);
    let r = size * 0.42;
    let p = ui.painter();
    let start = PI * 0.8;
    let sweep = PI * 1.4;
    for i in 0..=20 {
        let a = start + sweep * i as f32 / 20.0;
        let inner = if i % 5 == 0 { r * 0.8 } else { r * 0.88 };
        p.line_segment(
            [
                c + vec2(a.cos(), a.sin()) * inner,
                c + vec2(a.cos(), a.sin()) * r,
            ],
            Stroke::new(1.0, MUTED),
        );
    }
    if let Some(t) = t {
        let a = start + sweep * t.clamp(0.0, 1.0);
        glow_line(p, arc_points(c, r + 4.0, start, a), 3.0, color);
        p.line_segment(
            [c, c + vec2(a.cos(), a.sin()) * r * 0.85],
            Stroke::new(2.0, color),
        );
        p.circle_filled(c, 4.0, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_has_one_zone() {
        for part in BodyPart::ALL {
            assert_eq!(ZONES.iter().filter(|z| **z == part).count(), 1, "{part:?}");
        }
        assert_eq!(zone_part(0), None);
        assert_eq!(zone_part(3), Some(BodyPart::RightArm));
        assert_eq!(zone_part(7), None);
    }

    #[test]
    fn zone_map_matches_figure() {
        let fig = image::load_from_memory(include_bytes!("../../../assets/body/male.png"))
            .unwrap()
            .to_rgba8();
        let map = image::load_from_memory(include_bytes!("../../../assets/body/male_zones.png"))
            .unwrap()
            .to_luma8();
        assert_eq!(fig.dimensions(), map.dimensions());
        let mut seen = [0usize; 7];
        for (f, z) in fig.pixels().zip(map.pixels()) {
            let z = z.0[0] as usize;
            assert!(z < 7, "zone id {z}");
            assert!(f.0[3] == 0 || z > 0, "a visible pixel without a zone");
            seen[z] += 1;
        }
        assert!(seen[1..].iter().all(|n| *n > 1000), "{seen:?}");
    }

    /// Hovering the figure reports the body part under the pointer (headless egui frames).
    #[test]
    fn hover_finds_body_part() {
        let ctx = egui::Context::default();
        let hover = |pos: Pos2| {
            let mut found = None;
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 1000.0))),
                    events: vec![egui::Event::PointerMoved(pos)],
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    found = body_figure(ui, 900.0, Some(1.0), None, 70.0, 0.0).1;
                });
                out.textures_delta.clear();
            }
            found
        };
        // The figure (318 x 899 px) is fitted into the 900 px tall widget; find where it lands
        // by probing the middle of the head and of each limb in image coordinates.
        let probe = |x: f32, y: f32| {
            // Widget: full width, 900 tall; frame shrunk by 10; area starts 16 px further right.
            let area = Rect::from_min_max(pos2(26.0, 10.0), pos2(390.0, 890.0));
            let s = (area.width() / 318.0).min(area.height() / 899.0);
            let img = Rect::from_center_size(area.center(), vec2(318.0, 899.0) * s);
            hover(pos2(img.left() + x * s, img.top() + y * s))
        };
        assert_eq!(probe(159.0, 60.0), Some(BodyPart::Head));
        assert_eq!(probe(159.0, 300.0), Some(BodyPart::Torso));
        assert_eq!(probe(40.0, 380.0), Some(BodyPart::RightArm));
        assert_eq!(probe(285.0, 380.0), Some(BodyPart::LeftArm));
        assert_eq!(probe(80.0, 700.0), Some(BodyPart::RightLeg));
        assert_eq!(probe(240.0, 700.0), Some(BodyPart::LeftLeg));
        assert_eq!(probe(159.0, 700.0), None);
    }

    #[test]
    fn injury_colors() {
        assert_eq!(injury_color(Injury::None), None);
        assert_eq!(injury_color(Injury::Minor), Some(WARN));
        assert_eq!(injury_color(Injury::Severe), Some(BAD));
    }
}
