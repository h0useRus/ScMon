//! Reads the scan signature ("7,200") off a picture of the cockpit's scanner.
//!
//! Adapted from Smart Citizen (`src/utils/sco_digit_reader.py`), Copyright 2026 Osiris DevWorks,
//! LLC, Apache License 2.0 (see NOTICE); changed: ported to Rust, Drake's digits (tools/scan) and
//! `CLEAR_*` added. How it works, and every other number below, are theirs, found on many real
//! pictures:
//!
//! 1. The pixels brighter than a threshold are ink. Red first: the digits have a white core, and
//!    red keeps their shape best. Blue where red gives nothing known (over snow the panel is as
//!    red as the digits), green last. Runs wider than a digit (panel edges) are dropped.
//! 2. Connected blobs as tall as a digit are chained along a line. Touching digits are cut
//!    apart, a comma grown onto a digit is peeled off. A row counts only with a comma before
//!    its last three digits and nothing after them ("12,000 µSCU" is cargo).
//! 3. Every digit is compared with the reference digits (digits.txt) on a coarse grid.
//! 4. A number that is a known deposit is preferred, with the runners-up of unclear digits.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::signatures::decode;

/// The height of a digit on a screen 1600 pixels high.
pub const DIGIT_PX_AT_1600: f64 = 11.0;

const RED: &[u8] = &[180, 210, 150];
const BLUE: &[u8] = &[210, 230, 180, 245];
const GREEN: &[u8] = &[250];
/// Sizes looked for, against the expected one: a wide field of view draws the cockpit smaller.
const SCALES: [f64; 2] = [1.0, 0.7];
const GRID: (usize, usize) = (4, 7);
/// Digits this close to the best one are tried too, at most `ALT_COUNT` with it.
const ALT_MARGIN: f64 = 0.15;
const ALT_COUNT: usize = 4;
/// Narrower than this share of the row's height a glyph can only be a 1.
const NARROW: f64 = 0.34;
const MIN_SCORE: f64 = 0.80;
/// For a number no deposit has: every digit at least this good.
const MIN_UNKNOWN_SCORE: f64 = 0.85;
/// Or, only for such a number, this good and this much better than any other digit.
const CLEAR_SCORE: f64 = 0.70;
const CLEAR_LEAD: f64 = 0.20;
const FRINGE_PX: usize = 2;
const WHITE_LEVEL: f64 = 0.7;
const MIN_WHITE: f64 = 0.45;
const TALL_MIN: f64 = 0.75;
const TALL_MAX: f64 = 1.35;
const COMMA_HEIGHT: f64 = 0.6;
const COMMA_WIDTH: f64 = 0.5;
const COMMA_JOINED_MAX: f64 = 1.7;
const MAX_JOINED_WIDTH: f64 = 2.6;
const MIN_PART_WIDTH: f64 = 0.3;
const TRAILING_GAP: f64 = 1.0;
const TRAILING_MIN_HEIGHT: f64 = 0.4;
const TRAILING_DROP: f64 = 0.4;

