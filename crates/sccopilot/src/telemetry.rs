//! TELEMETRY panel: SESSION (what does not change while playing: game, shard, mode, player,
//! the telemetry link, ScMon) and LIVE (what does, like the Windows Task Manager's performance
//! tab: each value with a small moving chart, the chosen one large with its statistics). The
//! panel's third part, the shards, is shards.rs.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2,
};
use sc_ui::{Skinned as _, col};
use scmon_model::*;

use crate::app::{CoPilot, cell_card};
use crate::playerview::{fps_color, line, ping_color, server_fps_color};

/// One sample every this long, this many kept (two minutes).
const STEP: Duration = Duration::from_millis(250);
const KEEP: usize = 480;

/// A changing value.
pub struct Metric {
    pub label: &'static str,
    /// The large chart's title.
    pub title: &'static str,
    pub unit: &'static str,
    pub decimals: usize,
    /// The chart's top at least this (the values may push it higher).
    pub min_top: f32,
    pub color: fn(f32) -> Color32,
}

fn glow(_: f32) -> Color32 {
    col::glow()
}
fn accent(_: f32) -> Color32 {
    col::accent()
}
fn loss_color(pct: f32) -> Color32 {
    if pct < 0.5 {
        col::ok()
    } else if pct < 2.0 {
        col::warn()
    } else {
        col::bad()
    }
}

/// How many of [METRICS] there are, the first [LIVE] in the LIVE block; those from [PC] on are the
/// computer's ([crate::usage]), all alone on a canvas.
pub const COUNT: usize = 22;
const LIVE: usize = 8;
pub const PC: usize = 12;

pub const METRICS: [Metric; COUNT] = [
    Metric {
        label: "FPS",
        title: "Frames per second",
        unit: "FPS",
        decimals: 0,
        min_top: 90.0,
        color: fps_color,
    },
    Metric {
        label: "FRAME",
        title: "Frame time",
        unit: "ms",
        decimals: 1,
        min_top: 40.0,
        color: glow,
    },
    Metric {
        label: "PING",
        title: "Ping",
        unit: "ms",
        decimals: 0,
        min_top: 150.0,
        color: ping_color,
    },
    Metric {
        label: "SERVER FPS",
        title: "Server frames per second",
        unit: "FPS",
        decimals: 0,
        min_top: 30.0,
        color: server_fps_color,
    },
    Metric {
        label: "INBOUND",
        title: "Inbound",
        unit: "kbit/s",
        decimals: 0,
        min_top: 100.0,
        color: glow,
    },
    Metric {
        label: "OUTBOUND",
        title: "Outbound",
        unit: "kbit/s",
        decimals: 0,
        min_top: 100.0,
        color: accent,
    },
    Metric {
        label: "PACKET LOSS",
        title: "Packet loss",
        unit: "%",
        decimals: 1,
        min_top: 2.0,
        color: loss_color,
    },
    Metric {
        label: "VRAM",
        title: "Video memory",
        unit: "GB",
        decimals: 1,
        min_top: 1.0,
        color: glow,
    },
    Metric {
        label: "MAIN THREAD",
        title: "Main thread",
        unit: "ms",
        decimals: 1,
        min_top: 33.0,
        color: accent,
    },
    Metric {
        label: "RENDER THREAD",
        title: "Render thread",
        unit: "ms",
        decimals: 1,
        min_top: 33.0,
        color: accent,
    },
    Metric {
        label: "GPU TIME",
        title: "Graphics card, time of a frame",
        unit: "ms",
        decimals: 1,
        min_top: 33.0,
        color: accent,
    },
    Metric {
        label: "SERVER FRAME",
        title: "Server, longest frame",
        unit: "ms",
        decimals: 0,
        min_top: 100.0,
        color: accent,
    },
    Metric {
        label: "CPU",
        title: "Processor",
        unit: "%",
        decimals: 0,
        min_top: 100.0,
        color: glow,
    },
    Metric {
        label: "GAME CPU",
        title: "Processor, the game",
        unit: "%",
        decimals: 0,
        min_top: 100.0,
        color: glow,
    },
    Metric {
        label: "RAM",
        title: "Memory",
        unit: "GB",
        decimals: 1,
        min_top: 8.0,
        color: glow,
    },
    Metric {
        label: "GAME RAM",
        title: "Memory, the game",
        unit: "GB",
        decimals: 1,
        min_top: 8.0,
        color: glow,
    },
    Metric {
        label: "GPU",
        title: "Graphics card",
        unit: "%",
        decimals: 0,
        min_top: 100.0,
        color: glow,
    },
    Metric {
        label: "GAME GPU",
        title: "Graphics card, the game",
        unit: "%",
        decimals: 0,
        min_top: 100.0,
        color: glow,
    },
    Metric {
        label: "GPU TEMP",
        title: "Graphics card, temperature",
        unit: "°C",
        decimals: 0,
        min_top: 100.0,
        color: glow,
    },
    Metric {
        label: "GPU POWER",
        title: "Graphics card, share of its power",
        unit: "%",
        decimals: 0,
        min_top: 100.0,
        color: glow,
    },
    Metric {
        label: "GPU MEMORY",
        title: "Graphics card, memory of all programs",
        unit: "GB",
        decimals: 1,
        min_top: 4.0,
        color: glow,
    },
    Metric {
        label: "GPU FAN",
        title: "Graphics card, fan",
        unit: "rpm",
        decimals: 0,
        min_top: 2000.0,
        color: glow,
    },
];

