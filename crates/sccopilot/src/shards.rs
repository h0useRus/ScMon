//! SHARD, a block of the TELEMETRY panel: the shard the player is on (or one chosen in the list)
//! with the statistics of the whole visit, and beside it the servers of earlier visits. ScMon
//! records and keeps them (`/session/shards`); this block asks for them while it is shown, apart
//! from the stream: a ScMon that does not know them yet serves everything else.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Painter, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col};
use scmon_client::Error;
use scmon_model::*;

use crate::app::{CoPilot, cell_card};
use crate::playerview::{line, ping_color};

/// How often the present visit is asked for, and the whole list.
const NOW: Duration = Duration::from_secs(2);
const ALL: Duration = Duration::from_secs(60);
/// Visits in the list.
const SHOWN: usize = 300;

type Answer = Result<Vec<ShardVisit>, Error>;

#[derive(Default)]
pub struct Shards {
    /// The newest first.
    visits: Vec<ShardVisit>,
    /// The request in flight, and whether it is for the whole list.
    rx: Option<(Receiver<Answer>, bool)>,
    asked: Option<Instant>,
    listed: Option<Instant>,
    /// ScMon does not know them.
    too_old: bool,
    /// Only this region (`apse2`); empty: all.
    region: String,
    /// The visit chosen in the list; none: the newest.
    chosen: Option<(String, i64)>,
}

fn key(v: &ShardVisit) -> (String, i64) {
    (v.shard_id.clone(), v.joined_unix_ms)
}

impl Shards {
    fn take(&mut self, answer: Answer, whole: bool) {
        match answer {
            Ok(v) if whole => {
                self.visits = v;
                self.listed = Some(Instant::now());
                self.too_old = false;
            }
            Ok(v) => match (v.into_iter().next(), self.visits.first_mut()) {
                (Some(new), Some(first)) if key(&new) == key(first) => *first = new,
                (None, None) => {}
                // Another shard: the list has changed.
                _ => self.listed = None,
            },
            Err(Error::Api { status, .. }) => self.too_old = matches!(status, 403 | 404),
            Err(_) => {}
        }
    }

