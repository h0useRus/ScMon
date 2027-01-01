//! Layouts as saved before every screen was a canvas: screens of columns of rows of blocks, blocks
//! waiting in a tray and blocks in windows of their own. They are only read, and become canvases.

use serde::{Deserialize, Serialize};

use crate::canvas::{BUILT_IN, BUILT_IN_SIZE, Canvas, GAP, MFD, SIDES, sizes};
use crate::layout::{Layout, Screen};
use crate::ship::MFD_BAR;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Share of the column's height.
    pub height: f32,
    pub blocks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    /// Share of the screen's width.
    pub width: f32,
    pub rows: Vec<Row>,
}

/// A block in a window of its own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Floating {
    pub id: String,
    pub window: Option<[f32; 4]>,
    pub on_top: Option<bool>,
}

/// The screens of the first versions, gone with their blocks.
const RETIRED: [&str; 4] = ["character", "flight", "ship", "session"];

/// The built-in screens as they were: rows of blocks with their heights.
fn was(id: &str) -> &'static [(f32, &'static [&'static str])] {
    match id {
        "mfds" => &[
            (0.78, &["mfd-1", "warning-lamps", "mfd-2"]),
            (0.22, &["main-actions"]),
        ],
        "interaction" => &[(0.17, &["character-actions"]), (0.83, &["emotes"])],
        "telemetry" => &[
            (0.125, &["session-info"]),
            (0.41, &["live-charts"]),
            (0.465, &["shard-stats"]),
        ],
        _ => &[],
    }
}

/// A block's share of its row's width.
fn weight(block: &str) -> f32 {
    if block == "warning-lamps" { 0.28 } else { 1.0 }
}

/// A block's name for the screen that its window becomes.
fn name(block: &str) -> &str {
    match block {
        "mfd-1" => "MFD 1",
        "mfd-2" => "MFD 2",
        "warning-lamps" => "Warning lamps",
        "main-actions" => "Main actions",
        "session-info" => "Session info",
        "live-charts" => "Live charts",
        "shard-stats" => "Shard statistics",
        "character-actions" => "Character",
        "emotes" => "Emotes",
        _ => block,
    }
}

fn blocks(s: &Screen) -> impl Iterator<Item = &String> {
    let rows = s.columns.iter().flat_map(|c| &c.rows);
    rows.flat_map(|r| &r.blocks)
}

fn sane(v: f32) -> f32 {
    if v.is_finite() && v > 0.001 { v } else { 1.0 }
}

/// Puts a block on a canvas.
fn put(c: &mut Canvas, block: &str, [x, y, w, h]: [f32; 4]) {
    let page = match block {
        "mfd-1" => "navigation",
        "mfd-2" => "status",
        // Kinds there are not go when the canvas is put in order.
        _ => {
            c.push(block, "", [x, y, w, h]);
            return;
        }
    };
    let side = w.min(h / (1.0 + MFD_BAR));
    let tall = side * (1.0 + MFD_BAR);
    let at = [x + (w - side) / 2.0, y + (h - tall) / 2.0, side, tall];
    c.push(MFD, page, at);
}

/// Where each block was on a screen of this size.
fn cells(s: &Screen, [w, h]: [f32; 2]) -> Vec<(&String, [f32; 4])> {
    let mut at = Vec::new();
    let columns: f32 = s.columns.iter().map(|c| sane(c.width)).sum();
    let wide = w - GAP * (s.columns.len() + 1) as f32;
    let mut x = GAP;
    for col in &s.columns {
        let cw = wide * sane(col.width) / columns;
        let rows: f32 = col.rows.iter().map(|r| sane(r.height)).sum();
        let high = h - GAP * (col.rows.len() + 1) as f32;
        let mut y = GAP;
        for r in &col.rows {
            let rh = high * sane(r.height) / rows;
            let all: f32 = r.blocks.iter().map(|b| weight(b)).sum();
            let free = cw - GAP * r.blocks.len().saturating_sub(1) as f32;
            let mut bx = x;
            for b in &r.blocks {
                let bw = free * weight(b) / all;
                at.push((b, [bx, y, bw, rh]));
                bx += bw + GAP;
            }
            y += rh + GAP;
        }
        x += cw + GAP;
    }
    at
}