/// A picture, one byte per pixel and color.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub red: Vec<u8>,
    pub green: Vec<u8>,
    pub blue: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Blob {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Blob {
    fn right(self) -> i32 {
        self.x + self.w
    }

    fn bottom(self) -> i32 {
        self.y + self.h
    }

    fn is_digit_tall(self, digit: f64) -> bool {
        (TALL_MIN * digit..=TALL_MAX * digit).contains(&f64::from(self.h))
    }

    fn is_comma_sized(self, digit: f64) -> bool {
        f64::from(self.h) <= COMMA_HEIGHT * digit && f64::from(self.w) <= COMMA_WIDTH * digit
    }
}

/// Which pixels are ink.
struct Mask {
    width: usize,
    height: usize,
    ink: Vec<bool>,
}

impl Mask {
    fn new(width: usize, channel: &[u8], threshold: u8, max_run: usize) -> Self {
        let mut ink: Vec<bool> = channel.iter().map(|v| *v >= threshold).collect();
        for row in ink.chunks_mut(width) {
            for run in row.chunk_by_mut(|a, b| a == b) {
                if run[0] && run.len() > max_run {
                    run.fill(false);
                }
            }
        }
        Self {
            width,
            height: channel.len() / width,
            ink,
        }
    }

    fn at(&self, x: i32, y: i32) -> bool {
        self.ink[y as usize * self.width + x as usize]
    }

    /// The boxes of the connected ink, corners count as touching.
    fn blobs(&self) -> Vec<Blob> {
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        // Per run of ink: x from and to (inclusive), y; joined to those it touches in the row
        // above.
        let mut runs: Vec<(i32, i32, i32)> = Vec::new();
        let mut parent: Vec<usize> = Vec::new();
        let mut above = 0..0;
        for y in 0..self.height {
            let row = &self.ink[y * self.width..(y + 1) * self.width];
            let first = runs.len();
            let mut x = 0;
            for run in row.chunk_by(|a, b| a == b) {
                let (from, to) = (x as i32, (x + run.len()) as i32 - 1);
                x += run.len();
                if !run[0] {
                    continue;
                }
                let id = runs.len();
                runs.push((from, to, y as i32));
                parent.push(id);
                for a in above.clone() {
                    if runs[a].0 <= to + 1 && runs[a].1 >= from - 1 {
                        let (a, b) = (root(&mut parent, a), root(&mut parent, id));
                        parent[a.max(b)] = a.min(b);
                    }
                }
            }
            above = first..runs.len();
        }
        let mut boxes: BTreeMap<usize, (i32, i32, i32, i32)> = BTreeMap::new();
        for (i, (from, to, y)) in runs.iter().enumerate() {
            let b = boxes
                .entry(root(&mut parent, i))
                .or_insert((*from, *y, *to, *y));
            *b = (b.0.min(*from), b.1.min(*y), b.2.max(*to), b.3.max(*y));
        }
        boxes
            .into_values()
            .map(|(x0, y0, x1, y1)| Blob {
                x: x0,
                y: y0,
                w: x1 - x0 + 1,
                h: y1 - y0 + 1,
            })
            .collect()
    }

    /// The box of the ink in these columns of `b`, as wide as they are.
    fn trimmed(&self, from: i32, to: i32, b: Blob) -> Option<Blob> {
        let mut rows = (b.y..b.bottom()).filter(|y| (from..to).any(|x| self.at(x, *y)));
        let first = rows.next()?;
        let last = rows.next_back().unwrap_or(first);
        Some(Blob {
            x: from,
            y: first,
            w: to - from,
            h: last - first + 1,
        })
    }

    /// Cuts touching digits apart where the least ink is; nothing when it is too wide for that.
    fn split(&self, b: Blob, digit: f64, parts: &mut Vec<Blob>) {
        if f64::from(b.w) <= digit {
            parts.push(b);
            return;
        }
        let min_part = ((MIN_PART_WIDTH * f64::from(b.h)).round_ties_even() as i32).max(2);
        if f64::from(b.w) > MAX_JOINED_WIDTH * digit || b.w < 2 * min_part + 1 {
            return;
        }
        let ink = |i: i32| (b.y..b.bottom()).filter(|y| self.at(b.x + i, *y)).count();
        let cut = (min_part..b.w - min_part).min_by_key(|i| (ink(*i), (2 * i + 1 - b.w).abs()));
        let Some(cut) = cut else { return };
        for (from, to) in [(b.x, b.x + cut), (b.x + cut + 1, b.right())] {
            if let Some(part) = self.trimmed(from, to, b) {
                self.split(part, digit, parts);
            }
        }
    }

    /// A digit and the comma grown onto its foot: outer columns with ink only in the lower half
    /// that reach below the digit.
    fn peel_comma(&self, b: Blob) -> (Blob, Option<Blob>) {
        let middle = f64::from(b.y) + f64::from(b.h) / 2.0;
        for from_left in [true, false] {
            let mut n = 0;
            let mut to_bottom = false;
            while n < b.w {
                let x = if from_left {
                    b.x + n
                } else {
                    b.right() - 1 - n
                };
                let first = (b.y..b.bottom()).find(|y| self.at(x, *y));
                if first.is_none_or(|y| f64::from(y) < middle) {
                    break;
                }
                to_bottom |= self.at(x, b.bottom() - 1);
                n += 1;
            }
            if n == 0 || n == b.w || f64::from(n) > COMMA_WIDTH * f64::from(b.h) || !to_bottom {
                continue;
            }
            let (comma, digit) = if from_left {
                ((b.x, b.x + n), (b.x + n, b.right()))
            } else {
                ((b.right() - n, b.right()), (b.x, b.right() - n))
            };
            if let (Some(c), Some(d)) = (
                self.trimmed(comma.0, comma.1, b),
                self.trimmed(digit.0, digit.1, b),
            ) && c.bottom() > d.bottom()
            {
                return (d, Some(c));
            }
        }
        (b, None)
    }
}

/// Four or five digits on a line, with its top and baseline.
struct Row {
    digits: Vec<Blob>,
    top: i32,
    base: i32,
}

/// The rows shaped like `N,NNN` or `NN,NNN` with digits about `digit` pixels high.
fn rows(mask: &Mask, blobs: &[Blob], digit: f64) -> Vec<Row> {
    let mut commas: Vec<Blob> = blobs
        .iter()
        .copied()
        .filter(|b| b.is_comma_sized(TALL_MAX * digit))
        .collect();
    let mut digits = Vec::new();
    for b in blobs {
        let mut b = *b;
        if !(TALL_MIN * digit..=COMMA_JOINED_MAX * digit).contains(&f64::from(b.h)) {
            continue;
        }
        if !b.is_digit_tall(digit) || 2 * b.w > b.h {
            let (d, comma) = mask.peel_comma(b);
            commas.extend(comma);
            b = d;
        }
        if b.is_digit_tall(digit) {
            let mut parts = Vec::new();
            mask.split(b, digit, &mut parts);
            digits.extend(parts.into_iter().filter(|p| p.is_digit_tall(digit)));
        }
    }
    digits.sort_unstable();

    let mut found = Vec::new();
    let mut used = vec![false; digits.len()];
    for i in 0..digits.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut last = digits[i];
        let mut chain = vec![last];
        for j in i + 1..digits.len() {
            if used[j] {
                continue;
            }
            let next = digits[j];
            let gap = next.x - last.right();
            if f64::from(gap) > 1.6 * digit {
                if f64::from(next.x) > f64::from(last.x) + 3.0 * digit {
                    break;
                }
                continue;
            }
            if gap >= -1
                && (next.y - last.y).abs() <= 2
                && (next.bottom() - last.bottom()).abs() <= 2
            {
                chain.push(next);
                last = next;
                used[j] = true;
            }
        }
        if chain.len() < 4 {
            continue;
        }
        let mut bottoms: Vec<i32> = chain.iter().map(|b| b.bottom()).collect();
        bottoms.sort_unstable();
        let base = bottoms[bottoms.len() / 2];
        let top = chain.iter().map(|b| b.y).min().unwrap_or(0);
        let tall = f64::from(base - top);
        let has_comma = |k: usize| {
            let (left, right) = (chain[k], chain[k + 1]);
            commas.iter().any(|c| {
                left.right() - 1 <= c.x
                    && c.right() <= right.x + 1
                    && base - 2 <= c.bottom()
                    && f64::from(c.bottom()) <= f64::from(base) + 0.5 * tall
                    && f64::from(c.y) >= f64::from(top) + 0.5 * tall
                    && c.is_comma_sized(tall)
            })
        };
        // The comma after the first or the second digit, exactly three behind it.
        let comma = (0..2).find(|k| chain.len() >= k + 4 && has_comma(*k));
        if let Some(k) = comma
            && chain.len() == k + 4
            && !goes_on(&chain, top, base, blobs)
        {
            found.push(Row {
                digits: chain,
                top,
                base,
            });
        }
    }
    found
}