    /// Asks again when it is time.
    fn poll(&mut self, client: &scmon_client::Client, ctx: &egui::Context) {
        if let Some((rx, whole)) = &self.rx {
            match rx.try_recv() {
                Ok(answer) => {
                    let whole = *whole;
                    self.rx = None;
                    self.take(answer, whole);
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
            }
        }
        if self.asked.is_some_and(|t| t.elapsed() < NOW) {
            return;
        }
        self.asked = Some(Instant::now());
        let whole = self.listed.is_none_or(|t| t.elapsed() >= ALL);
        let (tx, rx) = mpsc::channel();
        let (client, ctx) = (client.clone(), ctx.clone());
        let limit = if whole { SHOWN } else { 1 };
        std::thread::spawn(move || {
            let _ = tx.send(client.get(&format!("session/shards?limit={limit}")));
            ctx.request_repaint();
        });
        self.rx = Some((rx, whole));
    }
}

/// `apse2`, or nothing for an id of another form.
fn region(v: &ShardVisit) -> &str {
    ShardId::parse(&v.shard_id).map_or("", |s| s.region())
}

/// The server's average frame rate: green from 20, red below 10.
fn fps_look(fps: f64) -> Color32 {
    if fps >= 20.0 {
        col::ok()
    } else if fps < 10.0 {
        col::bad()
    } else {
        col::text()
    }
}

/// Lost packets are worth a look above 5 %.
fn loss_look(ratio: f64) -> Color32 {
    // As it is shown, to a tenth of a percent.
    if (ratio * 1000.0).round() > 50.0 {
        col::bad()
    } else {
        col::text()
    }
}

/// `01:02:03`.
fn length(v: &ShardVisit, now_ms: i64) -> String {
    let s = (v.left_unix_ms.unwrap_or(now_ms) - v.joined_unix_ms).max(0) / 1000;
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

/// `29 Dec`, for a time already moved to the local one.
pub fn day_month(local_s: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, m, d) = civil_from_days(local_s.div_euclid(86_400));
    format!("{d} {}", MONTHS[(m as usize - 1).min(11)])
}

/// `29 Dec 22:43`, the same way.
fn date(local_s: i64) -> String {
    let s = local_s.rem_euclid(86_400);
    let (h, m) = (s / 3600, s % 3600 / 60);
    format!("{} {h:02}:{m:02}", day_month(local_s))
}

/// A row of the statistics: what, the three numbers, the average's color and the highest's.
type Line = (&'static str, [String; 3], Color32, Color32);

fn lines(v: &ShardVisit) -> Vec<Line> {
    let show = |s: Option<Stat>, by: f64, decimals: usize| match s {
        Some(s) => [s.min, s.avg, s.max].map(|x| format!("{:.decimals$}", x * by)),
        None => ["—", "—", "—"].map(String::from),
    };
    let t = col::text();
    let loss = v.packet_loss_ratio.map_or(t, |s| loss_look(s.max));
    vec![
        (
            "Server FPS",
            show(v.server_fps, 1.0, 1),
            v.server_fps.map_or(t, |s| fps_look(s.avg)),
            t,
        ),
        ("Server frame, ms", show(v.server_frame_ms, 1.0, 0), t, t),
        (
            "Ping, ms",
            show(v.ping_ms, 1.0, 0),
            v.ping_ms.map_or(t, |s| ping_color(s.avg as f32)),
            t,
        ),
        (
            "Packet loss, %",
            show(v.packet_loss_ratio, 100.0, 1),
            t,
            loss,
        ),
        (
            "Inbound, kbit/s",
            show(v.bits_per_second_in, 0.001, 0),
            t,
            t,
        ),
        (
            "Outbound, kbit/s",
            show(v.bits_per_second_out, 0.001, 0),
            t,
            t,
        ),
        (
            "Server hitches",
            [
                String::new(),
                String::new(),
                v.server_hitches.map_or("—".into(), |n| n.to_string()),
            ],
            t,
            t,
        ),
    ]
}

fn dot(p: &Painter, at: egui::Pos2, r: f32) {
    p.circle_filled(at, r, col::ok());
}

/// The columns of the list: the right edge of each, as a share of its width.
const COLUMNS: [(&str, f32); 8] = [
    ("Shard", 0.0),
    ("Joined", 0.45),
    ("Time", 0.56),
    ("FPS avg", 0.65),
    ("FPS min", 0.74),
    ("FPS max", 0.83),
    ("Ping", 0.90),
    ("Loss max", 1.0),
];

impl CoPilot {
    /// Keeps the visits up to date while they are shown; returns what to say instead of them.
    fn follow_shards(&mut self, ctx: &egui::Context) -> Option<String> {
        if self.live.connected {
            self.shards.poll(&self.client, ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.shards.too_old {
            Some(self.tr("tel-shards-old"))
        } else {
            self.shards
                .visits
                .is_empty()
                .then(|| self.tr("tel-shards-none"))
        }
    }

    /// An MFD's SERVER page: the present visit (after it the last one) with its statistics, over
    /// the last two minutes of the server's frame rate and the ping.
    pub fn mfd_server(&mut self, ui: &mut egui::Ui, r: Rect, fs: f32) {
        if let Some(hint) = self.follow_shards(ui.ctx()) {
            say(ui.painter(), r, hint, fs);
            return;
        }
        let r = r.shrink(fs * 0.4);
        let cut = r.top() + r.height() * 0.6;
        if let Some(v) = self.shards.visits.first() {
            let top = Rect::from_min_max(r.min, pos2(r.right(), cut));
            visit(ui.painter(), top, v, fs * 1.15);
        }
        let below = Rect::from_min_max(pos2(r.left(), cut + fs * 0.6), r.max);
        let (left, right) = below.split_left_right_at_fraction(0.5);
        let half = vec2(fs * 0.3, 0.0);
        for (kind, at) in [
            (
                "chart.server-fps",
                Rect::from_min_max(left.min, left.max - half),
            ),
            (
                "chart.ping",
                Rect::from_min_max(right.min + half, right.max),
            ),
        ] {
            if let Some(i) = crate::canvas::CHARTS.iter().position(|c| c.0 == kind) {
                self.one_chart(ui, at, i);
            }
        }
    }

    pub fn shard_stats(&mut self, ui: &mut egui::Ui) {
        let hint = self.follow_shards(ui.ctx());
        cell_card(ui, "SHARD", col::accent(), |ui| {
            let r = ui.available_rect_before_wrap();
            ui.allocate_rect(r, Sense::hover());
            // A small window of its own: one under the other, or the visit alone.
            let wide = r.width() >= 600.0;
            let stacked = !wide && r.width() >= 370.0 && r.height() >= 380.0;
            let (across, down) = match (wide, stacked) {
                (true, _) => (78.0, 22.0),
                (_, true) => (46.0, 44.0),
                _ => (32.0, 22.0),
            };
            let fs = (r.width() / across).min(r.height() / down).clamp(8.0, 18.0);
            if let Some(hint) = hint {
                say(ui.painter(), r, hint, fs);
                return;
            }
            let (left, right) = if wide {
                let cut = r.left() + r.width() * 0.4;
                (
                    Rect::from_min_max(r.min, pos2(cut - fs * 0.7, r.bottom())),
                    Rect::from_min_max(pos2(cut + fs * 0.7, r.top()), r.max),
                )
            } else if stacked {
                let cut = r.top() + r.height() * 0.5;
                (
                    Rect::from_min_max(r.min, pos2(r.right(), cut - fs * 0.5)),
                    Rect::from_min_max(pos2(r.left(), cut + fs * 0.5), r.max),
                )
            } else {
                (r, Rect::NOTHING)
            };
            let s = &mut self.shards;
            let chosen = s
                .chosen
                .as_ref()
                .and_then(|c| s.visits.iter().find(|v| key(v) == *c))
                .or(s.visits.first());
            if let Some(v) = chosen {
                visit(ui.painter(), left, v, fs);
            }
            if right.is_positive() {
                history(ui, right, s, fs);
            }
        });
    }
}

/// A sentence in the middle.
fn say(p: &Painter, r: Rect, text: String, fs: f32) {
    let font = FontId::proportional(fs * 1.1);
    let g = p.layout(text, font, col::muted(), r.width() * 0.8);
    p.galley(r.center() - g.size() / 2.0, g, col::muted());
}

/// One visit: the shard, how long, and its statistics.
fn visit(p: &Painter, r: Rect, v: &ShardVisit, fs: f32) {
    let p = &p.with_clip_rect(r.expand(1.0));
    let time = p.layout_no_wrap(
        length(v, crate::character::now_ms()),
        FontId::proportional(fs * 1.5),
        col::glow(),
    );
    let room = r.width() - time.size().x - fs;
    p.galley(pos2(r.right() - time.size().x, r.top()), time, col::glow());
    let mut x = r.left();
    if v.left_unix_ms.is_none() {
        dot(p, pos2(x + fs * 0.45, r.top() + fs), fs * 0.45);
        x += fs * 1.4;
    }
    let title = shard_title(&v.shard_id, v.name.as_deref());
    let g = line(p, &title, fs * 1.6, col::text(), room - (x - r.left()));
    p.galley(pos2(x, r.top()), g, col::text());
    let small = FontId::proportional(fs * 0.9);
    let y = r.top() + fs * 2.2;
    let joined = p.text(
        pos2(r.right(), y),
        Align2::RIGHT_TOP,
        format!(
            "joined {}",
            date(crate::character::local_secs(v.joined_unix_ms))
        ),
        small.clone(),
        col::muted(),
    );
    let place = match ShardId::parse(&v.shard_id) {
        Some(s) => match s.place() {
            Some((area, place)) => format!("{area} ({place}) · {}", s.short()),
            None => s.short(),
        },
        None => v.shard_id.clone(),
    };
    let g = line(
        p,
        &place,
        fs * 0.9,
        col::muted(),
        joined.left() - r.left() - fs,
    );
    p.galley(pos2(r.left(), y), g, col::muted());

    let b = Rect::from_min_max(pos2(r.left(), y + fs * 1.7), r.max);
    p.skin_fill(b, 3.0, col::deep());
    p.skin_frame(b, 3.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let lines = lines(v);
    let h = (b.height() / (lines.len() + 1) as f32).min(fs * 2.3);
    let pad = fs * 0.8;
    let edges = [0.6, 0.8, 1.0].map(|e| b.left() + pad + (b.width() - 2.0 * pad) * e);
    let font = FontId::proportional(fs.min(h * 0.7));
    let first = b.top() + h / 2.0;
    p.text(
        pos2(b.left() + pad, first),
        Align2::LEFT_CENTER,
        "Whole visit",
        small.clone(),
        col::muted(),
    );
    for (x, name) in edges.iter().zip(["Min", "Average", "Max"]) {
        p.text(
            pos2(*x, first),
            Align2::RIGHT_CENTER,
            name,
            small.clone(),
            col::muted(),
        );
    }
    for (i, (name, values, average, highest)) in lines.into_iter().enumerate() {
        let top = b.top() + h * (i + 1) as f32;
        p.hline(
            (b.left() + pad)..=(b.right() - pad),
            top,
            Stroke::new(1.0, col::line()),
        );
        p.text(
            pos2(b.left() + pad, top + h / 2.0),
            Align2::LEFT_CENTER,
            name,
            font.clone(),
            col::muted(),
        );
        let colors = [col::text(), average, highest];
        for ((x, value), color) in edges.iter().zip(values).zip(colors) {
            p.text(
                pos2(*x, top + h / 2.0),
                Align2::RIGHT_CENTER,
                value,
                font.clone(),
                color,
            );
        }
    }
}

/// The list of the visits; a click shows one on the left.
fn history(ui: &mut egui::Ui, r: Rect, s: &mut Shards, fs: f32) {
    // The regions there are visits of.
    let mut regions: Vec<String> = Vec::new();
    for v in &s.visits {
        let code = region(v);
        if !code.is_empty() && !regions.iter().any(|x| x == code) {
            regions.push(code.to_string());
        }
    }
    regions.sort();
    if !regions.contains(&s.region) {
        s.region.clear();
    }
    let name = |code: &str| {
        let id = ShardId {
            zone: code,
            number: "",
        };
        match id.place() {
            Some((area, place)) => format!("{area} ({place})"),
            None => code.to_uppercase(),
        }
    };
    let head = Rect::from_min_size(r.min, vec2(r.width(), fs * 2.0));
    let mut top = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("shard-regions")
            .max_rect(head)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    let text = |t: String| egui::RichText::new(t).size(fs * 0.95);
    let all = "All regions".to_string();
    egui::ComboBox::from_id_salt("shard-region")
        .width(fs * 13.0)
        .selected_text(text(if s.region.is_empty() {
            all.clone()
        } else {
            name(&s.region)
        }))
        .show_ui(&mut top, |ui| {
            ui.selectable_value(&mut s.region, String::new(), text(all));
            for code in &regions {
                ui.selectable_value(&mut s.region, code.clone(), text(name(code)));
            }
        });
    let shown: Vec<&ShardVisit> = s
        .visits
        .iter()
        .filter(|v| s.region.is_empty() || region(v) == s.region)
        .collect();
    let p = ui.painter().clone();
    let title = p.text(
        head.left_center(),
        Align2::LEFT_CENTER,
        "Servers History",
        FontId::proportional(fs * 1.1),
        col::text(),
    );
    p.text(
        title.right_center() + vec2(fs * 0.6, 0.0),
        Align2::LEFT_CENTER,
        format!(
            "{} {}",
            shown.len(),
            if shown.len() == 1 { "visit" } else { "visits" }
        ),
        FontId::proportional(fs * 0.85),
        col::muted(),
    );

    let list = Rect::from_min_max(pos2(r.left(), head.bottom() + fs * 0.4), r.max);
    p.skin_fill(list, 3.0, col::panel_2());
    p.skin_frame(list, 3.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let pad = fs * 0.7;
    // Room at the right for the scroll bar.
    let inner = list.width() - 2.0 * pad - 8.0;
    let at = move |x0: f32, i: usize| x0 + pad + inner * COLUMNS[i].1;
    let hh = fs * 1.8;
    for (i, (name, _)) in COLUMNS.iter().enumerate() {
        p.text(
            pos2(at(list.left(), i), list.top() + hh / 2.0),
            if i == 0 {
                Align2::LEFT_CENTER
            } else {
                Align2::RIGHT_CENTER
            },
            name,
            FontId::proportional(fs * 0.85),
            col::muted(),
        );
    }
    let body = Rect::from_min_max(pos2(list.left(), list.top() + hh), list.max).shrink(1.0);
    let mut inside = ui.new_child(egui::UiBuilder::new().id_salt("shard-list").max_rect(body));
    inside.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let row_h = fs * 2.9;
    let newest = s.visits.first().map(key);
    let chosen = s.chosen.clone().or_else(|| newest.clone());
    let mut picked = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(&mut inside, row_h, shown.len(), |ui, range| {
            for v in &shown[range] {
                let (row, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let id = key(v);
                let p = ui.painter();
                if chosen.as_ref() == Some(&id) {
                    p.rect_filled(row, 0.0, col::glow().gamma_multiply(0.14));
                } else if resp.hovered() {
                    p.rect_filled(row, 0.0, col::glow().gamma_multiply(0.06));
                }
                p.hline(row.x_range(), row.top(), Stroke::new(1.0, col::line()));
                visit_row(p, row, v, fs, |i| at(list.left(), i));
                if resp.clicked() {
                    picked = Some(id);
                }
            }
        });
    if let Some(id) = picked {
        // The newest: follow it to the next shard.
        s.chosen = (Some(&id) != newest.as_ref()).then_some(id);
    }
}

fn visit_row(p: &Painter, row: Rect, v: &ShardVisit, fs: f32, at: impl Fn(usize) -> f32) {
    let mut x = at(0);
    let y = row.top() + row.height() * 0.33;
    if v.left_unix_ms.is_none() {
        dot(p, pos2(x + fs * 0.3, y), fs * 0.3);
        x += fs;
    }
    let title = shard_title(&v.shard_id, v.name.as_deref());
    // Up to the date.
    let g = line(p, &title, fs, col::text(), at(1) - fs * 6.8 - x);
    p.galley(pos2(x, y - g.size().y / 2.0), g, col::text());
    let short = ShardId::parse(&v.shard_id).map_or(v.shard_id.clone(), |s| s.short());
    p.text(
        pos2(at(0), row.top() + row.height() * 0.74),
        Align2::LEFT_CENTER,
        short,
        FontId::proportional(fs * 0.8),
        col::muted(),
    );
    let number = |v: Option<f64>, color: fn(f64) -> Color32, decimals: usize, unit: &str| match v {
        Some(v) => (format!("{v:.decimals$}{unit}"), color(v)),
        None => ("—".to_string(), col::muted()),
    };
    let plain: fn(f64) -> Color32 = |_| col::text();
    let fps = v.server_fps;
    let cells = [
        (
            date(crate::character::local_secs(v.joined_unix_ms)),
            col::text(),
        ),
        (length(v, crate::character::now_ms()), col::text()),
        number(fps.map(|s| s.avg), fps_look, 1, ""),
        number(fps.map(|s| s.min), plain, 1, ""),
        number(fps.map(|s| s.max), plain, 1, ""),
        number(v.ping_ms.map(|s| s.avg), |v| ping_color(v as f32), 0, ""),
        number(
            v.packet_loss_ratio.map(|s| s.max * 100.0),
            |v| loss_look(v / 100.0),
            1,
            " %",
        ),
    ];
    for (i, (text, color)) in cells.into_iter().enumerate() {
        p.text(
            pos2(at(i + 1), row.center().y),
            Align2::RIGHT_CENTER,
            text,
            FontId::proportional(fs),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(id: &str, joined: i64) -> ShardVisit {
        ShardVisit {
            shard_id: id.into(),
            joined_unix_ms: joined,
            ..Default::default()
        }
    }

    #[test]
    fn dates_and_lengths() {
        assert_eq!(date(0), "1 Jan 00:00");
        let day = days_from_civil(2026, 12, 29);
        assert_eq!(date(day * 86_400 + 22 * 3600 + 43 * 60), "29 Dec 22:43");
        let mut v = on("a", 5_000);
        assert_eq!(length(&v, 3_728_000), "01:02:03");
        assert_eq!(length(&v, 0), "00:00:00", "another device's clock");
        v.left_unix_ms = Some(6_000);
        assert_eq!(length(&v, 3_728_000), "00:00:01");
    }

    #[test]
    fn the_list_is_asked_for_again_on_another_shard() {
        let mut s = Shards::default();
        s.take(Ok(vec![on("b", 2), on("a", 1)]), true);
        let mut now = on("b", 2);
        now.server_hitches = Some(3);
        s.take(Ok(vec![now]), false);
        assert_eq!(s.visits[0].server_hitches, Some(3));
        assert!(s.listed.is_some());
        s.take(Ok(vec![on("c", 3)]), false);
        assert!(s.listed.is_none() && s.visits.len() == 2);
        // ScMon gone for a moment: what is known stays. One that knows no shards: said so.
        s.take(Err(Error::Unreachable("x".into())), true);
        assert!(!s.too_old && s.visits.len() == 2);
        let error = ApiError {
            error: "http".into(),
            message: String::new(),
        };
        s.take(Err(Error::Api { status: 404, error }), true);
        assert!(s.too_old);
    }

    #[test]
    fn colors_as_the_player_wants_them() {
        assert_eq!([9.9, 10.0, 19.9, 20.0].map(fps_look), {
            let t = col::text();
            [col::bad(), t, t, col::ok()]
        });
        assert_eq!(loss_look(0.05), col::text());
        assert_eq!(loss_look(0.051), col::bad());
    }
}
