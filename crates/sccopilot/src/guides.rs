//! Where an element of a canvas lands when it is dragged or pulled, like shapes in a slide
//! editor: its edges and its middle snap to the other elements' and the canvas's, it takes the
//! spacing two neighbours have, else it goes to the grid; and the guides that show what it lines
//! up with.

use crate::canvas::GAP;

/// How near an edge comes to a line before it snaps to it, else to the grid.
const NEAR: f32 = 9.0;
/// Nearer than this is the same place.
const SAME: f32 = 0.5;

type Place = [f32; 4];

/// Drawn while an element is dragged or pulled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// Edges or middles in one line.
    Line { a: [f32; 2], b: [f32; 2] },
    /// One of the equal gaps of a row or column.
    Gap { a: [f32; 2], b: [f32; 2] },
}

/// How a drag lands, by the keys held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    /// To lines and the grid; not with Alt.
    pub snap: bool,
    /// The sides each by itself (Ctrl), else the element keeps its shape.
    pub free: bool,
}

impl Default for Hold {
    fn default() -> Self {
        Self {
            snap: true,
            free: false,
        }
    }
}

fn point(k: usize, along: f32, across: f32) -> [f32; 2] {
    let mut p = [across; 2];
    p[k] = along;
    p
}

fn ends(r: &Place, k: usize) -> (f32, f32) {
    (r[k], r[k] + r[k + 2])
}

/// The others beside `r` on its row (`k` = 0) or column (1), in order.
fn neighbours(r: &Place, others: &[Place], k: usize) -> Vec<Place> {
    let (a, b) = ends(r, 1 - k);
    let mut line: Vec<Place> = others
        .iter()
        .copied()
        .filter(|o| {
            let (c, d) = ends(o, 1 - k);
            c < b - SAME && a < d - SAME
        })
        .collect();
    line.sort_by(|a, b| a[k].total_cmp(&b[k]));
    line
}

