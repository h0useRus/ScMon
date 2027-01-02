//! The PLAYER display: an MFD page, in a seat too. Top down: the name and
//! the CrimeStat, the wallet, the location and the tracked contract side by side, the journal;
//! the session along the bottom (shard, FPS, ping, server FPS).

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Galley, Painter, Rect, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};
use scmon_model::{Location, MonitoredSpace};

pub struct PlayerData<'a> {
    pub name: Option<&'a str>,
    pub crime_stat: Option<u32>,
    /// The balance, already grouped (`10,916,625`).
    pub balance: Option<String>,
    /// The balance's colour: tinted green or red while it counts to a new value.
    pub balance_color: Color32,
    /// The change being counted (`+12,500`), already faded, beside the balance.
    pub balance_change: Option<(String, Color32)>,
    /// From the widest place (system) to the narrowest.
    pub places: &'a [&'a str],
    pub jurisdiction: Option<&'a str>,
    pub zones: Zones,
    pub contract: Option<ContractData<'a>>,
    pub shard: Option<&'a str>,
    pub fps: Option<f32>,
    pub ping_ms: Option<f32>,
    pub server_fps: Option<f32>,
}

/// What counts where the player is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Zones {
    pub armistice: bool,
    pub monitored: Option<MonitoredSpace>,
}

impl Zones {
    pub fn of(l: &Location) -> Self {
        Self {
            armistice: l.armistice_zone,
            monitored: l
                .monitored_space
                .filter(|m| *m != MonitoredSpace::Unmonitored),
        }
    }

    fn count(self) -> usize {
        usize::from(self.armistice) + usize::from(self.monitored.is_some())
    }

    /// How wide [`Zones::marks`] are.
    fn width(self, r: f32, gap: f32) -> f32 {
        let n = self.count() as f32;
        (n * (2.0 * r + gap) - gap).max(0.0)
    }

    /// Their marks of the radius `r` in a row, its left end and middle at `at`.
    pub fn marks(self, p: &Painter, at: egui::Pos2, r: f32, gap: f32) {
        let mut c = at + vec2(r, 0.0);
        if self.armistice {
            armistice_mark(p, c, r, col::glow());
            c.x += 2.0 * r + gap;
        }
        if let Some(space) = self.monitored {
            monitored_mark(p, c, r, space);
        }
    }
}

pub struct ContractData<'a> {
    pub title: &'a str,
    pub giver: &'a str,
    pub objective: Option<&'a str>,
    pub done: u32,
    pub total: u32,
    pub progress: Option<f32>,
    /// Until it ends, where it has an end.
    pub left: Option<String>,
}

/// The CrimeStat's colour: cyan when clean, amber for 1 and 2, red from 3.
pub fn cs_color(cs: Option<u32>) -> Color32 {
    match cs {
        None => col::muted(),
        Some(0) => col::mode(),
        Some(1..=2) => col::warn(),
        Some(_) => col::bad(),
    }
}

/// The CrimeStat badge: a shield with the level in it, a second outline inside.
pub fn crime_badge(p: &Painter, r: Rect, cs: Option<u32>) {
    let color = cs_color(cs);
    let shield = |r: Rect| -> Vec<egui::Pos2> {
        [
            (0.0, 0.06),
            (0.5, 0.0),
            (1.0, 0.06),
            (1.0, 0.5),
            (0.94, 0.7),
            (0.78, 0.87),
            (0.5, 1.0),
            (0.22, 0.87),
            (0.06, 0.7),
            (0.0, 0.5),
        ]
        .iter()
        .map(|(u, v)| pos2(r.left() + u * r.width(), r.top() + v * r.height()))
        .collect()
    };
    let w = (r.height() * 0.05).max(1.0);
    p.add(egui::Shape::convex_polygon(
        shield(r),
        color.gamma_multiply(0.18),
        Stroke::new(w * 1.4, color),
    ));
    p.add(egui::Shape::closed_line(
        shield(r.shrink2(vec2(r.width() * 0.13, r.height() * 0.11))),
        Stroke::new(w, color.gamma_multiply(0.6)),
    ));
    p.text(
        pos2(r.center().x, r.top() + r.height() * 0.46),
        Align2::CENTER_CENTER,
        cs.map_or("—".to_string(), |c| c.to_string()),
        FontId::proportional(r.height() * 0.42),
        color,
    );
}

