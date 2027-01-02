//! HUD widgets drawn with egui's painter: arc gauges, bars, the biometrics figure, ship
//! silhouettes with shield arcs, MFD buttons, annunciator tiles. Everything uses the launcher
//! palette from sc-ui; the drawings are our own (no game assets).

use egui::{
    Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Vec2, pos2,
    vec2,
};
use sc_ui::{Skinned as _, col};
use scmon_model::{BodyPart, BodyParts, Injury};

use crate::glass::glass;

/// Points along an arc (angles in radians, 0 = right, clockwise on screen).
pub fn arc_points(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = ((to - from).abs() * r / 3.0).clamp(8.0, 160.0) as usize;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// A line with a soft glow under it.
pub fn glow_line(painter: &egui::Painter, pts: Vec<Pos2>, width: f32, color: Color32) {
    painter.add(Shape::line(
        pts.clone(),
        Stroke::new(width * 3.0, color.gamma_multiply(0.12)),
    ));
    painter.add(Shape::line(pts, Stroke::new(width, color)));
}

/// The color of an injury tier: amber, orange, red. `None` for no injury.
pub fn injury_color(injury: Injury) -> Option<Color32> {
    match injury {
        Injury::None => None,
        Injury::Minor => Some(col::warn()),
        Injury::Moderate => Some(col::warn().lerp_to_gamma(col::bad(), 0.5)),
        Injury::Severe => Some(col::bad()),
    }
}

/// The body figure drawn in `rect`, which `resp` senses; returns the body part under the pointer.
pub fn body_figure_in(
    ui: &egui::Ui,
    rect: Rect,
    resp: &Response,
    health: Option<f32>,
    injuries: Option<&BodyParts>,
    bpm: f32,
    t: f64,
) -> Option<BodyPart> {
    let p = ui.painter_at(rect);
    let fr = rect.shrink(10.0);

    // Dot grid, frame corners, scale and scan line.
    let step = 14.0;
    let mut y = fr.top() + step / 2.0;
    while y < fr.bottom() {
        let mut x = fr.left() + step / 2.0;
        while x < fr.right() {
            p.circle_filled(pos2(x, y), 0.8, col::line_strong().gamma_multiply(0.6));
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
        p.line_segment([c, c + vec2(k * dx, 0.0)], Stroke::new(1.5, col::accent()));
        p.line_segment([c, c + vec2(0.0, k * dy)], Stroke::new(1.5, col::accent()));
    }
    for i in 0..=20 {
        let y = fr.top() + fr.height() * i as f32 / 20.0;
        let len = if i % 5 == 0 { 8.0 } else { 4.0 };
        p.line_segment(
            [pos2(fr.left() + 4.0, y), pos2(fr.left() + 4.0 + len, y)],
            Stroke::new(1.0, col::line_strong()),
        );
    }
    let sy = fr.top() + fr.height() * ((t * 0.25).fract() as f32);
    p.line_segment(
        [pos2(fr.left() + 16.0, sy), pos2(fr.right() - 4.0, sy)],
        Stroke::new(1.0, col::glow().gamma_multiply(0.25)),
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
                // The art is blue: another skin tints the white mask with its own glow.
                let (tex, tint) = if sc_ui::skin::current().id == sc_ui::skin::DEFAULT.id {
                    (zone.color.id(), Color32::WHITE)
                } else {
                    (zone.mono.id(), col::glow().gamma_multiply(0.75))
                };
                p.image(tex, img, uv, tint);
                p.image(
                    tex,
                    img,
                    uv,
                    additive(tint.gamma_multiply(0.25 + 0.25 * pulse)),
                );
            }
            // Low overall health: amber or red.
            (None, Some(h)) => {
                let c = if h < 0.25 { col::bad() } else { col::warn() };
                p.image(zone.mono.id(), img, uv, c.gamma_multiply(0.8 + 0.2 * pulse));
            }
            (None, None) => {
                p.image(zone.mono.id(), img, uv, col::muted().gamma_multiply(0.6));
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

    if let Some(injuries) = injuries {
        injury_labels(&p, fr, img, &tex.middles, injuries, throb);
    }

    // The body part under the pointer, from the zone map.
    resp.hover_pos()
        .filter(|pos| img.contains(*pos))
        .and_then(|pos| {
            let x = (((pos.x - img.left()) / scale) as usize).min(iw - 1);
            let y = (((pos.y - img.top()) / scale) as usize).min(ih - 1);
            zone_part(tex.map[y * iw + x])
        })
}

/// The name and the tier of each injury in a box beside the figure (`img`, in `frame`), led by a
/// line from a ring on the part. `middles`: where the parts are, as fractions of the figure.
fn injury_labels(
    p: &egui::Painter,
    frame: Rect,
    img: Rect,
    middles: &[Vec2; 6],
    injuries: &BodyParts,
    throb: f32,
) {
    let fs = (frame.height() * 0.03)
        .min(frame.width() * 0.05)
        .clamp(6.0, 20.0);
    let pad = vec2(fs * 0.6, fs * 0.35);
    let gap = fs * 0.4;
    // Where the last box of each side ends.
    let mut ends = [frame.top(); 2];
    // Each side from the top down, a box where the figure leaves room: by the head, under the hands.
    for (part, name, right, y) in [
        (BodyPart::Head, "HEAD", true, 0.0),
        (BodyPart::LeftArm, "LEFT ARM", true, 0.1),
        (BodyPart::Torso, "TORSO", true, 0.58),
        (BodyPart::LeftLeg, "LEFT LEG", true, 0.72),
        (BodyPart::RightArm, "RIGHT ARM", false, 0.1),
        (BodyPart::RightLeg, "RIGHT LEG", false, 0.72),
    ] {
        let (tier, color) = match injuries.get(part) {
            Injury::None => continue,
            i @ Injury::Minor => ("INJURY T3", injury_color(i)),
            i @ Injury::Moderate => ("INJURY T2", injury_color(i)),
            i @ Injury::Severe => ("INJURY T1", injury_color(i)),
        };
        let color = color.unwrap_or(col::text());
        let i = BodyPart::ALL.iter().position(|b| *b == part).unwrap_or(0);
        let at = img.min + middles[i] * img.size();
        let text = |t: &str, c| p.layout_no_wrap(t.into(), FontId::proportional(fs), c);
        let (name, tier) = (text(name, col::text()), text(tier, color));
        let size = vec2(
            name.size().x.max(tier.size().x),
            name.size().y + tier.size().y,
        ) + pad * 2.0;
        let end = &mut ends[usize::from(right)];
        let top = (img.top() + img.height() * y).max(*end);
        *end = top + size.y + gap;
        let left = if right {
            frame.right() - size.x - 3.0
        } else {
            frame.left() + 3.0
        };
        let b = Rect::from_min_size(pos2(left, top), size);

        let w = (fs * 0.11).max(1.0);
        let r = fs * 0.85;
        let to = b.clamp(at);
        let d = (to - at).normalized();
        if (to - at).length() > r {
            p.line_segment([at + d * r, to], Stroke::new(w, color));
        }
        let ring = if injuries.get(part) == Injury::Severe {
            0.5 + 0.5 * throb
        } else {
            1.0
        };
        p.circle_stroke(at, r, Stroke::new(w * 1.6, color.gamma_multiply(ring)));
        p.circle_filled(at, r * 0.3, color);
        p.skin_fill(b, 2.0, col::deep().gamma_multiply(0.9));
        p.skin_frame(b, 2.0, Stroke::new(w, color), StrokeKind::Inside);
        let mut y = b.top() + pad.y;
        for (g, c) in [(name, col::text()), (tier, color)] {
            let size = g.size();
            p.galley(pos2(b.center().x - size.x / 2.0, y), g, c);
            y += size.y;
        }
    }
}

/// The middle of a zone as fractions of the map: of the row in its middle, so it is surely on it.
fn middle(map: &[u8], [w, h]: [usize; 2], zone: u8) -> Vec2 {
    let mean = |it: &mut dyn Iterator<Item = usize>| {
        let (n, sum) = it.fold((0usize, 0usize), |(n, sum), v| (n + 1, sum + v));
        sum / n.max(1)
    };
    let inside = map.iter().enumerate().filter(|(_, z)| **z == zone);
    let y = mean(&mut inside.map(|(i, _)| i / w));
    let row = map[y * w..(y + 1) * w].iter().enumerate();
    let x = mean(&mut row.filter(|(_, z)| **z == zone).map(|(x, _)| x));
    vec2(x as f32 / w as f32, y as f32 / h as f32)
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
    /// The middle of each part, in the same order.
    middles: [Vec2; 6],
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
    let middles = BodyPart::ALL.map(|part| {
        let zone = ZONES.iter().position(|z| *z == part).unwrap_or(0);
        middle(&map, size, zone as u8 + 1)
    });
    let t = BodyTextures {
        size,
        zones,
        middles,
        map: map.into_raw().into(),
    };
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Annunciator tile: framed caption, amber/red/green by state, flashing when asked.
#[derive(Clone, Copy, PartialEq)]
pub enum Lamp {
    Off,
    Advisory,
    Caution,
    Warning,
    /// The game says nothing of it.
    Unknown,
}

impl Lamp {
    fn color(self) -> Option<Color32> {
        match self {
            Lamp::Off | Lamp::Unknown => None,
            Lamp::Advisory => Some(col::ok()),
            Lamp::Caution => Some(col::warn()),
            Lamp::Warning => Some(col::bad()),
        }
    }
}

/// How bright something lit is: a flashing one is nearly dark part of the time.
fn brightness(flashing: bool, t: f64) -> f32 {
    if !flashing || (t * 2.5).fract() < 0.6 {
        1.0
    } else {
        0.28
    }
}

/// An annunciator's glass in `rect`; returns the color of its text.
fn lamp_frame(p: &egui::Painter, rect: Rect, lamp: Lamp, flashing: bool, t: f64) -> Color32 {
    let lit = lamp.color().map(|c| (c, brightness(flashing, t)));
    glass(p, rect, 3.0, lit)
}

/// A button's frame and fill in `rect`; true when what it switches is on.
fn button_frame(p: &egui::Painter, rect: Rect, lamp: Lamp, clickable: bool) -> bool {
    let Some(color) = lamp.color() else {
        p.skin_fill(rect, 3.0, col::panel_2());
        let edge = if clickable {
            col::line_strong()
        } else {
            col::line()
        };
        p.skin_frame(rect, 3.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        return false;
    };
    p.skin_fill(rect, 3.0, color.gamma_multiply(0.12));
    p.skin_frame(rect, 3.0, Stroke::new(2.0, color), StrokeKind::Inside);
    p.skin_frame(
        rect.expand(2.0),
        4.0,
        Stroke::new(3.0, color.gamma_multiply(0.15)),
        StrokeKind::Outside,
    );
    true
}

/// `p`, faint for a lamp nothing is known of.
fn lamp_painter(p: &egui::Painter, lamp: Lamp) -> egui::Painter {
    let mut p = p.clone();
    if lamp == Lamp::Unknown {
        p.multiply_opacity(0.4);
    }
    p
}

/// An annunciator drawn with a painter (no interaction): `text` centred at `size`.
pub fn lamp(
    p: &egui::Painter,
    rect: Rect,
    text: &str,
    size: f32,
    lamp: Lamp,
    flashing: bool,
    t: f64,
) {
    let p = lamp_painter(p, lamp);
    let tc = lamp_frame(&p, rect, lamp, flashing, t);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        tc,
    );
}

/// The landing gear, our own drawing: a strut with a brace and a fork over a wheel. `side`:
/// of the square it fills.
fn gear_icon(p: &egui::Painter, middle: Pos2, side: f32, color: Color32) {
    let at = |x: f32, y: f32| middle + vec2(x, y) * side;
    let line = Stroke::new((side * 0.06).max(1.2), color);
    let path = |points: Vec<Pos2>| {
        p.add(egui::Shape::line(points, line));
    };
    let wheel = 0.21;
    // The tyre, open where the fork comes down in front of it.
    let tyre = (0..=28).map(|i| {
        let a = (-62.0 + 304.0 * i as f32 / 28.0_f32).to_radians();
        at(0.27 * a.cos(), wheel + 0.27 * a.sin())
    });
    path(tyre.collect());
    p.circle_stroke(at(0.0, wheel), side * 0.07, line);
    path(vec![
        at(-0.05, wheel - 0.06),
        at(-0.12, -0.14),
        at(0.12, -0.14),
        at(0.05, wheel - 0.06),
    ]);
    path(vec![at(0.0, -0.14), at(0.0, -0.46)]);
    path(vec![at(-0.13, -0.48), at(0.13, -0.48)]);
    path(vec![at(0.0, -0.40), at(-0.27, -0.16)]);
}

/// Docking, our own drawing: two ships with their panels, nose to nose, one calling the other.
fn docking_icon(p: &egui::Painter, middle: Pos2, side: f32, color: Color32) {
    let line = Stroke::new((side * 0.055).max(1.1), color);
    for turn in [45.0_f32, 225.0] {
        let turn = egui::emath::Rot2::from_angle(turn.to_radians());
        // x towards the other one, from the middle between them.
        let at = |x: f32, y: f32| middle + turn * vec2(x, y) * side;
        let boxed = |x: [f32; 2], y: [f32; 2]| {
            let corners = [(0, 0), (1, 0), (1, 1), (0, 1)];
            let corners = corners.map(|(i, j)| at(x[i], y[j])).to_vec();
            p.add(egui::Shape::closed_line(corners, line));
        };
        boxed([-0.50, -0.22], [-0.09, 0.09]);
        for y in [-1.0, 1.0] {
            p.line_segment([at(-0.36, 0.09 * y), at(-0.36, 0.18 * y)], line);
            boxed([-0.44, -0.28], [0.18 * y, 0.34 * y]);
        }
        p.line_segment([at(-0.16, -0.06), at(-0.16, 0.06)], line);
    }
    let turn = egui::emath::Rot2::from_angle(45.0_f32.to_radians());
    for r in [0.11, 0.21] {
        let arc = (0..=8).map(|i| {
            let a = (-42.0 + 84.0 * i as f32 / 8.0_f32).to_radians();
            middle + turn * vec2(-0.14 + r * a.cos(), r * a.sin()) * side
        });
        p.add(egui::Shape::line(arc.collect(), line));
    }
}

/// The picture of a ship's button by its caption; the warning lamps have none.
fn button_icon(text: &str, sub: &str) -> Option<&'static str> {
    use sc_ui::icon;
    Some(match (text, sub) {
        ("FLIGHT", _) => icon::AIRPLANE_TILT,
        ("POWER", _) => icon::POWER,
        ("ENGINES", _) => icon::ROCKET,
        ("SHIELDS", _) => icon::SHIELD_CHECKERED,
        ("WEAPONS", _) => icon::CROSSHAIR,
        ("GEAR", _) => icon::TIRE,
        ("LIGHTS", _) => icon::HEADLIGHTS,
        ("QUANTUM", _) => icon::SHOOTING_STAR,
        ("REQUEST", "LANDING") => icon::AIRPLANE_LANDING,
        ("REQUEST", "DOCKING") => icon::PLUGS,
        ("REQUEST", "LOADING") => icon::PACKAGE,
        ("DOORS", "UNLOCKED") => icon::LOCK_OPEN,
        ("DOORS", "LOCKED" | "LOCK / UNLOCK") => icon::LOCK,
        ("DOORS", "OPEN") => icon::DOOR_OPEN,
        ("DOORS", _) => icon::DOOR,
        _ => return None,
    })
}

/// `size`, or what makes `text` fit into `room`; below `least` nobody reads it.
fn fitted(p: &egui::Painter, text: &str, size: f32, room: f32, least: f32) -> f32 {
    let font = FontId::proportional(size);
    let g = p.layout_no_wrap(text.to_owned(), font, col::text());
    (size * (room.max(1.0) / g.size().x.max(1.0)).min(1.0)).max(least)
}

/// The size of the small label on a button of `size`, the same on every kind of button.
pub fn label_size(p: &egui::Painter, size: Vec2, text: &str) -> f32 {
    // Close to the sides, so that the longest ones are no smaller than the others.
    fitted(p, text, (size.y * 0.12).clamp(9.5, 14.0), size.x - 2.0, 7.0)
}

/// How much larger than usual a button's main text is: a tablet's tall ones have larger text,
/// narrow ones only what fits.
fn caption_scale(p: &egui::Painter, size: Vec2, text: &str) -> f32 {
    let tall = (size.y / 64.0).clamp(1.0, 1.5);
    fitted(p, text, 12.5 * tall, size.x - 8.0, 7.5) / 12.5
}

/// A button of the ship (those have a picture) or a warning lamp.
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
    let icon = button_icon(text, sub);
    let p = &lamp_painter(ui.painter(), lamp);
    let tc = if icon.is_some() {
        let lit = button_frame(p, rect, lamp, clickable);
        // One that does nothing now is faint, so that the others are seen to work.
        if lit {
            col::text()
        } else if clickable {
            col::text().lerp_to_gamma(col::muted(), 0.3)
        } else {
            col::muted().gamma_multiply(0.5)
        }
    } else {
        lamp_frame(p, rect, lamp, flashing, t)
    };
    let k = caption_scale(p, size, text);
    let small = label_size(p, size, sub);
    let mut middle = rect.center();
    if let Some(glyph) = icon {
        let beside = size.y < 34.0 && size.x >= 110.0 && !sub.is_empty();
        let width = |text: &str, size: f32| {
            let font = FontId::proportional(size);
            p.layout_no_wrap(text.to_owned(), font, tc).size().x
        };
        let (main, more) = (width(text, 12.5 * k), width(sub, small));
        let wide = if beside {
            main + 6.0 + more
        } else {
            main.max(more)
        };
        // Over the text where there is room for it, else before it, else none.
        let over = size.y >= 58.0;
        let side = match over {
            true => (size.y * 0.36).min(size.x * 0.4),
            false => (size.y * 0.5).clamp(14.0, 22.0),
        };
        let at = if over {
            let lines = if sub.is_empty() { 13.0 } else { 26.0 } * k;
            let top = middle.y - (side + 3.0 + lines) / 2.0;
            middle.y = top + side + 3.0 + lines / 2.0;
            Some(pos2(middle.x, top + side / 2.0))
        } else if size.x >= 100.0 && wide + side + 6.0 + 12.0 <= size.x {
            let left = middle.x - (side + 6.0 + wide) / 2.0;
            middle.x = left + side + 6.0 + wide / 2.0;
            Some(pos2(left + side / 2.0, middle.y))
        } else {
            None
        };
        if let Some(at) = at.filter(|_| text == "GEAR") {
            gear_icon(p, at, side, tc);
        } else if let Some(at) = at.filter(|_| sub == "DOCKING") {
            docking_icon(p, at, side * 0.94, tc);
        } else if let Some(at) = at {
            p.text(
                at,
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(side),
                tc,
            );
        }
    }
    if sub.is_empty() {
        p.text(
            middle,
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.5 * k),
            tc,
        );
    } else if size.y < 34.0 && size.x >= 110.0 {
        // Too low for two lines: side by side.
        let main = p.layout_no_wrap(text.to_owned(), FontId::proportional(12.5), tc);
        let dim = tc.gamma_multiply(0.8);
        let more = p.layout_no_wrap(sub.to_owned(), FontId::proportional(10.0), dim);
        let left = middle.x - (main.size().x + 6.0 + more.size().x) / 2.0;
        let (main_w, main_h, more_h) = (main.size().x, main.size().y, more.size().y);
        p.galley(pos2(left, middle.y - main_h / 2.0), main, tc);
        p.galley(
            pos2(left + main_w + 6.0, middle.y - more_h / 2.0),
            more,
            dim,
        );
    } else {
        p.text(
            middle - vec2(0.0, 6.0 * k),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.0 * k),
            tc,
        );
        p.text(
            middle + vec2(0.0, 8.0 * k),
            Align2::CENTER_CENTER,
            sub,
            FontId::proportional(small),
            tc.gamma_multiply(0.8),
        );
    }
    if clickable && resp.hovered() {
        p.skin_frame(
            rect,
            3.0,
            Stroke::new(1.0, col::accent()),
            StrokeKind::Inside,
        );
    }
    resp
}

