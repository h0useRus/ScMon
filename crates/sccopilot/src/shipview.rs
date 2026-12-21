//! The MFD's SHIP page: the ship's own top view (the hologram images in assets/ships, nose up)
//! inside three rings, outside in: the shield faces, the armour (no data from the game yet: an
//! empty dashed ring keeps its place) and the hull. Readouts for the three below,
//! the ship's systems under them.

use std::f32::consts::{PI, TAU};

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{BAD, BG_DEEP, GLOW, LINE, LINE_STRONG, MUTED, TEXT, level_color};

use crate::widgets::{Lamp, arc_points};

include!(concat!(env!("OUT_DIR"), "/ships.rs"));

/// Display name (as the image source lists it) -> image, for the ships whose class name does
/// not lead to one.
const NAMES: &str = include_str!("../assets/ships/names.tsv");

/// How long a face that just lost shield stays outlined.
const HIT_S: f64 = 1.5;
/// A face losing more than this within [`HIT_WINDOW_S`] took a hit (a slow drain does not).
const HIT_DROP: f32 = 0.03;
const HIT_WINDOW_S: f64 = 0.5;

/// What the page shows.
pub struct ShipData<'a> {
    /// Display name, for the title.
    pub name: &'a str,
    /// The manufacturer, before the name in the title.
    pub maker: &'a str,
    /// The top view's image (see [`find`]).
    pub image: Option<&'static str>,
    pub hull: Option<f32>,
    /// Shield level per face, as the game lists them; `None` without shields.
    pub faces: Option<&'a [f32]>,
    pub shield: Option<f32>,
    /// The ship's systems, most important first: caption, lamp, flashing.
    pub status: &'a [(&'static str, Lamp, bool)],
}

/// The top view of a vehicle: its class name lowercased (`DRAK_Cutlass_Black` ->
/// `drak_cutlass_black`), else the class name with its last words dropped one by one (variants
/// share their base model's image) or an image that only adds a word to it, else its display
/// name in the image list.
pub fn find(class: &str, name: &str) -> Option<&'static str> {
    let mut key = class.trim().to_ascii_lowercase();
    // AI and mission variants (`misc_freelancer_pu_ai_crim`), entity ids at the end.
    if let Some(i) = key.find("_pu_") {
        key.truncate(i);
    }
    while key
        .rsplit_once('_')
        .is_some_and(|(_, last)| last.chars().all(|c| c.is_ascii_digit()))
    {
        key.truncate(key.rfind('_').unwrap_or(0));
    }
    while key.contains('_') {
        if let Some(s) = image(&key) {
            return Some(s);
        }
        let prefix = format!("{key}_");
        if let Some((s, _)) = SHIPS
            .iter()
            .filter(|(s, _)| s.starts_with(&prefix))
            .min_by_key(|(s, _)| s.len())
        {
            return Some(s);
        }
        key.truncate(key.rfind('_').unwrap_or(0));
    }
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    // "Cutlass Black" is "Drake Cutlass Black" in the list: the name, or a maker before it.
    NAMES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .filter(|(full, _)| {
            full.eq_ignore_ascii_case(name)
                || full.len() > name.len()
                    && full[full.len() - name.len()..].eq_ignore_ascii_case(name)
                    && full.as_bytes()[full.len() - name.len() - 1] == b' '
        })
        .min_by_key(|(full, _)| full.len())
        .and_then(|(_, stem)| image(stem))
}

fn image(stem: &str) -> Option<&'static str> {
    SHIPS
        .binary_search_by(|(s, _)| (*s).cmp(stem))
        .ok()
        .map(|i| SHIPS[i].0)
}

/// The image as a texture, made the first time it is drawn: white with the image's alpha, so
/// the painter tints it.
fn texture(ctx: &egui::Context, stem: &'static str) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("sccopilot-ship-image", stem));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let tex = SHIPS
        .iter()
        .find(|(s, _)| *s == stem)
        .and_then(|(_, png)| image::load_from_memory(png).ok())
        .map(|img| {
            let a = img.to_luma8();
            let size = [a.width() as usize, a.height() as usize];
            let pixels = a
                .pixels()
                .map(|p| Color32::from_white_alpha(p.0[0]))
                .collect();
            let opts = egui::TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..egui::TextureOptions::LINEAR
            };
            ctx.load_texture(
                format!("ship-{stem}"),
                egui::ColorImage::new(size, pixels),
                opts,
            )
        });
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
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
    if v >= 0.5 { GLOW } else { level_color(v) }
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

/// Draws the page in `r` (the display below the mode box); `fs` the MFD's text size.
/// The manufacturer and the name on one line at the top of `r`, as large as 1.5 `fs` allows.
fn title(p: &egui::Painter, r: Rect, maker: &str, name: &str, fs: f32) {
    let name = name.to_uppercase();
    let maker = maker.trim().to_uppercase();
    // A name that already starts with the manufacturer keeps it alone.
    let maker = if maker.is_empty() || name.starts_with(&maker) {
        String::new()
    } else {
        maker
    };
    let gap = if maker.is_empty() { "" } else { "  " };
    let mut size = fs * 1.5;
    let line = |size: f32| {
        let mut job = egui::text::LayoutJob::default();
        let f = |c| egui::TextFormat::simple(FontId::proportional(size), c);
        job.append(&maker, 0.0, f(MUTED));
        job.append(gap, 0.0, f(MUTED));
        job.append(&name, 0.0, f(TEXT));
        p.layout_job(job)
    };
    let mut g = line(size);
    if g.size().x > r.width() && g.size().x > 0.0 {
        size = (size * r.width() / g.size().x).max(fs * 0.7);
        g = line(size);
    }
    let at = pos2(
        r.center().x - g.size().x / 2.0,
        r.top() + fs * 0.8 - g.size().y / 2.0,
    );
    p.galley(at, g, TEXT);
}