/// The armistice zone mark: a blade crossed out in a ring (our own drawing).
pub fn armistice_mark(p: &Painter, c: egui::Pos2, r: f32, color: Color32) {
    let w = (r * 0.13).max(1.0);
    p.circle_stroke(c, r, Stroke::new(w, color));
    // The blade points up right, its grip down left.
    let d = vec2(1.0, -1.0).normalized();
    let n = vec2(d.y, -d.x);
    let tip = c + d * r * 0.72;
    let heel = c - d * r * 0.12;
    p.add(egui::Shape::convex_polygon(
        vec![
            tip,
            c + d * r * 0.35 + n * r * 0.2,
            heel + n * r * 0.2,
            heel - n * r * 0.05,
        ],
        color,
        Stroke::NONE,
    ));
    let guard = c - d * r * 0.18;
    p.line_segment(
        [guard + n * r * 0.32, guard - n * r * 0.22],
        Stroke::new(w * 1.2, color),
    );
    p.line_segment([guard, c - d * r * 0.62], Stroke::new(w * 1.8, color));
    // The slash, top left to bottom right, cut out of the blade by a dark edge.
    let s = vec2(-1.0, -1.0).normalized() * r * 0.95;
    p.line_segment([c - s, c + s], Stroke::new(w * 3.2, col::deep()));
    p.line_segment([c - s, c + s], Stroke::new(w, color));
}

/// Monitored space: an eye in a ring, amber and crossed out while the comm array is down.
fn monitored_mark(p: &Painter, c: egui::Pos2, r: f32, space: MonitoredSpace) {
    let down = space == MonitoredSpace::Down;
    let color = if down { col::warn() } else { col::glow() };
    let w = (r * 0.13).max(1.0);
    p.circle_stroke(c, r, Stroke::new(w, color));
    let lid = |side: f32| {
        (0..=12).map(move |i| {
            let u = i as f32 / 6.0 - 1.0;
            c + vec2(u * side * r * 0.68, -side * (1.0 - u * u) * r * 0.4)
        })
    };
    let eye: Vec<_> = lid(1.0).chain(lid(-1.0)).collect();
    p.add(egui::Shape::closed_line(eye, Stroke::new(w, color)));
    p.circle_filled(c, r * 0.2, color);
    if down {
        let s = vec2(-1.0, -1.0).normalized() * r * 0.95;
        p.line_segment([c - s, c + s], Stroke::new(w * 3.2, col::deep()));
        p.line_segment([c - s, c + s], Stroke::new(w, color));
    }
}

/// One line, cut with an ellipsis where it does not fit `w`.
pub(crate) fn line(p: &Painter, text: &str, size: f32, color: Color32, w: f32) -> Arc<Galley> {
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
    p.galley(pos2(x - g.size().x / 2.0, top), g, col::text());
    top + h
}

/// A section's caption (spaced, dim) and a rule after it; returns the bottom.
fn caption(p: &Painter, r: Rect, top: f32, text: &str, fs: f32) -> f32 {
    let g = p.layout_no_wrap(
        sc_ui::spaced(text),
        FontId::proportional(fs * 0.85),
        col::muted(),
    );
    let y = top + g.size().y / 2.0;
    p.line_segment(
        [
            pos2(r.left() + g.size().x + fs * 0.6, y),
            pos2(r.right(), y),
        ],
        Stroke::new(1.0, col::line()),
    );
    let h = g.size().y;
    p.galley(pos2(r.left(), top), g, col::muted());
    top + h
}

pub fn fps_color(fps: f32) -> Color32 {
    if fps >= 30.0 {
        col::ok()
    } else if fps >= 20.0 {
        col::warn()
    } else {
        col::bad()
    }
}

pub fn ping_color(ms: f32) -> Color32 {
    if ms < 80.0 {
        col::ok()
    } else if ms < 150.0 {
        col::warn()
    } else {
        col::bad()
    }
}

pub fn server_fps_color(fps: f32) -> Color32 {
    if fps >= 20.0 {
        col::ok()
    } else if fps >= 10.0 {
        col::warn()
    } else {
        col::bad()
    }
}