/// One of the ship's main systems: its switch and its warning lamp.
pub struct System {
    pub text: &'static str,
    pub lamp_text: &'static str,
    /// Switched on; `None`: the game says nothing of it.
    pub on: Option<bool>,
    pub lamp: Lamp,
}

/// The color of its picture and text: white while it is on, or that of its `fault`; amber is
/// darker while it is off, red never: a system that broke down is off too.
fn system_color(on: Option<bool>, fault: Lamp, clickable: bool) -> Color32 {
    match (on, fault.color()) {
        (Some(false), Some(c)) if fault != Lamp::Warning => col::panel_2().lerp_to_gamma(c, 0.55),
        (_, Some(c)) => c,
        (Some(true), None) => Color32::WHITE,
        _ if clickable => col::muted(),
        _ => col::muted().gamma_multiply(0.5),
    }
}

/// The switch of a system that tells its faults too: by its color, or on a lamp over it
/// (`own_lamp`). Nothing flashes here, whatever the game's lamp does.
pub fn system_button(
    ui: &mut egui::Ui,
    size: Vec2,
    s: &System,
    own_lamp: bool,
    clickable: bool,
) -> Response {
    let sense = match clickable {
        true => Sense::click(),
        false => Sense::hover(),
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let p = ui.painter();
    button_frame(p, rect, Lamp::Off, clickable);
    let mut room = rect;
    if own_lamp {
        let mut strip = rect.shrink(4.0);
        strip.set_height((size.y * 0.22).clamp(13.0, 40.0));
        let text = fitted(
            p,
            s.lamp_text,
            strip.height() * 0.6,
            strip.width() - 4.0,
            7.0,
        );
        lamp(p, strip, s.lamp_text, text, s.lamp, false, 0.0);
        room.min.y = strip.bottom();
    }
    let fault = if own_lamp { Lamp::Off } else { s.lamp };
    let color = system_color(s.on, fault, clickable);
    let font = FontId::proportional(12.5 * caption_scale(p, size, s.text));
    let text = p.layout_no_wrap(s.text.to_owned(), font, color);
    let (wide, high) = (text.size().x, text.size().y);
    // The picture over the text where there is room, else before it, else none.
    let over = (room.height() - high - 8.0)
        .min(size.y * 0.4)
        .min(size.x * 0.4);
    let beside = (room.height() * 0.5).clamp(14.0, 22.0);
    let mut middle = room.center();
    let icon = if over >= 18.0 {
        let top = middle.y - (over + 2.0 + high) / 2.0;
        middle.y = top + over + 2.0 + high / 2.0;
        Some((pos2(middle.x, top + over / 2.0), over))
    } else if beside + 6.0 + wide + 12.0 <= size.x {
        let left = middle.x - (beside + 6.0 + wide) / 2.0;
        middle.x = left + beside + 6.0 + wide / 2.0;
        Some((pos2(left + beside / 2.0, middle.y), beside))
    } else {
        None
    };
    if let Some(((at, side), glyph)) = icon.zip(button_icon(s.text, "")) {
        let font = FontId::proportional(side);
        p.text(at, Align2::CENTER_CENTER, glyph, font, color);
    }
    p.galley(middle - text.size() / 2.0, text, color);
    if clickable && resp.hovered() {
        let edge = Stroke::new(1.0, col::accent());
        p.skin_frame(rect, 3.0, edge, StrokeKind::Inside);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_is_white_while_on_and_has_the_color_of_its_fault() {
        let (none, warn, bad) = (Lamp::Off, Lamp::Caution, Lamp::Warning);
        assert_eq!(system_color(Some(true), none, true), Color32::WHITE);
        assert_eq!(system_color(Some(false), none, true), col::muted());
        assert_eq!(system_color(Some(true), warn, true), col::warn());
        assert_eq!(system_color(Some(true), bad, false), col::bad());
        assert_eq!(system_color(Some(false), bad, true), col::bad());
        // Off with a caution is neither of them.
        let off = system_color(Some(false), warn, true);
        assert!(off != col::warn() && off != col::muted());
        // Nothing known, nothing to press: faint.
        assert_ne!(system_color(None, none, false), col::muted());
    }

    #[test]
    fn captions_stay_inside_narrow_buttons() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let p = ui.painter();
            let inside = |text: &str, size: f32, w: f32| {
                let font = FontId::proportional(size);
                let g = p.layout_no_wrap(text.into(), font, Color32::WHITE);
                assert!(g.size().x <= w - 1.0, "{text} in {w}");
            };
            for (w, h) in [(80.0, 80.0), (70.0, 40.0), (80.0, 160.0)] {
                for text in ["DOORS", "REQUEST", "QUANTUM"] {
                    inside(text, 12.5 * caption_scale(p, vec2(w, h), text), w);
                }
                for text in ["LOCK / UNLOCK", "LANDING", "SALVAGE MODE"] {
                    inside(text, label_size(p, vec2(w, h), text), w);
                }
            }
            // All small labels of a button's usual size are alike.
            for text in [
                "LOCK / UNLOCK",
                "OPEN / CLOSE",
                "PORT LOCKS",
                "QUANTUM MODE",
            ] {
                let size = label_size(p, vec2(80.0, 80.0), text);
                assert!((size - 9.6).abs() < 0.01, "{text}: {size}");
            }
            // With room enough as before.
            assert_eq!(caption_scale(p, vec2(160.0, 80.0), "REQUEST"), 1.25);
            assert_eq!(caption_scale(p, vec2(160.0, 40.0), "REQUEST"), 1.0);
        });
        out.textures_delta.clear();
    }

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
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 900.0), Sense::hover());
                    found = body_figure_in(ui, rect, &resp, Some(1.0), None, 70.0, 0.0);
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
        assert_eq!(injury_color(Injury::Minor), Some(col::warn()));
        assert_eq!(injury_color(Injury::Severe), Some(col::bad()));
    }
}