pub fn ship_page(ui: &egui::Ui, r: Rect, d: &ShipData, fs: f32, t: f64) {
    let p = ui.painter_at(r);
    let font = |k: f32| FontId::proportional(fs * k);

    // Title: the manufacturer (dimmer) and the name, smaller when they do not fit.
    title(&p, r, d.maker, d.name, fs);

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

    // The three layers above them, outside in: one line each.
    let box_h = fs * 2.4;
    let row = Rect::from_min_size(
        pos2(r.left(), lamps_top - fs * 0.5 - box_h),
        vec2(r.width(), box_h),
    );
    let gap = fs * 0.5;
    let bw = (row.width() - 2.0 * gap) / 3.0;
    let n = d.faces.map_or(0, <[f32]>::len);
    let pct = |v: Option<f32>| v.map_or("—".to_string(), |v| format!("{:.0}%", v * 100.0));
    let cols = [
        (
            "SHIELD",
            pct(d.shield),
            d.shield.map_or(LINE_STRONG, shield_color),
        ),
        ("ARMOR", "—".to_string(), LINE_STRONG),
        ("HULL", pct(d.hull), d.hull.map_or(LINE_STRONG, level_color)),
    ];
    for (i, (label, value, color)) in cols.into_iter().enumerate() {
        let b = Rect::from_min_size(
            pos2(row.left() + i as f32 * (bw + gap), row.top()),
            vec2(bw, box_h),
        );
        p.rect_filled(b, 2.0, BG_DEEP);
        p.rect_stroke(b, 2.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let pad = fs * 0.7;
        p.text(
            pos2(b.left() + pad, b.center().y),
            Align2::LEFT_CENTER,
            label,
            font(0.9),
            MUTED,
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
        pos2(r.left(), r.top() + fs * 2.2),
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

    // Shields.
    let spans = face_spans(n);
    let hit = d.faces.map(|f| hits(ui.ctx(), f, t)).unwrap_or_default();
    if n == 0 {
        arc(&p, c, outer, 0.0, TAU, w, LINE);
    }
    for (f, &(a0, a1)) in spans.iter().enumerate() {
        let v = d
            .faces
            .and_then(|fs| fs.get(f))
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        arc(&p, c, outer, a0, a1, w, LINE);
        // Fills from the middle of its arc outwards.
        let (mid, half) = ((a0 + a1) / 2.0, (a1 - a0) / 2.0 * v);
        arc(&p, c, outer, mid - half, mid + half, w, shield_color(v));
        if hit.get(f).copied().unwrap_or(false) {
            let blink = ((t * 6.0).sin() * 0.5 + 0.5) as f32;
            let col = BAD.gamma_multiply(0.4 + 0.6 * blink);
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
                MUTED,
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
            LINE,
        );
    }

    // Hull: one ring, filled clockwise from the nose.
    let hull_r = armour - step;
    arc(&p, c, hull_r, 0.0, TAU, w, LINE);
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
        Stroke::new(1.5, MUTED),
    );

    // The ship, inside the hull ring.
    let room = (hull_r - w) * 2.0 * 0.86;
    match d.image.and_then(|s| texture(ui.ctx(), s)) {
        Some(tex) => {
            let size = tex.size_vec2();
            let k = room / size.x.max(size.y);
            p.image(
                tex.id(),
                Rect::from_center_size(c, size * k),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                sc_ui::MODE,
            );
        }
        None => crate::widgets::outline(
            &p,
            c,
            vec2(room, room) * 0.45,
            crate::widgets::TOP_VIEW,
            GLOW,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_found_by_class_and_name() {
        assert!(!SHIPS.is_empty());
        assert!(
            SHIPS.windows(2).all(|w| w[0].0 < w[1].0),
            "sorted for the search"
        );
        assert_eq!(find("DRAK_Cutlass_Black", ""), Some("drak_cutlass_black"));
        // A variant: its base model.
        assert_eq!(find("AEGS_Gladius_Valiant", ""), Some("aegs_gladius"));
        assert_eq!(find("AEGS_Idris_M", ""), Some("aegs_idris"));
        // AI and entity ids.
        assert_eq!(
            find("MISC_Freelancer_PU_AI_CRIM", ""),
            Some("misc_freelancer")
        );
        assert_eq!(find("DRAK_Corsair_932094968980", ""), Some("drak_corsair"));
        // An image with one more word.
        assert_eq!(find("AEGS_Hammerhead", ""), Some("aegs_hammerhead_gs"));
        // By display name.
        assert_eq!(find("", "Gladius Valiant"), Some("aegs_gladius"));
        assert_eq!(find("", "Nothing Like It"), None);
        assert_eq!(find("MOCK_Rover", "Mock Rover"), None);
    }

    #[test]
    fn every_image_decodes() {
        for (s, png) in SHIPS {
            let img = image::load_from_memory(png).unwrap_or_else(|e| panic!("{s}: {e}"));
            assert!(img.width() <= 512 && img.height() <= 512, "{s}");
        }
    }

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