/// Draws `g` at `y` and moves on by it and `after`.
fn put(p: &Painter, y: &mut f32, g: Arc<Galley>, x: f32, color: Color32, after: f32) {
    let h = g.size().y;
    p.galley(pos2(x, *y), g, color);
    *y += h + after;
}

/// The CrimeStat in a shield as in the game's visor, its colour by the level, centred at `x`; the
/// marks of the zones beside it. Returns the bottom.
fn crime_row(p: &Painter, x: f32, y: f32, d: &PlayerData, fs: f32) -> f32 {
    let bh = fs * 3.0;
    let bw = bh * 0.85;
    let gap = fs * 0.6;
    let (mr, mgap) = (bh * 0.46, gap);
    let marks = match d.zones.count() {
        0 => 0.0,
        _ => gap * 2.0 + d.zones.width(mr, mgap),
    };
    let left = x - (bw + marks) / 2.0;
    let badge = Rect::from_min_size(pos2(left, y), vec2(bw, bh));
    crime_badge(p, badge, d.crime_stat);
    let at = pos2(badge.right() + gap * 2.0, badge.center().y);
    d.zones.marks(p, at, mr, mgap);
    y + bh
}

/// The balance, centred at `x`; returns its bottom and how far it reaches from `x`. The change
/// is beside it; where it would leave `place` it is smaller, or with `under` below the balance
/// (not counted in the bottom).
fn wallet_row(
    p: &Painter,
    place: Rect,
    y: f32,
    d: &PlayerData,
    fs: f32,
    under: bool,
) -> (f32, f32) {
    let x = place.center().x;
    let mut job = egui::text::LayoutJob::default();
    job.append(
        d.balance.as_deref().unwrap_or("—"),
        0.0,
        egui::TextFormat::simple(FontId::proportional(fs * 2.7), d.balance_color),
    );
    job.append(
        "  aUEC",
        0.0,
        egui::TextFormat::simple(FontId::proportional(fs * 1.1), col::muted()),
    );
    let g = p.layout_job(job);
    let (right, top, h) = (x + g.size().x / 2.0, y, g.size().y);
    let bottom = centred(p, g, x, y);
    // The change beside it while it counts, not moving the balance.
    if let Some((text, color)) = &d.balance_change {
        let change = |k: f32| {
            let size = (fs * 1.2 * k.min(1.0)).max(SMALLEST);
            p.layout_no_wrap(text.clone(), FontId::proportional(size), *color)
        };
        let g = change(1.0);
        let left = right + fs * 0.8;
        let beside = (place.right() - left) / g.size().x;
        if beside < 1.0 && under {
            let k = ((place.bottom() - bottom) / g.size().y).min(place.width() / g.size().x);
            centred(p, change(k), x, bottom);
        } else {
            let g = change(beside);
            p.galley(pos2(left, top + (h - g.size().y) / 2.0), g, *color);
        }
    }
    (bottom, right - x)
}

/// The narrowest place large, the way there small above it; returns the bottom.
fn location(p: &Painter, r: Rect, d: &PlayerData, fs: f32) -> f32 {
    let (left, cw) = (r, r.width());
    let mut y = r.top();
    match d.places.split_last() {
        Some((here, up)) => {
            if !up.is_empty() {
                let g = lines(p, &up.join(" › "), fs * 1.2, col::muted(), cw, 2);
                put(p, &mut y, g, left.left(), col::muted(), fs * 0.15);
            }
            let g = lines(
                p,
                &format!("{}  {here}", icon::MAP_PIN),
                fs * 1.65,
                col::text(),
                cw,
                2,
            );
            put(p, &mut y, g, left.left(), col::text(), fs * 0.3);
            if let Some(j) = d.jurisdiction {
                let g = line(p, j, fs * 1.2, col::muted(), cw);
                put(p, &mut y, g, left.left(), col::muted(), fs * 0.15);
            }
            let armistice = (icon::SHIELD_CHECK, "ARMISTICE ZONE", col::ok());
            let monitored = d.zones.monitored.map(|m| match m {
                MonitoredSpace::Down => (icon::EYE_SLASH, "COMM ARRAY DOWN", col::warn()),
                _ => (icon::EYE, "MONITORED SPACE", col::muted()),
            });
            let armistice = d.zones.armistice.then_some(armistice);
            for (sign, text, color) in armistice.into_iter().chain(monitored) {
                let g = line(p, &format!("{sign} {text}"), fs * 1.2, color, cw);
                put(p, &mut y, g, left.left(), color, fs * 0.15);
            }
        }
        None => {
            let g = line(p, "NO LOCATION", fs * 1.35, col::muted(), cw);
            put(p, &mut y, g, left.left(), col::muted(), 0.0);
        }
    }
    y
}