/// Something is written right after the last digit: a unit.
fn goes_on(row: &[Blob], top: i32, base: i32, blobs: &[Blob]) -> bool {
    let (top, base) = (f64::from(top), f64::from(base));
    let tall = base - top;
    let right = row.iter().map(|b| b.right()).max().unwrap_or(0);
    blobs.iter().any(|b| {
        let (x, y, h) = (f64::from(b.x), f64::from(b.y), f64::from(b.h));
        b.x >= right - 1
            && x <= f64::from(right) + TRAILING_GAP * tall
            && (TRAILING_MIN_HEIGHT * tall..=TALL_MAX * tall).contains(&h)
            && top - TRAILING_DROP * tall <= y
            && y < base
            && top + 0.5 * tall < y + h
            && y + h <= base + TRAILING_DROP * tall
    })
}

type Features = [f64; GRID.0 * GRID.1];

/// A glyph on the coarse grid, as a unit vector around its mean. `pixels` row by row.
fn features(pixels: &[u8], w: usize) -> Features {
    let h = pixels.len() / w;
    let lo = f64::from(*pixels.iter().min().unwrap_or(&0));
    let hi = f64::from(*pixels.iter().max().unwrap_or(&0));
    let mut out = [0.0; GRID.0 * GRID.1];
    let cell = |g: usize, of: usize, len: usize| {
        let at = |g: usize| (g * len) as f64 / of as f64;
        (at(g), at(g + 1))
    };
    let within = |from: f64, to: f64, len: usize| from as usize..len.min((to + 0.999) as usize);
    for gy in 0..GRID.1 {
        let (y0, y1) = cell(gy, GRID.1, h);
        for gx in 0..GRID.0 {
            let (x0, x1) = cell(gx, GRID.0, w);
            let (mut total, mut area) = (0.0, 0.0);
            for y in within(y0, y1, h) {
                let wy = ((y + 1) as f64).min(y1) - (y as f64).max(y0);
                for x in within(x0, x1, w) {
                    let wx = ((x + 1) as f64).min(x1) - (x as f64).max(x0);
                    total += wy * wx * f64::from(pixels[y * w + x]);
                    area += wy * wx;
                }
            }
            out[gy * GRID.0 + gx] = (total / area - lo) / (hi - lo + 1e-9);
        }
    }
    let mean = out.iter().sum::<f64>() / out.len() as f64;
    out.iter_mut().for_each(|v| *v -= mean);
    let norm = out.iter().map(|v| v * v).sum::<f64>().sqrt();
    if norm > 0.0 {
        out.iter_mut().for_each(|v| *v /= norm);
    }
    out
}

