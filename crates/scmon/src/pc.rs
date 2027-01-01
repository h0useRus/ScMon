//! What the computer and the game's process use (`/system/usage`): processor, memory, graphics
//! card. Read on a thread of its own every [`EVERY`], and only while somebody asks: with nobody
//! looking it sleeps and holds nothing open.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::Thread;
use std::time::{Duration, Instant};

use scmon_model::{GameUsage, GpuUsage, SystemUsage, UsageLevel};

use crate::hub::Hub;
use crate::platform::{GameReading, PcProbe, PcReading};

const EVERY: Duration = Duration::from_secs(2);
/// The loads are differences: the second reading comes sooner.
const FIRST: Duration = Duration::from_millis(500);
/// Nobody asked for so long: it stops.
const IDLE: Duration = Duration::from_secs(15);

#[derive(Default)]
struct Inner {
    now: SystemUsage,
    asked: Option<Instant>,
}

#[derive(Default)]
pub struct State {
    inner: Mutex<Inner>,
    thread: OnceLock<Thread>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The last reading; the first asked for in a while is empty.
    pub fn usage(&self) -> SystemUsage {
        let now = {
            let mut i = self.lock();
            i.asked = Some(Instant::now());
            i.now.clone()
        };
        if let Some(t) = self.thread.get() {
            t.unpark();
        }
        SystemUsage {
            time_unix_ms: crate::now_ms(),
            ..now
        }
    }

    fn wanted(&self) -> bool {
        self.lock().asked.is_some_and(|t| t.elapsed() < IDLE)
    }
}

pub fn start(hub: Arc<Hub>) {
    let spawned = std::thread::Builder::new()
        .name("pc-usage".into())
        .spawn(move || watch(&hub));
    if let Err(e) = spawned {
        log::error!("the thread for the computer's usage: {e}");
    }
}

fn watch(hub: &Hub) {
    let state = &hub.pc;
    let _ = state.thread.set(std::thread::current());
    loop {
        // One that comes between the two wakes it at once.
        if !state.wanted() {
            std::thread::park();
            continue;
        }
        let mut probe = PcProbe::new();
        let mut before = None;
        while state.wanted() {
            let pid = hub.client().pid;
            let now = (pid, probe.read(pid));
            let usage = usage(before.as_ref(), &now);
            let first = before.replace(now).is_none();
            state.lock().now = usage;
            std::thread::sleep(if first { FIRST } else { EVERY });
        }
        state.lock().now = SystemUsage::default();
    }
}

fn mb(bytes: u64) -> u32 {
    u32::try_from(bytes >> 20).unwrap_or(u32::MAX)
}

fn share(part: Duration, whole: Duration) -> Option<f32> {
    (!whole.is_zero()).then(|| (part.as_secs_f64() / whole.as_secs_f64()).clamp(0.0, 1.0) as f32)
}

/// Of a percentage or a temperature in °C, as rounded as it is shown.
fn level(v: f32) -> UsageLevel {
    match v.round() {
        v if v >= 90.0 => UsageLevel::Critical,
        v if v >= 80.0 => UsageLevel::High,
        v if v >= 70.0 => UsageLevel::Elevated,
        _ => UsageLevel::Normal,
    }
}

/// Of a share of the whole.
fn share_level(ratio: f32) -> UsageLevel {
    level(ratio * 100.0)
}

type Read = (Option<u32>, PcReading);