/// The tracked contract; returns the bottom.
fn contract(p: &Painter, r: Rect, d: &PlayerData, fs: f32) -> f32 {
    let (right, x, cw) = (r, r.left(), r.width());
    let mut y = r.top();
    match &d.contract {
        Some(c) => {
            for (text, size, color, rows) in [
                (c.title, 1.25, col::text(), 3),
                (c.giver, 1.05, col::muted(), 1),
            ] {
                if !text.is_empty() {
                    let g = lines(p, text, fs * size, color, cw, rows);
                    put(p, &mut y, g, x, color, fs * 0.15);
                }
            }
            if let Some(o) = c.objective {
                y += fs * 0.2;
                let g = lines(
                    p,
                    &format!("{}  {o}", icon::CROSSHAIR),
                    fs * 1.1,
                    col::glow(),
                    cw,
                    2,
                );
                put(p, &mut y, g, x, col::glow(), fs * 0.4);
            }
            if c.total > 0 {
                let count = format!("{}/{}", c.done, c.total);
                let g = p.layout_no_wrap(count, FontId::proportional(fs * 1.05), col::text());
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
                    col::text(),
                );
                let ratio = c
                    .progress
                    .unwrap_or(c.done as f32 / c.total as f32)
                    .clamp(0.0, 1.0);
                p.rect_filled(bar, 1.0, col::line());
                let mut fill = bar;
                fill.set_width(bar.width() * ratio);
                p.rect_filled(fill, 1.0, col::ok());
                y = bar.bottom();
            }
            if let Some(left) = &c.left {
                y += fs * 0.4;
                let text = format!("{}  {left} LEFT", icon::TIMER);
                let g = line(p, &text, fs * 1.1, col::text(), cw);
                put(p, &mut y, g, x, col::text(), 0.0);
            }
        }
        None => {
            let g = line(p, "NO TRACKED CONTRACT", fs * 1.2, col::muted(), cw);
            put(p, &mut y, g, x, col::muted(), 0.0);
        }
    }
    y
}

/// The largest text size up to `fs` that `fits`, tried in small steps down to the smallest.
fn largest(mut fs: f32, fits: impl Fn(f32) -> bool) -> f32 {
    while fs > SMALLEST && !fits(fs) {
        fs = (fs * 0.94).max(SMALLEST);
    }
    fs
}

/// The smallest text of a part on a canvas.
const SMALLEST: f32 = 6.0;

