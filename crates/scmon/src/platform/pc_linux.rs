//! What the computer and the game's process use, on Linux: /proc, and for the graphics card what
//! its driver shows in /sys (AMD) or NVIDIA's management library. Nothing here needs root.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::nvml::Nvml;
use super::{GameReading, GpuReading, PcReading};

/// Clock ticks: 100 per second on every Linux the program runs on.
fn ticks(n: u64) -> Duration {
    Duration::from_millis(n * 10)
}

pub struct PcProbe {
    /// The folder of an AMD card.
    amd: Option<PathBuf>,
    nvidia: Option<Nvml>,
}

impl PcProbe {
    pub fn new() -> Self {
        let nvidia = Nvml::open("libnvidia-ml.so.1");
        // Beside an NVIDIA card an AMD one is the processor's own.
        let amd = if nvidia.is_none() { amd_card() } else { None };
        Self { amd, nvidia }
    }

    pub fn read(&mut self, game: Option<u32>) -> PcReading {
        let text = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        let uptime = uptime(&text("/proc/uptime"));
        PcReading {
            cpu: cpu(&text("/proc/stat")),
            memory: memory(&text("/proc/meminfo")),
            uptime,
            game: game.and_then(|pid| {
                process(
                    &text(&format!("/proc/{pid}/stat")),
                    &text(&format!("/proc/{pid}/status")),
                    uptime?,
                )
            }),
            gpu: match (&self.nvidia, &self.amd) {
                (Some(n), _) => n.read(),
                (_, Some(dir)) => amd(dir),
                _ => GpuReading::default(),
            },
        }
    }
}

fn uptime(text: &str) -> Option<Duration> {
    let s: f64 = text.split_whitespace().next()?.parse().ok()?;
    Duration::try_from_secs_f64(s).ok()
}

/// The first line: user, nice, system, idle, iowait, irq, softirq, steal (guest is in user).
fn cpu(stat: &str) -> Option<(Duration, Duration)> {
    let line = stat.lines().next()?.strip_prefix("cpu ")?;
    let n: Vec<u64> = line
        .split_whitespace()
        .take(8)
        .map_while(|v| v.parse().ok())
        .collect();
    let total: u64 = n.iter().sum();
    let idle = n.get(3)? + n.get(4).unwrap_or(&0);
    Some((ticks(total - idle), ticks(total)))
}

/// `VmRSS:   1234 kB` in bytes.
fn kb(text: &str, name: &str) -> Option<u64> {
    let line = text.lines().find_map(|l| l.strip_prefix(name))?;
    let kb: u64 = line.split_whitespace().next()?.parse().ok()?;
    Some(kb * 1024)
}

fn memory(meminfo: &str) -> Option<(u64, u64)> {
    let total = kb(meminfo, "MemTotal:")?;
    Some((total.saturating_sub(kb(meminfo, "MemAvailable:")?), total))
}

fn process(stat: &str, status: &str, uptime: Duration) -> Option<GameReading> {
    // After the name in parentheses (which may hold spaces): the state (field 3), ..., utime (14),
    // stime (15), ..., the start after the system's (22).
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let field = |n: usize| fields.get(n - 3)?.parse::<u64>().ok();
    Some(GameReading {
        cpu_time: ticks(field(14)? + field(15)?),
        memory: kb(status, "VmRSS:")?,
        running: uptime.saturating_sub(ticks(field(22)?)),
    })
}

fn number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// The card with the most memory of those whose driver tells its load.
fn amd_card() -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .map(|e| e.path().join("device"))
        .filter(|d| d.join("gpu_busy_percent").exists())
        .max_by_key(|d| number(&d.join("mem_info_vram_total")))
}

fn amd(dir: &Path) -> GpuReading {
    let hwmon = std::fs::read_dir(dir.join("hwmon"))
        .ok()
        .and_then(|mut l| l.next()?.ok())
        .map(|e| e.path());
    let sensor = |name: &str| number(&hwmon.as_ref()?.join(name));
    let power = sensor("power1_average").or_else(|| sensor("power1_input"));
    let limit = sensor("power1_cap").filter(|c| *c > 0);
    GpuReading {
        load: number(&dir.join("gpu_busy_percent")).map(|p| p as f32 / 100.0),
        game_load: None,
        memory_used: number(&dir.join("mem_info_vram_used")),
        memory_total: number(&dir.join("mem_info_vram_total")),
        temperature_c: sensor("temp1_input").map(|t| t as f32 / 1000.0),
        power: power.zip(limit).map(|(p, c)| p as f32 / c as f32),
        fan_rpm: sensor("fan1_input").map(|r| r as u32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_proc() {
        let stat = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 1 1 1\n";
        assert_eq!(cpu(stat), Some((ticks(150), ticks(1000))));
        let mem = "MemTotal:       1000 kB\nMemFree: 1 kB\nMemAvailable:    400 kB\n";
        assert_eq!(memory(mem), Some((600 * 1024, 1000 * 1024)));
        let stat = "7 (Star Citizen) S 1 1 1 0 -1 0 0 0 0 0 200 100 0 0 20 0 90 0 5000 0";
        let game = process(stat, "VmRSS:\t 2048 kB\n", Duration::from_secs(60)).unwrap();
        assert_eq!(game.cpu_time, Duration::from_secs(3));
        assert_eq!((game.memory, game.running.as_secs()), (2048 * 1024, 10));
        // This computer's own.
        let r = PcProbe::new().read(Some(std::process::id()));
        assert!(r.cpu.is_some() && r.memory.is_some() && r.game.is_some());
    }
}