fn usage(before: Option<&Read>, (pid, now): &Read) -> SystemUsage {
    let earlier = before.map(|(_, r)| r);
    // The processor's time since then, busy and in all, of all its cores.
    let spent = earlier.and_then(|b| b.cpu).zip(now.cpu).map(|(b, n)| {
        let since = |a: Duration, b: Duration| b.saturating_sub(a);
        (since(b.0, n.0), since(b.1, n.1))
    });
    let same = before
        .filter(|(p, _)| p == pid)
        .and_then(|(_, r)| r.game.as_ref());
    // Of `bytes` in all the memory.
    let of_memory = |bytes: u64| {
        let (_, total) = now.memory.filter(|m| m.1 > 0)?;
        Some(share_level((bytes as f64 / total as f64) as f32))
    };
    let game = |g: &GameReading| {
        let cpu_ratio = same
            .zip(spent)
            .and_then(|(b, (_, all))| share(g.cpu_time.saturating_sub(b.cpu_time), all));
        GameUsage {
            cpu_ratio,
            cpu_level: cpu_ratio.map(share_level),
            memory_mb: mb(g.memory),
            memory_level: of_memory(g.memory),
            gpu_ratio: now.gpu.game_load,
            running_s: g.running.as_secs(),
        }
    };
    let cpu_ratio = spent.and_then(|(busy, all)| share(busy, all));
    let g = &now.gpu;
    SystemUsage {
        time_unix_ms: 0,
        uptime_s: now.uptime.map(|u| u.as_secs()),
        cpu_ratio,
        cpu_level: cpu_ratio.map(share_level),
        memory_used_mb: now.memory.map(|m| mb(m.0)),
        memory_total_mb: now.memory.map(|m| mb(m.1)),
        memory_level: now.memory.and_then(|m| of_memory(m.0)),
        gpu: GpuUsage {
            load_ratio: g.load,
            memory_used_mb: g.memory_used.map(mb),
            memory_total_mb: g.memory_total.map(mb),
            temperature_c: g.temperature_c,
            temperature_level: g.temperature_c.map(level),
            power_ratio: g.power,
            fan_rpm: g.fan_rpm,
        },
        game: now.game.as_ref().map(game),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(busy: u64, all: u64, game: u64) -> PcReading {
        let s = Duration::from_secs;
        PcReading {
            cpu: Some((s(busy), s(all))),
            memory: Some((6 << 30, 16 << 30)),
            game: Some(GameReading {
                cpu_time: s(game),
                memory: 3 << 30,
                running: s(90),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn levels_are_of_what_is_shown() {
        use UsageLevel::*;
        for (v, want) in [
            (0.0, Normal),
            (69.4, Normal),
            (69.6, Elevated),
            (79.0, Elevated),
            (80.0, High),
            (89.4, High),
            (90.0, Critical),
            (100.0, Critical),
        ] {
            assert_eq!(level(v), want, "{v}");
        }
        let mut r = at(0, 1000, 0);
        r.gpu.temperature_c = Some(83.0);
        r.memory = Some((15 << 30, 16 << 30));
        let u = usage(Some(&(Some(7), at(0, 0, 0))), &(Some(7), r));
        assert_eq!(
            (u.cpu_level, u.memory_level),
            (Some(Normal), Some(Critical))
        );
        assert_eq!(u.gpu.temperature_level, Some(High));
        assert_eq!(u.game.unwrap().memory_level, Some(Normal));
    }

    #[test]
    fn loads_are_of_the_time_since_the_last_reading() {
        let first = (Some(7), at(100, 1000, 50));
        let u = usage(None, &first);
        assert_eq!((u.cpu_ratio, u.memory_used_mb), (None, Some(6144)));
        assert_eq!(u.game.unwrap().cpu_ratio, None);
        let u = usage(Some(&first), &(Some(7), at(130, 1100, 70)));
        assert_eq!(u.cpu_ratio, Some(0.3));
        let game = u.game.unwrap();
        assert_eq!((game.cpu_ratio, game.memory_mb), (Some(0.2), 3072));
        // The game started anew: its time begins again.
        let u = usage(Some(&first), &(Some(8), at(130, 1100, 1)));
        assert_eq!(u.game.unwrap().cpu_ratio, None);
    }

    /// What this computer tells, of this test itself.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn reads_this_computer() {
        let mut probe = PcProbe::new();
        let pid = Some(std::process::id());
        let first = (pid, probe.read(pid));
        std::thread::sleep(Duration::from_millis(300));
        let u = usage(Some(&first), &(pid, probe.read(pid)));
        assert!(u.cpu_ratio.is_some() && u.uptime_s.is_some_and(|s| s > 0));
        assert!(
            u.memory_used_mb
                .zip(u.memory_total_mb)
                .is_some_and(|(a, b)| a > 0 && a < b)
        );
        assert!(
            u.game
                .is_some_and(|g| g.memory_mb > 0 && g.cpu_ratio.is_some())
        );
    }

    /// `PC_PID=<pid>`: prints what is read of that process, and how long it takes.
    #[test]
    #[ignore = "prints this computer's values"]
    fn show() {
        let pid = std::env::var("PC_PID").ok().and_then(|p| p.parse().ok());
        let t = Instant::now();
        let mut probe = PcProbe::new();
        println!("opened in {:?}", t.elapsed());
        let mut before = None;
        for _ in 0..4 {
            let t = Instant::now();
            let now = (pid, probe.read(pid));
            println!("{:?} {:#?}", t.elapsed(), usage(before.as_ref(), &now));
            before = Some(now);
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}
