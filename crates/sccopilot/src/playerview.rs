//! The PLAYER display: takes the MFD's STATUS page on foot or in EVA. Top down: the name and
//! the CrimeStat, the wallet, the location and the tracked contract side by side, the journal;
//! the session along the bottom (shard, FPS, ping, server FPS).

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Galley, Painter, Rect, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{BAD, BG_DEEP, GLOW, LINE, LINE_STRONG, MUTED, OK, TEXT, WARN, icon};

pub struct PlayerData<'a> {
    pub name: Option<&'a str>,
    pub crime_stat: Option<u32>,
    /// The balance, already grouped (`10,916,625`).
    pub balance: Option<String>,
    /// From the widest place (system) to the narrowest.
    pub places: &'a [&'a str],
    pub jurisdiction: Option<&'a str>,
    pub armistice: bool,
    pub contract: Option<ContractData<'a>>,
    pub shard: Option<&'a str>,
    pub fps: Option<f32>,
    pub ping_ms: Option<f32>,
    pub server_fps: Option<f32>,
}

pub struct ContractData<'a> {
    pub title: &'a str,
    pub giver: &'a str,
    pub objective: Option<&'a str>,
    pub done: u32,
    pub total: u32,
    pub progress: Option<f32>,
}

/// The highest CrimeStat the game gives.
const MAX_CS: u32 = 5;

/// One line, cut with an ellipsis where it does not fit `w`.
fn line(p: &Painter, text: &str, size: f32, color: Color32, w: f32) -> Arc<Galley> {
    lines(p, text, size, color, w, 1)
}

/// Up to `rows` lines broken at words, `…` when it runs longer.
fn lines(p: &Painter, text: &str, size: f32, color: Color32, w: f32, rows: usize) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap = egui::text::TextWrapping {
        max_width: w.max(1.0),
        max_rows: rows,
        break_anywhere: rows == 1,
        overflow_character: Some('…'),
    };
    p.layout_job(job)
}

/// Draws `g` with its top centred at `x`, returns its bottom.
fn centred(p: &Painter, g: Arc<Galley>, x: f32, top: f32) -> f32 {
    let h = g.size().y;
    p.galley(pos2(x - g.size().x / 2.0, top), g, TEXT);
    top + h
}

/// A section's caption (spaced, dim) and a rule after it; returns the bottom.
fn caption(p: &Painter, r: Rect, top: f32, text: &str, fs: f32) -> f32 {
    let g = p.layout_no_wrap(sc_ui::spaced(text), FontId::proportional(fs * 0.85), MUTED);
    let y = top + g.size().y / 2.0;
    p.line_segment(
        [
            pos2(r.left() + g.size().x + fs * 0.6, y),
            pos2(r.right(), y),
        ],
        Stroke::new(1.0, LINE),
    );
    let h = g.size().y;
    p.galley(pos2(r.left(), top), g, MUTED);
    top + h
}

pub fn fps_color(fps: f32) -> Color32 {
    if fps >= 30.0 {
        OK
    } else if fps >= 20.0 {
        WARN
    } else {
        BAD
    }
}

pub fn ping_color(ms: f32) -> Color32 {
    if ms < 80.0 {
        OK
    } else if ms < 150.0 {
        WARN
    } else {
        BAD
    }
}

pub fn server_fps_color(fps: f32) -> Color32 {
    if fps >= 15.0 {
        OK
    } else if fps >= 6.0 {
        WARN
    } else {
        BAD
    }
}