/// A reference digit: which one, its width and its pixels.
fn samples() -> impl Iterator<Item = (u8, usize, Vec<u8>)> {
    include_str!("digits.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split(' ');
            let digit = f.next()?.parse().ok()?;
            let width = f.next()?.parse().ok()?;
            let hex = f.nth(1)?;
            let pixels: Option<Vec<u8>> = (0..hex.len() / 2)
                .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
                .collect();
            Some((digit, width, pixels?))
        })
}

/// How well each digit fits, the best first.
fn rank(pixels: &[u8], w: usize) -> Vec<(f64, u8)> {
    static REFERENCES: OnceLock<Vec<(u8, Features)>> = OnceLock::new();
    let references =
        REFERENCES.get_or_init(|| samples().map(|(d, w, p)| (d, features(&p, w))).collect());
    let f = features(pixels, w);
    let mut best = [f64::NEG_INFINITY; 10];
    for (digit, r) in references {
        let score: f64 = f.iter().zip(r).map(|(a, b)| a * b).sum();
        let b = &mut best[usize::from(*digit)];
        *b = b.max(score);
    }
    let mut ranked: Vec<(f64, u8)> = best.into_iter().zip(0..).collect();
    ranked.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    ranked
}

/// The number in a row and how well it fits.
fn read_row(p: &Picture, channel: &[u8], row: &Row, threshold: u8) -> Option<(f64, u32)> {
    let at = |x: i32, y: i32| channel[y as usize * p.width + x as usize];
    let mut options: Vec<Vec<(f64, u8)>> = Vec::new();
    let mut clear = true;
    for b in &row.digits {
        let inked = |x: &i32| (row.top..row.base).any(|y| at(*x, y) >= threshold);
        let from = (b.x..b.right()).find(inked)?;
        let to = (b.x..b.right()).rev().find(inked)?;
        let pixels: Vec<u8> = (row.top..row.base)
            .flat_map(|y| (from..=to).map(move |x| at(x, y)))
            .collect();
        let mut ranked = rank(&pixels, (to - from + 1) as usize);
        let good = ranked[0].0;
        clear &=
            good >= MIN_UNKNOWN_SCORE || (good >= CLEAR_SCORE && good - ranked[1].0 >= CLEAR_LEAD);
        // No number begins with a zero: the best digits are not what is read.
        clear &= !options.is_empty() || ranked[0].1 != 0;
        if f64::from(b.w) < NARROW * f64::from(row.base - row.top) {
            clear &= ranked[0].1 == 1;
            ranked.retain(|(_, d)| *d == 1);
        } else {
            let best = ranked[0].0;
            ranked.truncate(ALT_COUNT);
            ranked.retain(|(s, _)| best - s <= ALT_MARGIN);
        }
        options.push(ranked);
    }
    // Every combination: the score, the worst digit's, the number.
    let mut all = vec![(0.0, f64::INFINITY, 0u32)];
    for digits in &options {
        all = all
            .iter()
            .flat_map(|(sum, worst, n)| {
                digits
                    .iter()
                    .map(move |(s, d)| (sum + s, f64::min(*worst, *s), n * 10 + u32::from(*d)))
            })
            .collect();
    }
    let n = options.len();
    let smallest = 10u32.pow(n as u32 - 1);
    let mut any: Option<(f64, f64, u32)> = None;
    let mut known: Option<(f64, u32)> = None;
    for (sum, worst, value) in all {
        // A number does not begin with a zero.
        if value < smallest {
            continue;
        }
        let score = sum / n as f64;
        if any.is_none_or(|a| score > a.0) {
            any = Some((score, worst, value));
        }
        if known.is_none_or(|k| score > k.0) && !decode(value).is_empty() {
            known = Some((score, value));
        }
    }
    known.filter(|k| k.0 >= MIN_SCORE).or_else(|| {
        any.filter(|a| a.1 >= MIN_UNKNOWN_SCORE || clear && decode(a.2).is_empty())
            .map(|a| (a.0, a.2))
    })
}