/// A number that counts up or down to its new value instead of jumping (the wallet).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Count {
    /// The balance before the change: what the shown change is counted from.
    base: i64,
    /// The value on screen when this count started.
    from: i64,
    to: i64,
    start: f64,
}

/// What a counting number shows now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Counted {
    /// The value to draw this frame.
    pub value: i64,
    /// The change being counted (0 when there is none to show).
    pub delta: i64,
    /// 0 when the count starts, 1 when it reached the new value.
    pub progress: f32,
    /// How visible the change is: 1 while counting and for a moment after, then fading to 0.
    pub delta_alpha: f32,
}

/// How long the change stays after the count, and how long it fades.
const DELTA_HOLD: f64 = 1.5;
const DELTA_FADE: f64 = 0.5;

/// Seconds to count a change: longer for bigger ones, from 0.6 s to 1.6 s.
fn count_time(diff: i64) -> f64 {
    let digits = (diff.unsigned_abs().max(1) as f64).log10();
    (0.6 + digits * 0.15).min(1.6)
}

impl Count {
    fn at(&self, now: f64) -> Counted {
        let diff = self.to - self.from;
        let dur = count_time(diff);
        let t = ((now - self.start) / dur).clamp(0.0, 1.0);
        // Ease out: fast at first, slowing into the new value.
        let e = 1.0 - (1.0 - t).powi(3);
        let value = if t >= 1.0 {
            self.to
        } else {
            self.from + (diff as f64 * e).round() as i64
        };
        let after = now - self.start - dur;
        let delta_alpha = if diff == 0 || after > DELTA_HOLD + DELTA_FADE {
            0.0
        } else if after > DELTA_HOLD {
            (1.0 - (after - DELTA_HOLD) / DELTA_FADE) as f32
        } else {
            1.0
        };
        Counted {
            value,
            delta: if delta_alpha > 0.0 {
                self.to - self.base
            } else {
                0
            },
            progress: t as f32,
            delta_alpha,
        }
    }