/// Draws the page in `r`; `fs` the MFD's text size. Returns the room left for the journal.
pub fn player_page(p: &Painter, r: Rect, d: &PlayerData, fs: f32) -> Rect {
    let p = &p.with_clip_rect(r);
    let x = r.center().x;
    let w = r.width();

    // Name.
    let mut y = r.top() + fs * 0.2;
    y = centred(
        p,
        line(p, &d.name.unwrap_or("—").to_uppercase(), fs * 2.1, TEXT, w),
        x,
        y,
    );

    // CrimeStat: five boxes, the level's lit red; CLEAN in green at zero.
    y += fs * 0.5;
    let cs = d.crime_stat;
    let (text, color) = match cs {
        Some(0) => ("CLEAN".to_string(), OK),
        Some(n) => (format!("CRIMESTAT {n}"), BAD),
        None => ("CRIMESTAT —".to_string(), MUTED),
    };
    let g = p.layout_no_wrap(text, FontId::proportional(fs * 1.1), color);
    let bs = fs * 1.1;
    let bgap = fs * 0.3;
    let boxes_w = MAX_CS as f32 * bs + (MAX_CS - 1) as f32 * bgap;
    let total = g.size().x + fs * 0.8 + boxes_w;
    let left = x - total / 2.0;
    let mid = y + bs / 2.0;
    p.galley(pos2(left, mid - g.size().y / 2.0), g, color);
    let bx = left + total - boxes_w;
    for i in 0..MAX_CS {
        let b = Rect::from_min_size(
            pos2(bx + i as f32 * (bs + bgap), mid - bs / 2.0),
            vec2(bs, bs),
        );
        if cs.is_some_and(|c| i < c) {
            p.rect_filled(b, 1.0, BAD);
        } else {
            p.rect_stroke(b, 1.0, Stroke::new(1.0, LINE_STRONG), StrokeKind::Inside);
        }
    }
    y = mid + bs / 2.0;

    // Wallet.
    y += fs * 0.8;
    let mut job = egui::text::LayoutJob::default();
    job.append(
        d.balance.as_deref().unwrap_or("—"),
        0.0,
        egui::TextFormat::simple(FontId::proportional(fs * 2.7), GLOW),
    );
    job.append(
        "  aUEC",
        0.0,
        egui::TextFormat::simple(FontId::proportional(fs * 1.1), MUTED),
    );
    y = centred(p, p.layout_job(job), x, y);

    // The session along the bottom: four cells.
    let cell_h = fs * 3.4;
    let strip = Rect::from_min_max(pos2(r.left(), r.bottom() - cell_h), r.max);
    let cells = [
        (
            "SHARD",
            d.shard.unwrap_or("—").to_string(),
            if d.shard.is_some() { TEXT } else { MUTED },
        ),
        (
            "FPS",
            d.fps.map_or("—".into(), |f| format!("{f:.0}")),
            d.fps.map_or(MUTED, fps_color),
        ),
        (
            "PING",
            d.ping_ms.map_or("—".into(), |m| format!("{m:.0} ms")),
            d.ping_ms.map_or(MUTED, ping_color),
        ),
        (
            "SERVER FPS",
            d.server_fps.map_or("—".into(), |f| format!("{f:.0}")),
            d.server_fps.map_or(MUTED, server_fps_color),
        ),
    ];
    let gap = fs * 0.4;
    // The shard's name is long: its cell is twice as wide.
    let unit = (strip.width() - 3.0 * gap) / 5.0;
    let mut cx = strip.left();
    for (i, (label, value, color)) in cells.into_iter().enumerate() {
        let cw = if i == 0 { unit * 2.0 } else { unit };
        let b = Rect::from_min_size(pos2(cx, strip.top()), vec2(cw, cell_h));
        cx += cw + gap;
        p.rect_filled(b, 2.0, BG_DEEP);
        p.rect_stroke(b, 2.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
        p.text(
            pos2(b.center().x, b.top() + fs * 0.85),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(fs * 0.85),
            MUTED,
        );
        let g = line(p, &value, fs * 1.45, color, cw - fs * 0.6);
        p.galley(
            pos2(
                b.center().x - g.size().x / 2.0,
                b.bottom() - fs * 0.4 - g.size().y,
            ),
            g,
            color,
        );
    }

    // Location on the left, the contract on the right, the journal under them (its room is
    // returned).
    let top = y + fs * 0.9;
    let gap = fs * 1.2;
    let cw = (w - gap) / 2.0;
    let left = Rect::from_min_size(pos2(r.left(), top), vec2(cw, fs * 10.0));
    let right = Rect::from_min_size(pos2(r.right() - cw, top), vec2(cw, fs * 10.0));
    let mut bottom = left.bottom();

    // Location: the narrowest place large, the way there small above it.
    let mut y = caption(p, left, left.top(), "location", fs) + fs * 0.4;
    let text_at = |y: &mut f32, g: Arc<Galley>, x: f32, color: Color32, after: f32| {
        let h = g.size().y;
        p.galley(pos2(x, *y), g, color);
        *y += h + fs * after;
    };
    match d.places.split_last() {
        Some((here, up)) => {
            if !up.is_empty() {
                let g = lines(p, &up.join(" › "), fs * 1.2, MUTED, cw, 2);
                text_at(&mut y, g, left.left(), MUTED, 0.15);
            }
            let g = lines(
                p,
                &format!("{}  {here}", icon::MAP_PIN),
                fs * 1.65,
                TEXT,
                cw,
                2,
            );
            text_at(&mut y, g, left.left(), TEXT, 0.3);
            if let Some(j) = d.jurisdiction {
                let g = line(p, j, fs * 1.2, MUTED, cw);
                text_at(&mut y, g, left.left(), MUTED, 0.15);
            }
            if d.armistice {
                let g = line(
                    p,
                    &format!("{} ARMISTICE ZONE", icon::SHIELD_CHECK),
                    fs * 1.2,
                    OK,
                    cw,
                );
                text_at(&mut y, g, left.left(), OK, 0.15);
            }
        }
        None => {
            let g = line(p, "NO LOCATION", fs * 1.35, MUTED, cw);
            text_at(&mut y, g, left.left(), MUTED, 0.0);
        }
    }
    bottom = bottom.max(y);

    // Contract.
    let x = right.left();
    let mut y = caption(p, right, right.top(), "contract", fs) + fs * 0.4;
    match &d.contract {
        Some(c) => {
            for (text, size, color, rows) in [(c.title, 1.25, TEXT, 3), (c.giver, 1.05, MUTED, 1)] {
                if !text.is_empty() {
                    let g = lines(p, text, fs * size, color, cw, rows);
                    text_at(&mut y, g, x, color, 0.15);
                }
            }
            if let Some(o) = c.objective {
                y += fs * 0.2;
                let g = lines(
                    p,
                    &format!("{}  {o}", icon::CROSSHAIR),
                    fs * 1.1,
                    GLOW,
                    cw,
                    2,
                );
                text_at(&mut y, g, x, GLOW, 0.4);
            }
            if c.total > 0 {
                let count = format!("{}/{}", c.done, c.total);
                let g = p.layout_no_wrap(count, FontId::proportional(fs * 1.05), TEXT);
                let bar = Rect::from_min_max(
                    pos2(x, y),
                    pos2(right.right() - g.size().x - fs * 0.6, y + fs * 0.7),
                );
                p.galley(
                    pos2(
                        right.right() - g.size().x,
                        bar.center().y - g.size().y / 2.0,
                    ),
                    g,
                    TEXT,
                );
                let ratio = c
                    .progress
                    .unwrap_or(c.done as f32 / c.total as f32)
                    .clamp(0.0, 1.0);
                p.rect_filled(bar, 1.0, LINE);
                let mut fill = bar;
                fill.set_width(bar.width() * ratio);
                p.rect_filled(fill, 1.0, OK);
                y = bar.bottom();
            }
        }
        None => {
            let g = line(p, "NO TRACKED CONTRACT", fs * 1.2, MUTED, cw);
            text_at(&mut y, g, x, MUTED, 0.0);
        }
    }
    bottom = bottom.max(y);

    Rect::from_min_max(
        pos2(r.left(), bottom + fs * 0.8),
        pos2(r.right(), strip.top() - fs * 0.6),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_colours() {
        assert_eq!(fps_color(60.0), OK);
        assert_eq!(fps_color(25.0), WARN);
        assert_eq!(fps_color(10.0), BAD);
        assert_eq!(ping_color(40.0), OK);
        assert_eq!(ping_color(200.0), BAD);
        assert_eq!(server_fps_color(30.0), OK);
        assert_eq!(server_fps_color(3.0), BAD);
    }
}