/// The columns as a canvas: everything where it was.
fn canvas(s: &Screen) -> Canvas {
    let [w, h] = BUILT_IN_SIZE;
    // A built-in one was always in this shape, another one filled its window.
    let own = s.window.filter(|_| s.detached && was(&s.id).is_empty());
    let w = match own {
        Some([_, _, ww, wh]) if ww > 1.0 && wh > 1.0 => (h * ww / wh).clamp(600.0, 4000.0).round(),
        _ => w,
    };
    // As large as it takes for none to be under its least size, in the same shape.
    let mut size = [w, h];
    let mut at = cells(s, size);
    for _ in 0..20 {
        let short = |(b, r): &(&String, [f32; 4])| {
            let kind = if b.starts_with("mfd-") { MFD } else { b };
            let least = sizes(kind).map_or([0.0; 2], |s| s.0);
            (least[0] / r[2].max(1.0)).max(least[1] / r[3].max(1.0))
        };
        let k = at.iter().map(short).fold(0.0, f32::max);
        if k <= 1.0 || size[0].max(size[1]) * k > SIDES.1 {
            break;
        }
        size = size.map(|v| (v * k).ceil());
        at = cells(s, size);
    }
    let mut c = Canvas::new(size);
    // The MFDs first: they keep their numbers on the MFD screen.
    at.sort_by_key(|(b, _)| !b.starts_with("mfd-"));
    for (b, r) in at {
        put(&mut c, b, r);
    }
    c
}

/// Whether a built-in screen is as it came, in this version or in one before some of its blocks
/// were there; `elsewhere`: the block was put somewhere else or hidden.
fn untouched(s: &Screen, elsewhere: impl Fn(&str) -> bool) -> bool {
    let want = was(&s.id);
    let all: Vec<&str> = want.iter().flat_map(|(_, b)| b.iter().copied()).collect();
    let here: Vec<&String> = blocks(s).collect();
    if here.len() < all.len() {
        let mut order = all.iter();
        let missing = |b: &&&str| !here.iter().any(|h| *h == **b);
        return !here.is_empty()
            && here.iter().all(|h| order.any(|b| b == h))
            && !all.iter().filter(missing).any(|b| elsewhere(b));
    }
    let [c] = &s.columns[..] else {
        return false;
    };
    let total: f32 = c.rows.iter().map(|r| sane(r.height)).sum();
    c.rows.len() == want.len()
        && c.rows.iter().zip(want).all(|(r, (share, blocks))| {
            r.blocks == *blocks && (sane(r.height) / total - share).abs() < 0.02
        })
}

impl Layout {
    /// Saved by such a version: every screen had columns then, a canvas too.
    pub fn is_old(&self) -> bool {
        self.screens.iter().any(|s| !s.columns.is_empty())
    }

    /// Makes canvases of its screens.
    pub(crate) fn modernize(&mut self) {
        if self.is_old() && self.device.is_none() {
            self.convert();
        }
        for s in &mut self.screens {
            s.columns.clear();
        }
        self.hidden.clear();
        self.floating.clear();
    }