    /// The count after the target became `target` at `now`: a new count from what is shown. A
    /// change that comes while the last one still counts adds to it (`+12,500`, then `+12,525`).
    fn retarget(self, target: i64, now: f64) -> Count {
        if self.to == target {
            return self;
        }
        let shown = self.at(now);
        Count {
            base: if shown.progress < 1.0 {
                self.base
            } else {
                self.to
            },
            from: shown.value,
            to: target,
            start: now,
        }
    }
}

/// Not drawn for longer than this (another page, no wallet): the value shows at once again, so
/// a change made meanwhile is not counted as new.
const COUNT_UNSEEN: f64 = 1.0;

/// The value to show for `target` under `id`: the first value shows at once, a change counts
/// to the new value (repainting until done).
pub fn counting(ctx: &egui::Context, id: egui::Id, target: i64) -> Counted {
    let now = ctx.input(|i| i.time);
    let seen_id = id.with("seen");
    let count = ctx.data_mut(|d| {
        let seen = d
            .get_temp::<f64>(seen_id)
            .is_some_and(|s| now - s <= COUNT_UNSEEN);
        let c = d.get_temp::<Count>(id).filter(|_| seen).map_or(
            Count {
                base: target,
                from: target,
                to: target,
                start: f64::NEG_INFINITY,
            },
            |c| c.retarget(target, now),
        );
        d.insert_temp(id, c);
        d.insert_temp(seen_id, now);
        c
    });
    let shown = count.at(now);
    if shown.delta_alpha > 0.0 {
        ctx.request_repaint();
    }
    shown
}