/// One part of the page alone in `r`, by its place in [crate::canvas::PLAYER]; returns the room
/// for the journal, which the caller draws, and its text size.
pub fn part(p: &Painter, r: Rect, d: &PlayerData, i: usize) -> Option<(Rect, f32)> {
    crate::telemetry::card_frame(p, r);
    let p = &p.with_clip_rect(r.shrink(1.0).intersect(p.clip_rect()));
    let (c, w, h) = (r.center(), r.width(), r.height());
    // Parts of the page's text size, for a row `rows` high and `cols` wide.
    let size = |rows: f32, cols: f32| (h / rows).min(w / cols).max(SMALLEST);
    // Lays out only: how long a text runs is known then.
    let mut dry = p.clone();
    dry.set_invisible();
    let column = |p: &Painter, title: &str, fs: f32| {
        let inner = r.shrink(fs * 0.8);
        let top = caption(p, inner, inner.top(), title, fs) + fs * 0.4;
        Rect::from_min_max(pos2(inner.left(), top), inner.max)
    };
    match i {
        0 => {
            let name = d.name.unwrap_or("—").to_uppercase();
            let g = p.layout_no_wrap(name.clone(), FontId::proportional(h * 0.5), col::text());
            let k = ((w - h * 0.4) / g.size().x.max(1.0)).min(1.0);
            let g = line(p, &name, (h * 0.5 * k).max(8.0), col::text(), w - 8.0);
            centred(p, g.clone(), c.x, c.y - g.size().y / 2.0);
        }
        1 => {
            let fs = size(4.4, 3.4 + 4.0 * d.zones.count() as f32);
            crime_row(p, c.x, c.y - fs * 1.5, d, fs);
        }
        2 => {
            // By the balance alone, which stays as it is while a change is shown.
            let inner = r.shrink(2.0);
            let fs = largest(size(5.4, 24.0), |fs| {
                wallet_row(&dry, inner, c.y, d, fs, true).1 <= w / 2.0 - fs * 0.4
            });
            wallet_row(p, inner, c.y - fs * 1.6, d, fs, true);
        }
        3 => {
            let fs = largest(size(10.0, 16.0).min(30.0), |fs| {
                let inner = column(&dry, "location", fs);
                location(&dry, inner, d, fs) <= inner.bottom()
            });
            location(p, column(p, "location", fs), d, fs);
        }
        4 => {
            let fs = largest(size(12.0, 18.0).min(30.0), |fs| {
                let inner = column(&dry, "contract", fs);
                contract(&dry, inner, d, fs) <= inner.bottom()
            });
            contract(p, column(p, "contract", fs), d, fs);
        }
        _ => {
            let fs = (w / 34.0).clamp(10.0, 20.0);
            return Some((r.shrink(fs * 0.7), fs));
        }
    }
    None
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
        line(
            p,
            &d.name.unwrap_or("—").to_uppercase(),
            fs * 2.1,
            col::text(),
            w,
        ),
        x,
        y,
    );

    // CrimeStat, wallet.
    y = crime_row(p, x, y + fs * 0.5, d, fs) + fs * 0.8;
    y = wallet_row(p, r, y, d, fs, false).0;

    // The session along the bottom: four cells.
    let cell_h = fs * 3.4;
    let strip = Rect::from_min_max(pos2(r.left(), r.bottom() - cell_h), r.max);
    let cells = [
        (
            "SHARD",
            d.shard.unwrap_or("—").to_string(),
            if d.shard.is_some() {
                col::text()
            } else {
                col::muted()
            },
        ),
        (
            "FPS",
            d.fps.map_or("—".into(), |f| format!("{f:.0}")),
            d.fps.map_or(col::muted(), fps_color),
        ),
        (
            "PING",
            d.ping_ms.map_or("—".into(), |m| format!("{m:.0} ms")),
            d.ping_ms.map_or(col::muted(), ping_color),
        ),
        (
            "SERVER FPS",
            d.server_fps.map_or("—".into(), |f| format!("{f:.0}")),
            d.server_fps.map_or(col::muted(), server_fps_color),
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
        p.skin_fill(b, 2.0, col::deep());
        p.skin_frame(b, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
        p.text(
            pos2(b.center().x, b.top() + fs * 0.85),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(fs * 0.85),
            col::muted(),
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
    y = location(p, Rect::from_min_max(pos2(left.left(), y), left.max), d, fs);
    bottom = bottom.max(y);

    // Contract.
    let mut y = caption(p, right, right.top(), "contract", fs) + fs * 0.4;
    y = contract(
        p,
        Rect::from_min_max(pos2(right.left(), y), right.max),
        d,
        fs,
    );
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
    fn crime_stat_colours() {
        assert_eq!(cs_color(None), col::muted());
        assert_eq!(cs_color(Some(0)), col::mode());
        assert_eq!(cs_color(Some(2)), col::warn());
        assert_eq!(cs_color(Some(5)), col::bad());
    }

    #[test]
    fn largest_text_that_fits() {
        assert_eq!(largest(20.0, |_| true), 20.0);
        let fs = largest(20.0, |fs| fs <= 10.0);
        assert!((9.4..=10.0).contains(&fs), "{fs}");
        assert_eq!(largest(20.0, |_| false), SMALLEST);
    }

    #[test]
    fn session_colours() {
        assert_eq!(fps_color(60.0), col::ok());
        assert_eq!(fps_color(25.0), col::warn());
        assert_eq!(fps_color(10.0), col::bad());
        assert_eq!(ping_color(40.0), col::ok());
        assert_eq!(ping_color(200.0), col::bad());
        assert_eq!(server_fps_color(30.0), col::ok());
        assert_eq!(server_fps_color(15.0), col::warn());
        assert_eq!(server_fps_color(9.0), col::bad());
    }
}