    fn convert(&mut self) {
        self.screens.retain(|s| !RETIRED.contains(&s.id.as_str()));
        // A built-in screen that is newer than the layout.
        let known: Vec<String> = self.screens.iter().flat_map(blocks).cloned().collect();
        let placed = |b: &str| known.iter().chain(&self.hidden).any(|k| k == b);
        let mut new = Vec::new();
        for s in Layout::default().screens {
            let there = self.screens.iter().any(|o| o.id == s.id);
            let mut all = was(&s.id).iter().flat_map(|(_, b)| b.iter());
            if !there && !all.any(|b| placed(b)) {
                new.push(s);
            }
        }
        // Elsewhere than on the screen it came on.
        let hidden = self.hidden.clone();
        let homes: Vec<(String, String)> = self
            .screens
            .iter()
            .flat_map(|s| blocks(s).map(|b| (b.clone(), s.id.clone())))
            .collect();
        for s in &mut self.screens {
            if s.canvas != Canvas::default() {
                continue;
            }
            let elsewhere = |b: &str| {
                hidden.iter().any(|h| h == b) || homes.iter().any(|(x, id)| x == b && *id != s.id)
            };
            s.canvas = match Canvas::built_in(&s.id) {
                Some(c) if untouched(s, elsewhere) => c,
                _ => canvas(s),
            };
        }
        self.screens.append(&mut new);
        // TELEMETRY came before INTERACTION once, and nobody could change that.
        let at = |id: &str| self.screens.iter().position(|s| s.id == id);
        if let (Some(t), Some(i)) = (at(BUILT_IN[2]), at(BUILT_IN[1]))
            && t < i
        {
            self.screens.swap(t, i);
        }
        // A block in a window of its own: a screen in that window.
        let mut once = std::collections::HashSet::new();
        for f in std::mem::take(&mut self.floating) {
            let home = homes.iter().find(|(b, _)| *b == f.id);
            if home.is_none() || !once.insert(f.id.clone()) {
                continue;
            }
            let with_game = |s: &Screen| home.is_some_and(|h| h.1 == s.id) && s.with_game;
            let size = match f.window {
                _ if f.id.starts_with("mfd-") => [520.0, 520.0 * (1.0 + MFD_BAR)],
                Some([_, _, w, h]) if w > 1.0 && h > 1.0 => {
                    let k = (400.0 / w.min(h)).max(1.0);
                    [w * k, h * k]
                }
                _ => [820.0, 460.0],
            };
            let mut c = Canvas::new(size);
            let [w, h] = c.size;
            put(&mut c, &f.id, [0.0, 0.0, w, h]);
            let screen = Screen {
                id: self.free_id(),
                name: self.free_name(name(&f.id)),
                detached: true,
                window: f.window,
                on_top: f.on_top,
                with_game: self.screens.iter().any(with_game),
                canvas: c,
                ..Default::default()
            };
            self.screens.push(screen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::PANEL;

    fn read(text: &str) -> Layout {
        let mut l: Layout = toml::from_str(text).unwrap();
        assert!(l.is_old());
        l.normalize();
        assert!(!l.is_old() && l.hidden.is_empty() && l.floating.is_empty());
        let mut again = l.clone();
        again.normalize();
        assert_eq!(again, l, "already normal");
        let text = toml::to_string_pretty(&l).unwrap();
        assert!(!text.contains("columns") && !text.contains("hidden"));
        assert_eq!(toml::from_str::<Layout>(&text).unwrap(), l);
        l
    }

    /// A screen of one column as it was saved.
    fn screen(id: &str, rows: &[(f32, &[&str])]) -> String {
        let mut t = format!("[[screens]]\nid = \"{id}\"\nname = \"\"\ndetached = false\n");
        t += "[[screens.columns]]\nwidth = 1.0\nrows = [";
        for (h, b) in rows {
            t += &format!("{{ height = {h:?}, blocks = {b:?} }},");
        }
        t + "]\n"
    }

    fn kinds(s: &Screen) -> Vec<&str> {
        s.canvas.elements.iter().map(|e| e.kind.as_str()).collect()
    }

    #[test]
    fn the_screens_as_they_came_are_the_new_ones() {
        let all = BUILT_IN.map(|id| screen(id, was(id)));
        assert_eq!(read(&all.concat()), Layout::default());
        // TELEMETRY in the middle, before it had the shards; the MFDs alone; no INTERACTION yet.
        let telemetry = screen(
            "telemetry",
            &[(0.15, &["session-info"]), (0.85, &["live-charts"])],
        );
        let first = "[[screens]]\nid = \"mfds\"\n\
            [[screens.columns]]\nwidth = 0.5\nrows = [{ height = 1.0, blocks = [\"mfd-1\"] }]\n\
            [[screens.columns]]\nwidth = 0.5\nrows = [{ height = 1.0, blocks = [\"mfd-2\"] }]\n";
        assert_eq!(read(&format!("{first}{telemetry}")), Layout::default());
        // Only the classic ones.
        let classic = screen("flight", &[(1.0, &["pfd"])]);
        assert_eq!(read(&classic), Layout::default());
    }

    #[test]
    fn what_the_user_arranged_stays_where_it_was() {
        let text = [
            "hidden = [\"session-info\"]\n".to_string(),
            screen("mfds", was("mfds")),
            // Emotes taken away, the charts over the character's actions.
            screen(
                "interaction",
                &[(0.6, &["live-charts"]), (0.4, &["character-actions"])],
            ),
            screen("telemetry", &[(1.0, &["shard-stats"])]),
            screen("screen-1", &[(1.0, &["emotes", "nonsense"])]),
            screen("screen-2", &[]),
        ];
        let l = read(&text.concat());
        let ids: Vec<&str> = l.screens.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            ["mfds", "interaction", "telemetry", "screen-1", "screen-2"]
        );
        assert_eq!(l.screens[0], Layout::default().screens[0]);
        assert_eq!(kinds(&l.screens[1]), ["live-charts", "character-actions"]);
        let [a, b] = [0, 1].map(|i| l.screens[1].canvas.elements[i].rect);
        assert!(a[3] > b[3] && (b[1] - a[1] - a[3] - GAP).abs() < 0.1);
        assert_eq!(kinds(&l.screens[2]), ["shard-stats"]);
        assert_eq!(kinds(&l.screens[3]), ["emotes"]);
        assert!(kinds(&l.screens[4]).is_empty());
    }

    #[test]
    fn narrow_columns_come_out_side_by_side() {
        let column = |b: &str| {
            format!(
                "[[screens.columns]]\nwidth = 0.33\n\
                 rows = [{{ height = 0.3, blocks = [\"{b}\"] }}, \
                 {{ height = 0.7, blocks = [\"emotes\", \"mfd-1\"] }}]\n"
            )
        };
        let l = read(&format!(
            "[[screens]]\nid = \"screen-1\"\n{}{}{}",
            column("live-charts"),
            column("shard-stats"),
            column("session-info")
        ));
        let c = &l
            .screens
            .iter()
            .find(|s| s.id == "screen-1")
            .unwrap()
            .canvas;
        assert_eq!(c.elements.len(), 9);
        for (i, a) in c.elements.iter().enumerate() {
            for b in &c.elements[i + 1..] {
                let (a, b) = (a.rect, b.rect);
                let hit = |k: usize| a[k] + 0.1 < b[k] + b[k + 2] && b[k] + 0.1 < a[k] + a[k + 2];
                assert!(!(hit(0) && hit(1)), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_canvas_stays_as_it_is_and_a_window_becomes_a_screen() {
        let canvas = "[[screens]]\nid = \"screen-1\"\nname = \"Wide\"\ndetached = true\n\
            with_game = true\n[[screens.columns]]\nwidth = 1.0\nrows = []\n\
            [screens.canvas]\nsize = [2608.0, 720.0]\n[[screens.canvas.elements]]\nid = 4\n\
            kind = \"mfd\"\npage = \"weapons\"\nrect = [10.0, 10.0, 600.0, 648.0]\n";
        let text = [
            screen("mfds", was("mfds")),
            screen("interaction", was("interaction")),
            screen("telemetry", was("telemetry")),
            canvas.into(),
            "[[floating]]\nid = \"mfd-2\"\nwindow = [5.0, 6.0, 400.0, 432.0]\non_top = true\n\
             [[floating]]\nid = \"gone\"\n"
                .into(),
        ];
        let l = read(&text.concat());
        assert_eq!(l.screens.len(), 5);
        assert_eq!(l.screens[..3], Layout::default().screens[..]);
        let wide = &l.screens[3];
        assert!(wide.detached && wide.with_game && wide.name == "Wide");
        assert_eq!(
            (wide.canvas.size, kinds(wide)),
            ([2608.0, 720.0], vec![MFD])
        );
        assert_eq!(wide.canvas.elements[0].id, 4);
        let own = &l.screens[4];
        assert_eq!((own.id.as_str(), own.name.as_str()), ("screen-2", "MFD 2"));
        assert!(own.detached && own.on_top == Some(true) && !own.with_game);
        assert_eq!(own.window, Some([5.0, 6.0, 400.0, 432.0]));
        assert_eq!(own.canvas.elements[0].page, "status");
        assert!(!kinds(own).contains(&PANEL));
    }
}