/// Most of the row's ink is white, not a red warning or a green marker.
fn is_white(p: &Picture, channel: &[u8], row: &Row, threshold: u8) -> bool {
    let from = row.digits.first().map_or(0, |b| b.x) as usize;
    let to = row.digits.iter().map(|b| b.right()).max().unwrap_or(0) as usize;
    let (mut inked, mut white) = (0u32, 0u32);
    for y in row.top as usize..row.base as usize {
        let line = y * p.width;
        for x in from..to {
            let v = channel[line + x];
            if v < threshold {
                continue;
            }
            inked += 1;
            let near = line + x.saturating_sub(FRINGE_PX)..line + p.width.min(x + FRINGE_PX + 1);
            let need = WHITE_LEVEL * f64::from(v);
            let reaches = |c: &[u8]| c[near.clone()].iter().any(|v| f64::from(*v) >= need);
            if reaches(&p.green) && reaches(&p.blue) {
                white += 1;
            }
        }
    }
    inked > 0 && f64::from(white) >= MIN_WHITE * f64::from(inked)
}

/// The signature in the picture, a known deposit's if there is one; `digit` is the expected
/// height of its digits in pixels.
pub fn read(p: &Picture, digit: f64) -> Option<u32> {
    let size = p.width * p.height;
    if size == 0 || [&p.red, &p.green, &p.blue].iter().any(|c| c.len() != size) {
        return None;
    }
    let better = |best: &mut Option<(f64, u32)>, r: (f64, u32)| {
        if best.is_none_or(|b| r.0 > b.0) {
            *best = Some(r);
        }
    };
    let mut unknown = None;
    for (channel, thresholds) in [(&p.red, RED), (&p.blue, BLUE), (&p.green, GREEN)] {
        let mut known = None;
        for threshold in thresholds {
            let mask = Mask::new(p.width, channel, *threshold, (1.2 * digit) as usize);
            let blobs = mask.blobs();
            let mut here = None;
            for row in SCALES.iter().flat_map(|s| rows(&mask, &blobs, digit * s)) {
                if !is_white(p, channel, &row, *threshold) {
                    continue;
                }
                let Some(r) = read_row(p, channel, &row, *threshold) else {
                    continue;
                };
                better(&mut here, r);
                if !decode(r.1).is_empty() {
                    better(&mut known, r);
                }
            }
            if let Some(r) = here {
                better(&mut unknown, r);
            }
        }
        if let Some((_, value)) = known {
            return Some(value);
        }
    }
    unknown.map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_digit_has_samples() {
        let lines = include_str!("digits.txt").lines();
        let n = lines.filter(|l| !l.starts_with('#')).count();
        let all: Vec<_> = samples().collect();
        assert_eq!(all.len(), n);
        for d in 0..10 {
            assert!(all.iter().any(|(s, ..)| *s == d), "{d}");
        }
        assert!(all.iter().all(|(_, w, p)| *w > 0 && p.len() % w == 0));
    }

    /// A picture of `text`, set from the reference digits 11 pixels high, in `color`.
    fn written(text: &str, color: [f64; 3]) -> Picture {
        const H: usize = 11;
        let (width, height) = (120, 40);
        let mut level = vec![20u8; width * height];
        let mut x = 20;
        for c in text.chars() {
            let Some(d) = c.to_digit(10) else {
                if c == ',' {
                    for y in 19..23 {
                        level[y * width + x..y * width + x + 2].fill(255);
                    }
                }
                x += 4;
                continue;
            };
            let glyph = samples().find(|(s, w, p)| u32::from(*s) == d && p.len() / w == H);
            let (_, w, pixels) = glyph.expect("a sample of this height");
            for (i, row) in pixels.chunks(w).enumerate() {
                let at = (10 + i) * width + x;
                level[at..at + w].copy_from_slice(row);
            }
            x += w + 2;
        }
        let channel = |k: f64| level.iter().map(|v| (f64::from(*v) * k) as u8).collect();
        Picture {
            width,
            height,
            red: channel(color[0]),
            green: channel(color[1]),
            blue: channel(color[2]),
        }
    }

    #[test]
    fn numbers_are_read() {
        for (text, value) in [
            ("7,200", 7_200),
            ("10,200", 10_200),
            ("17,080", 17_080),
            ("4,000", 4_000),
        ] {
            let p = written(text, [1.0; 3]);
            assert_eq!(read(&p, DIGIT_PX_AT_1600), Some(value), "{text}");
        }
    }

    #[test]
    fn other_text_is_not() {
        // No comma, too many digits, a red warning, nothing at all.
        for text in ["7200", "127,200", ""] {
            let p = written(text, [1.0; 3]);
            assert_eq!(read(&p, DIGIT_PX_AT_1600), None, "{text}");
        }
        let red = written("7,200", [1.0, 0.2, 0.2]);
        assert_eq!(read(&red, DIGIT_PX_AT_1600), None);
        let empty = Picture {
            width: 0,
            height: 0,
            red: vec![],
            green: vec![],
            blue: vec![],
        };
        assert_eq!(read(&empty, DIGIT_PX_AT_1600), None);
    }

    /// Smart Citizen's real pictures, named by what is on them (`g1_7200.png`,
    /// `hud10_none.png`): game pictures stay out of this repository. With a copy of theirs:
    /// `SCAN_PICTURES=<smart-citizen>/tests/fixtures/sco cargo test -p scmon real_pictures -- --ignored`.
    #[test]
    #[ignore = "needs Smart Citizen's pictures"]
    fn real_pictures() {
        let dir = std::env::var("SCAN_PICTURES").expect("SCAN_PICTURES");
        let (mut n, mut wrong) = (0, Vec::new());
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let name = f.path().file_stem().unwrap().to_string_lossy().to_string();
            let picture = image::open(f.path()).unwrap().to_rgb8();
            let channel = |c: usize| picture.pixels().map(|p| p.0[c]).collect();
            let p = Picture {
                width: picture.width() as usize,
                height: picture.height() as usize,
                red: channel(0),
                green: channel(1),
                blue: channel(2),
            };
            // Those were taken on a screen 1440 pixels high.
            let screen = if name.starts_with("hdr") {
                1440.0
            } else {
                1600.0
            };
            let got = read(&p, DIGIT_PX_AT_1600 * screen / 1600.0);
            let want = name.split('_').nth(1).and_then(|v| v.parse().ok());
            n += 1;
            if got != want {
                wrong.push((name, got));
            }
        }
        assert!(n > 0 && wrong.is_empty(), "{n} pictures, wrong: {wrong:?}");
    }
}