#[cfg(test)]
mod counting_tests {
    use super::*;

    #[test]
    fn counts_to_the_new_value() {
        let c = Count {
            base: 1_000,
            from: 1_000,
            to: 2_000,
            start: 10.0,
        };
        assert_eq!(c.at(10.0).value, 1_000);
        let mid = c.at(10.0 + count_time(1_000) / 2.0);
        assert!(mid.value > 1_500 && mid.value < 2_000, "{mid:?}");
        assert_eq!(mid.delta, 1_000);
        let done = c.at(10.0 + count_time(1_000));
        assert_eq!(
            (done.value, done.progress, done.delta_alpha),
            (2_000, 1.0, 1.0)
        );
        let gone = c.at(10.0 + count_time(1_000) + DELTA_HOLD + DELTA_FADE + 0.1);
        assert_eq!((gone.value, gone.delta, gone.delta_alpha), (2_000, 0, 0.0));
    }

    #[test]
    fn counts_down_and_retargets_from_what_is_shown() {
        let c = Count {
            base: 5_000,
            from: 5_000,
            to: 1_000,
            start: 0.0,
        };
        let half = count_time(-4_000) / 2.0;
        let shown = c.at(half).value;
        assert!(shown < 5_000 && shown > 1_000);
        let again = c.retarget(9_000, half);
        assert_eq!((again.from, again.to), (shown, 9_000));
        assert_eq!(again.at(half).value, shown);
        // The same target keeps the running count.
        assert_eq!(c.retarget(1_000, half), c);
    }