/// The values of [METRICS] now, `None` where the game sends none (or it is stale).
pub fn sample(
    perf: Option<&Performance>,
    net: Option<&Network>,
    pc: Option<&SystemUsage>,
) -> [Option<f32>; COUNT] {
    let gb = |mb: Option<u32>| mb.map(|m| m as f32 / 1024.0);
    let percent = |r: Option<f32>| r.map(|r| r * 100.0);
    let game = pc.and_then(|u| u.game.as_ref());
    let gpu = pc.map(|u| &u.gpu);
    let kbit = |b: Option<u32>| b.map(|b| b as f32 / 1000.0);
    [
        perf.map(|p| p.fps),
        perf.map(|p| p.frame_time_ms),
        net.and_then(|n| n.ping_ms),
        net.and_then(|n| n.server_fps),
        net.and_then(|n| kbit(n.bits_per_second_in)),
        net.and_then(|n| kbit(n.bits_per_second_out)),
        net.and_then(|n| n.packet_loss_ratio).map(|r| r * 100.0),
        gb(perf.and_then(|p| p.vram_used_mb)),
        perf.map(|p| p.main_thread_ms),
        perf.map(|p| p.render_thread_ms),
        perf.and_then(|p| p.gpu_ms),
        net.and_then(|n| n.server_max_frame_time_ms),
        percent(pc.and_then(|u| u.cpu_ratio)),
        percent(game.and_then(|g| g.cpu_ratio)),
        gb(pc.and_then(|u| u.memory_used_mb)),
        gb(game.map(|g| g.memory_mb)),
        percent(gpu.and_then(|g| g.load_ratio)),
        percent(game.and_then(|g| g.gpu_ratio)),
        gpu.and_then(|g| g.temperature_c),
        percent(gpu.and_then(|g| g.power_ratio)),
        gb(gpu.and_then(|g| g.memory_used_mb)),
        gpu.and_then(|g| g.fan_rpm).map(|r| r as f32),
    ]
}

/// How high the value of [METRICS] `i` is, where ScMon says so (an older one does not).
fn level(pc: &SystemUsage, i: usize) -> Option<UsageLevel> {
    let game = pc.game.as_ref();
    match METRICS[i].label {
        "CPU" => pc.cpu_level,
        "GAME CPU" => game?.cpu_level,
        "RAM" => pc.memory_level,
        "GAME RAM" => game?.memory_level,
        "GPU TEMP" => pc.gpu.temperature_level,
        _ => None,
    }
}

/// The last two minutes of every metric, kept whatever screen is shown.
#[derive(Default)]
pub struct History {
    last: Option<Instant>,
    series: [VecDeque<Option<f32>>; COUNT],
}

impl History {
    /// Adds `now` when a step has passed; true when it did.
    pub fn push(&mut self, now: [Option<f32>; COUNT]) -> bool {
        if self.last.is_some_and(|t| t.elapsed() < STEP) {
            return false;
        }
        self.last = Some(Instant::now());
        for (s, v) in self.series.iter_mut().zip(now) {
            s.push_back(v);
            while s.len() > KEEP {
                s.pop_front();
            }
        }
        true
    }

    pub fn series(&self, i: usize) -> &VecDeque<Option<f32>> {
        &self.series[i]
    }
}

/// Now, average, low and high of a series (its values only).
pub fn stats(s: &VecDeque<Option<f32>>) -> Option<(f32, f32, f32, f32)> {
    let now = s.back().copied().flatten()?;
    let vals: Vec<f32> = s.iter().flatten().copied().collect();
    let avg = vals.iter().sum::<f32>() / vals.len() as f32;
    let lo = vals.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = vals.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    Some((now, avg, lo, hi))
}

fn fmt(v: f32, decimals: usize) -> String {
    format!("{v:.decimals$}")
}

/// A chart of `s` in `r` (the newest at the right edge, `slots` samples across), filled under
/// the line; gaps where there was no value.
fn chart(
    p: &egui::Painter,
    r: Rect,
    s: &VecDeque<Option<f32>>,
    slots: usize,
    top: f32,
    color: Color32,
    grid: bool,
) {
    p.skin_fill(r, 2.0, col::deep());
    if grid {
        for i in 1..4 {
            let y = r.top() + r.height() * i as f32 / 4.0;
            p.line_segment(
                [pos2(r.left(), y), pos2(r.right(), y)],
                Stroke::new(1.0, col::line()),
            );
        }
        for i in 1..10 {
            let x = r.left() + r.width() * i as f32 / 10.0;
            p.line_segment(
                [pos2(x, r.top()), pos2(x, r.bottom())],
                Stroke::new(1.0, col::line().gamma_multiply(0.6)),
            );
        }
    }
    let n = s.len();
    let dx = r.width() / (slots.max(2) - 1) as f32;
    let at = |i: usize, v: f32| {
        pos2(
            r.right() - (n - 1 - i) as f32 * dx,
            r.bottom() - r.height() * (v / top.max(1e-6)).clamp(0.0, 1.0),
        )
    };
    let fill = color.gamma_multiply(0.16);
    let mut run: Vec<Pos2> = Vec::new();
    let flush = |run: &mut Vec<Pos2>| {
        if run.len() > 1 {
            let mut mesh = Mesh::default();
            for w in run.windows(2) {
                let i = mesh.vertices.len() as u32;
                mesh.colored_vertex(w[0], fill);
                mesh.colored_vertex(w[1], fill);
                mesh.colored_vertex(pos2(w[1].x, r.bottom()), fill);
                mesh.colored_vertex(pos2(w[0].x, r.bottom()), fill);
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i, i + 2, i + 3);
            }
            p.add(Shape::mesh(mesh));
            p.add(Shape::line(std::mem::take(run), Stroke::new(1.6, color)));
        }
        run.clear();
    };
    // Only the last `slots` samples fit.
    for (i, v) in s.iter().enumerate().skip(n.saturating_sub(slots.max(2))) {
        match v {
            Some(v) => run.push(at(i, *v)),
            None => flush(&mut run),
        }
    }
    flush(&mut run);
    p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
}