/// The way from `edges` to the nearest of `lines`, when one is near.
fn nearest(edges: &[f32], lines: &[f32]) -> Option<f32> {
    edges
        .iter()
        .flat_map(|e| lines.iter().map(move |l| l - e))
        .filter(|d| d.abs() <= NEAR)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

fn to_grid(v: f32) -> f32 {
    (v / GAP).round() * GAP - v
}

/// The lines edges align to along an axis: the canvas's edges, the others' and the usual gap
/// beside them.
fn edges(others: &[Place], end: f32, k: usize) -> Vec<f32> {
    let mut v = vec![0.0, GAP, end - GAP, end];
    for o in others {
        let (a, b) = ends(o, k);
        v.extend([a - GAP, a, b, b + GAP]);
    }
    v
}

/// How far `r` goes along axis `k` to snap.
pub fn moved(r: &Place, others: &[Place], end: f32, k: usize) -> f32 {
    let (a, b) = ends(r, k);
    let mut ways: Vec<f32> = Vec::new();
    ways.extend(nearest(&[a, b], &edges(others, end, k)));
    let middles: Vec<f32> = others
        .iter()
        .map(|o| o[k] + o[k + 2] / 2.0)
        .chain([end / 2.0])
        .collect();
    ways.extend(nearest(&[(a + b) / 2.0], &middles));
    // The spacing of two neighbours, on either side of them or between them.
    for pair in neighbours(r, others, k).windows(2) {
        let ((first, c), (d, last)) = (ends(&pair[0], k), ends(&pair[1], k));
        let gap = d - c;
        if gap > SAME {
            ways.extend(nearest(&[a], &[last + gap]));
            ways.extend(nearest(&[b], &[first - gap]));
            if gap > r[k + 2] {
                ways.extend(nearest(&[(a + b) / 2.0], &[(c + d) / 2.0]));
            }
        }
    }
    ways.into_iter()
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or_else(|| to_grid(a))
}

/// How far the far edge of `r` goes along axis `k` to snap.
pub fn pulled(r: &Place, others: &[Place], end: f32, k: usize) -> f32 {
    let edge = ends(r, k).1;
    nearest(&[edge], &edges(others, end, k)).unwrap_or_else(|| to_grid(edge))
}

/// What `r` lines up with now; `sizing`: only the edges that are pulled count.
pub fn of(r: &Place, others: &[Place], size: [f32; 2], sizing: bool) -> Vec<Guide> {
    let mut found = Vec::new();
    for k in [0, 1] {
        let (a, b) = ends(r, k);
        let middle = (a + b) / 2.0;
        for (at, is_middle) in [(a, false), (middle, true), (b, false)] {
            if sizing && at != b {
                continue;
            }
            let on = |o: &&Place| {
                let (c, d) = ends(o, k);
                if is_middle {
                    ((c + d) / 2.0 - at).abs() < SAME
                } else {
                    (c - at).abs() < SAME || (d - at).abs() < SAME
                }
            };
            let (mut from, mut to) = ends(r, 1 - k);
            let mut any = false;
            for o in others.iter().filter(on) {
                let (c, d) = ends(o, 1 - k);
                (from, to, any) = (from.min(c), to.max(d), true);
            }
            if is_middle && (size[k] / 2.0 - at).abs() < SAME {
                (from, to, any) = (0.0, size[1 - k], true);
            }
            if any {
                found.push(Guide::Line {
                    a: point(k, at, from),
                    b: point(k, at, to),
                });
            }
        }
        found.extend(gaps(r, others, k));
    }
    found
}

/// The gaps beside `r` on its row or column that another one there equals, and those.
fn gaps(r: &Place, others: &[Place], k: usize) -> Vec<Guide> {
    let mut line = neighbours(r, others, k);
    let own = line.partition_point(|o| o[k] < r[k]);
    line.insert(own, *r);
    // Its left neighbour's number and the gap after it.
    let all: Vec<(usize, f32)> = line
        .windows(2)
        .enumerate()
        .map(|(i, p)| (i, ends(&p[1], k).0 - ends(&p[0], k).1))
        .filter(|(_, g)| *g > SAME)
        .collect();
    let beside = |i: usize| i == own || i + 1 == own;
    let equal = |(i, g): &(usize, f32)| {
        all.iter()
            .any(|(j, h)| i != j && (g - h).abs() < SAME && (beside(*i) || beside(*j)))
    };
    all.iter()
        .filter(|g| equal(g))
        .map(|(i, _)| {
            let (p, q) = (&line[*i], &line[i + 1]);
            // Where both are.
            let (a, b) = ends(p, 1 - k);
            let (c, d) = ends(q, 1 - k);
            let across = (a.max(c) + b.min(d)) / 2.0;
            Guide::Gap {
                a: point(k, ends(p, k).1, across),
                b: point(k, ends(q, k).0, across),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [1000.0, 700.0];

    #[test]
    fn middles_line_up() {
        let others = [[200.0, 100.0, 200.0, 100.0]];
        // Smaller and under it: its middle to the other's.
        let r = [264.0, 403.0, 80.0, 50.0];
        assert_eq!(moved(&r, &others, SIZE[0], 0), -4.0);
        let r = [260.0, 400.0, 80.0, 50.0];
        let line = Guide::Line {
            a: [300.0, 100.0],
            b: [300.0, 450.0],
        };
        assert_eq!(of(&r, &others, SIZE, false), [line]);
        // The canvas's own middle.
        let r = [456.0, 400.0, 80.0, 50.0];
        assert_eq!(moved(&r, &others, SIZE[0], 0), 4.0);
    }

    #[test]
    fn the_spacing_of_a_row_is_kept() {
        let others = [[100.0, 100.0, 80.0, 60.0], [215.0, 100.0, 80.0, 60.0]];
        // After them, before them, and between two far apart.
        let r = [326.0, 103.0, 80.0, 60.0];
        assert_eq!(moved(&r, &others, SIZE[0], 0), 4.0);
        let r = [330.0, 100.0, 80.0, 60.0];
        let shown = of(&r, &others, SIZE, false);
        for (a, b) in [(180.0, 215.0), (295.0, 330.0)] {
            let gap = Guide::Gap {
                a: [a, 130.0],
                b: [b, 130.0],
            };
            assert!(shown.contains(&gap), "{shown:?}");
        }
        let apart = [[100.0, 100.0, 80.0, 60.0], [415.0, 100.0, 80.0, 60.0]];
        let r = [262.0, 100.0, 63.0, 60.0];
        assert_eq!(moved(&r, &apart, SIZE[0], 0), 4.0);
        // On another row it is nothing to them.
        let r = [330.0, 400.0, 83.0, 63.0];
        let shown = of(&r, &others, SIZE, false);
        assert!(!shown.iter().any(|g| matches!(g, Guide::Gap { .. })));
    }

    #[test]
    fn only_the_pulled_edges_count_when_sizing() {
        let others = [[100.0, 300.0, 150.0, 60.0]];
        let r = [100.0, 100.0, 90.0, 47.0];
        assert!(of(&r, &others, SIZE, true).is_empty(), "level on the left");
        assert_eq!(of(&r, &others, SIZE, false).len(), 1);
        let r = [100.0, 100.0, 150.0, 47.0];
        assert_eq!(of(&r, &others, SIZE, true).len(), 1);
    }
}