    #[test]
    fn a_change_during_the_count_adds_to_the_shown_one() {
        let c = Count {
            base: 1_000_000,
            from: 1_000_000,
            to: 1_012_500,
            start: 0.0,
        };
        let half = count_time(12_500) / 2.0;
        // A small income, then a small fee: the sum of the real changes, whatever is on screen.
        let more = c.retarget(1_012_525, half);
        assert_eq!(more.at(half).delta, 12_525);
        assert_eq!(more.at(half).value, c.at(half).value);
        assert_eq!(
            more.retarget(1_012_400, half + 0.1).at(half + 0.1).delta,
            12_400
        );
        // Once the count is over, the next change stands alone.
        let later = count_time(12_500) + 0.1;
        assert_eq!(c.retarget(1_012_475, later).at(later).delta, -25);
    }

    #[test]
    fn the_first_value_does_not_count() {
        let c = Count {
            base: 7,
            from: 7,
            to: 7,
            start: f64::NEG_INFINITY,
        };
        let now = c.at(3.0);
        assert_eq!((now.value, now.delta, now.delta_alpha), (7, 0, 0.0));
    }

    #[test]
    fn big_changes_take_longer_but_not_long() {
        assert!(count_time(10) < count_time(1_000_000));
        assert!(count_time(i64::MAX) <= 1.6);
        assert!(count_time(0) >= 0.6);
    }
}