/// The chart's top: the metric's least, raised to fit the last `slots` values with some room.
fn top_of(m: &Metric, s: &VecDeque<Option<f32>>, slots: usize) -> f32 {
    let hi = s
        .iter()
        .skip(s.len().saturating_sub(slots))
        .flatten()
        .copied()
        .fold(0.0f32, f32::max);
    m.min_top.max(hi * 1.15)
}

fn uptime(s: u64) -> String {
    let (h, m) = (s / 3600, s % 3600 / 60);
    if h > 0 {
        format!("up {h} h {m} min")
    } else {
        format!("up {m} min")
    }
}

/// A name, its value and a small line under it.
pub struct Card {
    pub label: &'static str,
    value: String,
    sub: String,
    color: Color32,
}

pub(crate) fn card_frame(p: &egui::Painter, b: Rect) {
    p.skin_fill(b, 3.0, col::deep());
    p.skin_frame(b, 3.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
}

impl Card {
    fn draw(&self, p: &egui::Painter, b: Rect, fs: f32) {
        card_frame(p, b);
        let pad = fs * 0.8;
        let label = sc_ui::spaced(self.label);
        for (text, size, color, y) in [
            (label.as_str(), 0.62, col::muted(), 0.2),
            (&self.value, 1.05, self.color, 0.48),
            (&self.sub, 0.7, col::muted(), 0.78),
        ] {
            let g = line(p, text, fs * size, color, b.width() - 2.0 * pad);
            let at = pos2(b.left() + pad, b.top() + b.height() * y - g.size().y / 2.0);
            p.galley(at, g, color);
        }
    }

    /// Alone, as large as the place allows: a long text makes it smaller before it is cut.
    pub fn fitted(&self, p: &egui::Painter, b: Rect) {
        let fs = (b.height() / 5.2).clamp(8.0, 60.0);
        let wide = |text: &str, size: f32| {
            let font = FontId::proportional(fs * size);
            let g = p.layout_no_wrap(text.to_string(), font, self.color);
            g.size().x.max(1.0)
        };
        let widest = wide(&self.value, 1.05).max(wide(&self.sub, 0.7));
        // The margins, 0.8 at both sides, shrink with the text.
        let room = |width: f32| b.width() / (width + 1.6 * fs);
        let name = room(wide(&sc_ui::spaced(self.label), 0.62));
        let k = room(widest).min(name).min(1.0);
        self.draw(p, b, (fs * k).max(8.0));
    }
}

/// A name, under it a number as large as the place allows, with its unit.
fn number_card(p: &egui::Painter, r: Rect, name: &str, value: &str, unit: &str, color: Color32) {
    card_frame(p, r);
    // The name says it already: FPS.
    let unit = if name.ends_with(unit) { "" } else { unit };
    let (h, pad) = (r.height(), (r.height() * 0.12).clamp(4.0, 12.0));
    let room = r.width() - 2.0 * pad;
    let size = |text: &str, fs: f32| {
        let g = p.layout_no_wrap(text.into(), FontId::proportional(fs), color);
        g.size().x
    };
    let (fs, small) = (h * 0.5, 0.42);
    let gap = if unit.is_empty() { 0.0 } else { fs * 0.15 };
    // Room for three digits at least: the number does not change its size with each one.
    let wide = size(value, fs).max(size("888", fs)) + gap + size(unit, fs * small);
    let k = (room / wide).min(1.0);
    let (fs, gap) = (fs * k, gap * k);
    let ns = h * 0.2;
    let ns = ns * (room / size(name, ns).max(1.0)).min(1.0);
    let (x, top) = (r.left() + pad, r.top() + h * 0.2);
    let font = FontId::proportional(ns);
    p.text(pos2(x, top), Align2::LEFT_CENTER, name, font, col::muted());
    let y = r.top() + h * 0.64;
    let font = FontId::proportional(fs);
    let b = p.text(pos2(x, y), Align2::LEFT_CENTER, value, font, color);
    let at = pos2(b.right() + gap, y + fs * 0.15);
    let font = FontId::proportional(fs * small);
    p.text(at, Align2::LEFT_CENTER, unit, font, col::muted());
}

/// The time of this computer and the day.
pub fn clock_card(p: &egui::Painter, b: Rect) {
    card_frame(p, b);
    let now = crate::character::local_secs(crate::character::now_ms());
    let t = now.rem_euclid(86_400);
    let time = format!("{:02}:{:02}", t / 3600, t % 3600 / 60);
    let h = b.height().min(b.width() * 0.45);
    for (text, size, color, y) in [
        (time, 0.52, col::text(), -0.13),
        (day(now), 0.17, col::muted(), 0.3),
    ] {
        p.text(
            b.center() + vec2(0.0, h * y),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(h * size),
            color,
        );
    }
}

/// `Wed 30 Dec`, of a time already moved to the local one.
fn day(local_s: i64) -> String {
    // The first day of 1970 was a Thursday.
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let days = local_s.div_euclid(86_400);
    let name = DAYS[days.rem_euclid(7) as usize];
    format!("{name} {}", crate::shards::day_month(local_s))
}

impl CoPilot {
    /// Samples the live values (every frame; a sample per step).
    pub fn sample_history(&mut self, ctx: &egui::Context) {
        self.pc.poll(&self.client, ctx);
        let perf = self.live.get::<Performance>("session/performance");
        let net = self.live.get::<Network>("session/network");
        let perf = perf.data.filter(|_| !perf.meta.stale);
        let net = net.data.filter(|_| !net.meta.stale);
        self.history
            .push(sample(perf.as_ref(), net.as_ref(), self.pc.now()));
    }

    /// Game, shard, mode, player, telemetry link, ScMon.
    pub fn session_cards(&self) -> [Card; 6] {
        let client = self.live.data::<ClientInfo>("system/client");
        let status = self.live.data::<SystemStatus>("system/status");
        let session = self.live.data::<Session>("session");
        let player = self.live.data::<Player>("player");
        let loc = self.live.data::<Location>("player/location");
        let dash = || "—".to_string();
        let linked = status.as_ref().is_some_and(|s| s.telemetry_connected);
        [
            (
                "GAME",
                client
                    .as_ref()
                    .map(|c| {
                        format!(
                            "{}  {}",
                            c.version.as_deref().unwrap_or("—"),
                            c.channel.as_deref().unwrap_or("")
                        )
                    })
                    .unwrap_or_else(dash),
                client
                    .as_ref()
                    .and_then(|c| c.build.as_deref())
                    .map_or(String::new(), |b| format!("build {b}")),
                col::text(),
            ),
            (
                "SHARD",
                session
                    .as_ref()
                    .and_then(|s| s.shard_id.as_deref())
                    .map_or_else(dash, |id| {
                        let name = session.as_ref().and_then(|s| s.shard_name.as_deref());
                        shard_title(id, name)
                    }),
                session
                    .as_ref()
                    .and_then(|s| s.shard_id.as_deref())
                    .map_or(String::new(), |id| match ShardId::parse(id) {
                        Some(s) => s
                            .place()
                            .map_or(s.short(), |(_, place)| format!("{place} · {}", s.short())),
                        None => id.to_string(),
                    }),
                col::text(),
            ),
            (
                "MODE",
                session
                    .as_ref()
                    .and_then(|s| s.game_mode_name.clone().or(s.game_mode.clone()))
                    .map_or_else(dash, |m| m.to_uppercase()),
                session.as_ref().map_or(String::new(), |s| match s.state {
                    GameState::InGame => "in game".into(),
                    GameState::Loading => "loading".into(),
                    GameState::FrontEnd => "menu".into(),
                    GameState::Unknown => String::new(),
                }),
                col::text(),
            ),
            (
                "PLAYER",
                player
                    .as_ref()
                    .and_then(|p| p.name.clone())
                    .map_or_else(dash, |n| n.to_uppercase()),
                loc.as_ref().map_or(String::new(), |l| {
                    let names: Vec<&str> = l.hierarchy.iter().map(|p| p.name.as_str()).collect();
                    names[names.len().saturating_sub(2)..].join(" › ")
                }),
                col::text(),
            ),
            (
                "TELEMETRY",
                if linked { "CONNECTED" } else { "NOT CONNECTED" }.to_string(),
                match (&client, &status) {
                    (Some(c), Some(s)) if linked => format!(
                        "127.0.0.1:{} · {:.0} Hz",
                        c.grpc_port.map_or("—".into(), |p| p.to_string()),
                        s.frame_rate_hz
                    ),
                    _ => String::new(),
                },
                if linked { col::ok() } else { col::bad() },
            ),
            (
                "SC MONITOR",
                status.as_ref().map_or_else(dash, |s| s.version.clone()),
                status
                    .as_ref()
                    .map_or(String::new(), |s| uptime(s.uptime_s)),
                col::text(),
            ),
        ]
        .map(|(label, value, sub, color)| Card {
            label,
            value,
            sub,
            color,
        })
    }

    /// SESSION: the cards beside each other.
    pub fn session_info(&self, ui: &mut egui::Ui) {
        let cards = self.session_cards();
        cell_card(ui, "SESSION", col::accent(), |ui| {
            let r = ui.available_rect_before_wrap();
            ui.allocate_rect(r, Sense::hover());
            let gap = 10.0;
            let w = (r.width() - gap * 5.0) / 6.0;
            let h = r.height().min(90.0);
            let fs = (h / 5.2).clamp(9.0, 17.0);
            for (i, card) in cards.iter().enumerate() {
                let at = pos2(r.left() + i as f32 * (w + gap), r.top());
                card.draw(ui.painter(), Rect::from_min_size(at, vec2(w, h)), fs);
            }
        });
    }

    /// One of [METRICS] alone with its chart: beside the value in a low place, else under it.
    pub fn one_chart(&self, ui: &egui::Ui, r: Rect, i: usize) {
        let (m, s) = (&METRICS[i], self.history.series(i));
        if i >= PC {
            self.pc.show();
        }
        let p = ui.painter();
        p.skin_fill(r, 4.0, col::panel_2());
        p.skin_frame(r, 4.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
        let low = r.height() < 100.0;
        let fs = (r.height() / if low { 4.2 } else { 8.0 })
            .min(r.width() / 14.0)
            .clamp(9.0, 26.0);
        let inner = r.shrink((fs * 0.6).max(5.0));
        let now = s.back().copied().flatten();
        let color = self.metric_color(i, now);
        let label = FontId::proportional(fs * 0.85);
        let value = now.map_or("—".to_string(), |v| fmt(v, m.decimals));
        let value = p.layout_no_wrap(value, FontId::proportional(fs * 1.5), color);
        let unit = FontId::proportional(fs * 0.75);
        let (vw, vh) = (value.size().x, value.size().y);
        let (cr, slots) = if low {
            let cr = Rect::from_min_size(inner.min, vec2(inner.width() * 0.42, inner.height()));
            let x = cr.right() + fs * 0.7;
            let (top, y) = (inner.top(), inner.bottom() - vh / 2.0);
            p.text(pos2(x, top), Align2::LEFT_TOP, m.label, label, col::muted());
            p.galley(pos2(x, y - vh / 2.0), value, color);
            let at = pos2(x + vw + 5.0, y + fs * 0.2);
            p.text(at, Align2::LEFT_CENTER, m.unit, unit, col::muted());
            (cr, KEEP / 2)
        } else {
            let y = inner.top() + vh / 2.0;
            let at = pos2(inner.left(), y);
            p.text(at, Align2::LEFT_CENTER, m.label, label, col::muted());
            let at = pos2(inner.right(), y + fs * 0.2);
            let u = p.text(at, Align2::RIGHT_CENTER, m.unit, unit, col::muted());
            p.galley(pos2(u.left() - 5.0 - vw, y - vh / 2.0), value, color);
            let top = pos2(inner.left(), inner.top() + vh + fs * 0.4);
            (Rect::from_min_max(top, inner.max), KEEP)
        };
        chart(p, cr, s, slots, top_of(m, s, slots), color, !low);
        // Why the game's own values are not there.
        if i < LIVE && now.is_none() && !low && self.no_debug() {
            let font = FontId::proportional((fs * 0.7).max(9.0));
            let text = self.tr("tel-debug-off");
            let text = p.layout(text, font, col::text(), cr.width() - 8.0);
            let at = cr.center() - text.size() / 2.0;
            p.with_clip_rect(cr.intersect(p.clip_rect()))
                .galley(at, text, col::text());
        }
    }

    /// The game sends its telemetry, but not what its Debug Info option adds.
    fn no_debug(&self) -> bool {
        let status = self.live.data::<SystemStatus>("system/status");
        status.is_some_and(|s| s.telemetry_connected)
            && self
                .live
                .data::<Performance>("session/performance")
                .is_none()
            && self.live.data::<Network>("session/network").is_none()
    }

    /// By how high ScMon says it is, else the metric's own; `now`: its value.
    fn metric_color(&self, i: usize, now: Option<f32>) -> Color32 {
        let Some(v) = now else { return col::muted() };
        match self.pc.now().and_then(|u| level(u, i)) {
            Some(l) => col::load(l as usize),
            None => (METRICS[i].color)(v),
        }
    }

    /// One of [METRICS] as a number only: its name, under it the value as large as the place allows.
    pub fn one_number(&self, ui: &egui::Ui, r: Rect, i: usize) {
        let m = &METRICS[i];
        if i >= PC {
            self.pc.show();
        }
        let now = self.history.series(i).back().copied().flatten();
        let color = self.metric_color(i, now);
        let value = now.map_or("—".to_string(), |v| fmt(v, m.decimals));
        number_card(ui.painter(), r, m.label, &value, m.unit, color);
    }

    /// One of [crate::canvas::FLIGHT]: an instrument of the vehicle as a number.
    pub fn one_flight(&self, ui: &egui::Ui, r: Rect, i: usize) {
        let name = crate::canvas::FLIGHT[i].1;
        let (value, unit) = self
            .flight_value(i)
            .map_or(("—".to_string(), ""), |(v, unit)| (v, unit));
        let color = if value == "—" {
            col::muted()
        } else {
            col::text()
        };
        number_card(ui.painter(), r, name, &value, unit, color);
    }

    fn flight_value(&self, i: usize) -> Option<(String, &'static str)> {
        let units = crate::units::current();
        let flight = || self.fresh::<Flight>("vehicle/flight");
        let fuel = || self.fresh::<Fuel>("vehicle/fuel");
        let (to_height, height) = units.height();
        let percent = |r: f32| (format!("{:.0}", r * 100.0), "%");
        Some(match i {
            0 => {
                let on_ground = self
                    .fresh::<Vehicle>("vehicle")
                    .is_some_and(|v| crate::pfd::is_ground(v.kind));
                let (k, unit) = match on_ground {
                    true => units.drive_speed(),
                    false => units.flight_speed(),
                };
                (format!("{:.0}", flight()?.speed_mps * k), unit)
            }
            1 => (format!("{:.0}", flight()?.altitude_m? * to_height), height),
            2 => (
                format!("{:.0}", flight()?.radar_altitude_m? * to_height),
                height,
            ),
            3 => {
                let unit = if height == "m" { "m/s" } else { "ft/s" };
                let v = flight()?.vertical_speed_mps * to_height;
                // Not `-0`.
                (format!("{:+.0}", v.round() + 0.0), unit)
            }
            4 => (
                format!("{:03.0}", flight()?.heading_deg.round() % 360.0),
                "°",
            ),
            5 => (format!("{:.1}", flight()?.g_load?), "G"),
            6 => (format!("{:.2}", flight()?.atmospheric_density), ""),
            7 => percent(fuel()?.hydrogen_ratio),
            8 => percent(fuel()?.quantum_ratio?),
            9 => percent(self.fresh::<Boost>("vehicle/flight/boost")?.reserves_ratio),
            10 => percent(self.fresh::<Shields>("vehicle/shields")?.level_ratio),
            _ => percent(self.fresh::<Vehicle>("vehicle")?.health_ratio?),
        })
    }

    /// A resource while the game sends it.
    pub(crate) fn fresh<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        let e = self.live.get::<T>(name);
        e.data.filter(|_| !e.meta.stale)
    }

    /// One of [crate::canvas::TIMES].
    pub fn one_time(&self, ui: &egui::Ui, r: Rect, i: usize) {
        let name = crate::canvas::TIMES[i].1;
        let clock = |ms: i64| {
            let t = ms.div_euclid(1000);
            let s = t.rem_euclid(86_400);
            (format!("{:02}:{:02}", s / 3600, s % 3600 / 60), day(t))
        };
        let span = |s: u64| (format!("{}:{:02}", s / 3600, s % 3600 / 60), "h:min".into());
        let shown = match i {
            0 => Some(clock(crate::character::now_ms())),
            1 => self
                .fresh::<Session>("session")
                .and_then(|s| s.universe_time_unix_ms)
                .map(clock),
            _ => {
                self.pc.show();
                let u = self.pc.now();
                let s = match i {
                    2 => u.and_then(|u| u.game.as_ref()).map(|g| g.running_s),
                    _ => u.and_then(|u| u.uptime_s),
                };
                s.map(span)
            }
        };
        let color = if shown.is_some() {
            col::text()
        } else {
            col::muted()
        };
        let (value, sub) = shown.unwrap_or_else(|| ("—".into(), String::new()));
        let card = Card {
            label: name,
            value,
            sub,
            color,
        };
        card.fitted(ui.painter(), r);
    }

    /// LIVE: every changing value with its small chart on the left (a click chooses it), the
    /// chosen one large on the right.
    pub fn live_charts(&mut self, ui: &mut egui::Ui) {
        let perf = self.live.data::<Performance>("session/performance");
        let net = self.live.data::<Network>("session/network");
        let no_debug = self.no_debug().then(|| self.tr("tel-no-debug"));
        let mut chosen = self.chart.min(LIVE - 1);
        cell_card(ui, "LIVE", col::accent(), |ui| {
            let r = ui.available_rect_before_wrap();
            ui.allocate_rect(r, Sense::hover());
            let p = ui.painter().clone();
            let gap = 8.0;
            // Low (the shards under it): the list in two columns, if they are wide enough to read.
            let n = LIVE;
            let low = r.height() < n as f32 * 52.0;
            let columns = if low && r.width() >= 600.0 { 2 } else { 1 };
            let lw = if columns == 2 {
                r.width() * 0.4
            } else {
                (r.width() * 0.3).clamp(200.0, 420.0)
            };
            let list = Rect::from_min_size(r.min, vec2(lw, r.height()));
            let big = Rect::from_min_max(pos2(list.right() + gap * 2.0, r.top()), r.max);

            // The list.
            let rows = n.div_ceil(columns);
            let rh = (list.height() - gap * (rows as f32 - 1.0)) / rows as f32;
            let lw = (lw - gap * (columns - 1) as f32) / columns as f32;
            let fs = (rh / 4.2).clamp(9.0, 15.0);
            for (i, m) in METRICS[..LIVE].iter().enumerate() {
                let s = self.history.series(i);
                let row = Rect::from_min_size(
                    pos2(
                        list.left() + (i % columns) as f32 * (lw + gap),
                        list.top() + (i / columns) as f32 * (rh + gap),
                    ),
                    vec2(lw, rh),
                );
                let resp = ui.interact(row, ui.scope_id().with(("live-row", i)), Sense::click());
                if resp.clicked() {
                    chosen = i;
                }
                let sel = i == chosen;
                p.skin_fill(
                    row,
                    4.0,
                    if sel {
                        col::glow().gamma_multiply(0.12)
                    } else {
                        col::panel_2()
                    },
                );
                p.skin_frame(
                    row,
                    4.0,
                    Stroke::new(
                        if sel { 2.0 } else { 1.0 },
                        if sel {
                            col::accent()
                        } else if resp.hovered() {
                            col::line_strong()
                        } else {
                            col::line()
                        },
                    ),
                    StrokeKind::Inside,
                );
                let pad = (rh * 0.12).clamp(4.0, 10.0);
                let cw = (lw * 0.38).min(150.0);
                let cr = Rect::from_min_size(row.min + vec2(pad, pad), vec2(cw, rh - 2.0 * pad));
                let now = s.back().copied().flatten();
                let color = now.map_or(col::muted(), m.color);
                chart(&p, cr, s, KEEP / 2, top_of(m, s, KEEP / 2), color, false);
                let tx = cr.right() + pad * 1.6;
                p.text(
                    pos2(tx, row.top() + rh * 0.3),
                    Align2::LEFT_CENTER,
                    m.label,
                    FontId::proportional(fs * 0.85),
                    col::muted(),
                );
                let value = now.map_or("—".to_string(), |v| fmt(v, m.decimals));
                let g = p.layout_no_wrap(value, FontId::proportional(fs * 1.5), col::text());
                let vy = row.top() + rh * 0.68;
                let vw = g.size().x;
                p.galley(pos2(tx, vy - g.size().y / 2.0), g, col::text());
                p.text(
                    pos2(tx + vw + 5.0, vy + fs * 0.2),
                    Align2::LEFT_CENTER,
                    m.unit,
                    FontId::proportional(fs * 0.75),
                    col::muted(),
                );
            }

            // The chosen one.
            let m = &METRICS[chosen];
            let s = self.history.series(chosen);
            let fs = (big.width() / 48.0).clamp(11.0, 22.0);
            p.text(
                big.left_top(),
                Align2::LEFT_TOP,
                m.title,
                FontId::proportional(fs * 1.1),
                col::text(),
            );
            p.text(
                big.right_top() + vec2(0.0, fs * 0.2),
                Align2::RIGHT_TOP,
                "last 2 min",
                FontId::proportional(fs * 0.65),
                col::muted(),
            );
            // The second row of numbers only where the chart keeps its room.
            let stat_rows = if big.height() < fs * 16.0 { 1 } else { 2 };
            let stats_h = fs * (0.8 + 2.8 * stat_rows as f32);
            let cr = Rect::from_min_max(
                big.left_top() + vec2(0.0, fs * 2.2),
                pos2(big.right(), big.bottom() - stats_h),
            );
            let top = top_of(m, s, KEEP);
            let now = s.back().copied().flatten();
            chart(
                &p,
                cr,
                s,
                KEEP,
                top,
                now.map_or(col::muted(), m.color),
                true,
            );
            // FPS, ping and the rest come only with the game's Debug Info switched on.
            if let Some(hint) = &no_debug {
                let g = p.layout(
                    hint.clone(),
                    FontId::proportional(fs * 0.85),
                    col::text(),
                    (cr.width() * 0.8).max(100.0),
                );
                let at = cr.center() - g.size() / 2.0;
                p.skin_fill(
                    Rect::from_min_size(at, g.size()).expand(fs * 0.8),
                    4.0,
                    col::deep(),
                );
                p.galley(at, g, col::text());
            }
            for i in 0..3 {
                let v = top * (1.0 - i as f32 / 4.0);
                p.text(
                    pos2(
                        cr.right() - 6.0,
                        cr.top() + cr.height() * i as f32 / 4.0 + 4.0,
                    ),
                    Align2::RIGHT_TOP,
                    fmt(v, if top < 10.0 { 1 } else { 0 }),
                    FontId::proportional(fs * 0.55),
                    col::muted(),
                );
            }
            // Now, average, low, high; then the values that go with this one.
            let st = stats(s);
            let f = |v: Option<f32>, u: &str| {
                v.map_or("—".to_string(), |v| format!("{} {u}", fmt(v, m.decimals)))
                    .trim_end()
                    .to_string()
            };
            let ms = |v: Option<f32>| v.map_or("—".to_string(), |v| format!("{v:.1} ms"));
            let mut cells: Vec<(&str, String, Color32)> = vec![
                (
                    "NOW",
                    f(st.map(|s| s.0), m.unit),
                    st.map_or(col::muted(), |s| (m.color)(s.0)),
                ),
                ("AVERAGE", f(st.map(|s| s.1), m.unit), col::text()),
                ("LOW", f(st.map(|s| s.2), m.unit), col::text()),
                ("HIGH", f(st.map(|s| s.3), m.unit), col::text()),
            ];
            if chosen <= 1 || chosen == 7 {
                cells.extend([
                    (
                        "FRAME",
                        ms(perf.as_ref().map(|p| p.frame_time_ms)),
                        col::text(),
                    ),
                    ("GPU", ms(perf.as_ref().and_then(|p| p.gpu_ms)), col::text()),
                    (
                        "MAIN THREAD",
                        ms(perf.as_ref().map(|p| p.main_thread_ms)),
                        col::text(),
                    ),
                    (
                        "RENDER THREAD",
                        ms(perf.as_ref().map(|p| p.render_thread_ms)),
                        col::text(),
                    ),
                ]);
            } else {
                let n = net.as_ref();
                cells.extend([
                    (
                        "PING",
                        n.and_then(|n| n.ping_ms)
                            .map_or("—".into(), |v| format!("{v:.0} ms")),
                        col::text(),
                    ),
                    (
                        "PACKET LOSS",
                        n.and_then(|n| n.packet_loss_ratio)
                            .map_or("—".into(), |v| format!("{:.1} %", v * 100.0)),
                        col::text(),
                    ),
                    (
                        "SERVER FRAME",
                        match n.and_then(|n| {
                            n.server_min_frame_time_ms.zip(n.server_max_frame_time_ms)
                        }) {
                            Some((a, b)) => format!("{a:.0}–{b:.0} ms"),
                            None => "—".into(),
                        },
                        col::text(),
                    ),
                    (
                        "HITCHES",
                        n.and_then(|n| n.server_hitch_count)
                            .map_or("—".into(), |h| h.to_string()),
                        col::text(),
                    ),
                ]);
            }
            let sw = (big.width() - 3.0 * 12.0) / 4.0;
            let sy = cr.bottom() + fs * 0.8;
            for (i, (k, v, c)) in cells.iter().take(4 * stat_rows).enumerate() {
                let x = big.left() + (i % 4) as f32 * (sw + 12.0);
                let y = sy + (i / 4) as f32 * fs * 2.8;
                p.text(
                    pos2(x, y),
                    Align2::LEFT_TOP,
                    sc_ui::spaced(k),
                    FontId::proportional(fs * 0.5),
                    col::muted(),
                );
                p.text(
                    pos2(x, y + fs * 0.85),
                    Align2::LEFT_TOP,
                    v,
                    FontId::proportional(fs * 1.05),
                    *c,
                );
            }
        });
        self.chart = chosen;
        ui.ctx().request_repaint_after(STEP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_two_minutes_and_stats_skip_gaps() {
        let mut h = History::default();
        for i in 0..KEEP + 20 {
            h.last = None; // no waiting in the test
            let v = if i % 10 == 0 { None } else { Some(i as f32) };
            h.push([v; COUNT]);
        }
        assert_eq!(h.series(0).len(), KEEP);
        let (now, _, lo, hi) = stats(h.series(0)).unwrap();
        assert_eq!(now, (KEEP + 19) as f32);
        assert_eq!(lo, 21.0);
        assert_eq!(hi, now);
        // A gap now: no statistics.
        h.last = None;
        h.push([None; COUNT]);
        assert!(stats(h.series(0)).is_none());
    }

    #[test]
    fn the_canvas_names_the_charts_in_their_order() {
        let labels = METRICS.iter().map(|m| m.label);
        assert!(labels.clone().eq(crate::canvas::CHARTS.map(|c| c.1)));
        assert!(labels.eq(crate::canvas::NUMBERS.map(|c| c.1)));
    }

    #[test]
    fn the_day_has_its_name() {
        assert_eq!(day(0), "Thu 1 Jan");
        assert_eq!(day(1_798_588_800 + 86_399), "Wed 30 Dec");
        assert_eq!(day(1_798_588_800 + 86_400), "Thu 31 Dec");
    }

    #[test]
    fn a_card_for_each_info_element() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let cards = CoPilot::new(&cc, Default::default()).session_cards();
        let names = crate::canvas::INFO.iter().skip(1).map(|i| i.1);
        assert!(cards.iter().map(|c| c.label).eq(names));
    }

    #[test]
    fn samples_in_display_units() {
        let net = Network {
            bits_per_second_in: Some(412_000),
            packet_loss_ratio: Some(0.002),
            ..Default::default()
        };
        let perf = Performance {
            vram_used_mb: Some(2048),
            ..Default::default()
        };
        let pc = SystemUsage {
            cpu_ratio: Some(0.25),
            memory_used_mb: Some(4096),
            ..Default::default()
        };
        assert_eq!(sample(None, None, Some(&pc))[PC], Some(25.0));
        assert_eq!(sample(None, None, Some(&pc))[PC + 2], Some(4.0));
        // Each by its own level, the graphics card's load by none.
        let pc = SystemUsage {
            cpu_level: Some(UsageLevel::Normal),
            memory_level: Some(UsageLevel::Critical),
            gpu: GpuUsage {
                temperature_level: Some(UsageLevel::High),
                ..Default::default()
            },
            game: Some(GameUsage {
                memory_level: Some(UsageLevel::Elevated),
                ..Default::default()
            }),
            ..pc
        };
        let levels = [
            "CPU", "RAM", "GPU TEMP", "GAME RAM", "GAME CPU", "GPU", "FPS",
        ]
        .map(|l| level(&pc, METRICS.iter().position(|m| m.label == l).unwrap()));
        assert_eq!(
            levels.map(|l| l.map(|l| l as usize)),
            [Some(0), Some(3), Some(2), Some(1), None, None, None]
        );
        let s = sample(Some(&perf), Some(&net), None);
        assert_eq!(s[4], Some(412.0));
        assert!((s[6].unwrap() - 0.2).abs() < 1e-4);
        assert_eq!(s[7], Some(2.0));
        assert_eq!(s[2], None);
    }
}
