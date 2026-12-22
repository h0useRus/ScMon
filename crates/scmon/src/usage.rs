//! The memory and CPU ScMon uses (read on demand, at most every [`EVERY`]: cheap system calls,
//! no sampling thread), and giving unused memory back to the system while the window is in the
//! tray, as JoystickGobloon does.

use std::time::{Duration, Instant};

use crate::platform::{self, Usage};

/// Time between readings for the Status page.
pub const EVERY: Duration = Duration::from_secs(5);

/// One reading, as shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub mb: u64,
    /// Percent of all cores; `None` until two readings were taken.
    pub cpu: Option<f64>,
}

impl Reading {
    /// `34 MB · 0.4 % CPU` (`-` for the CPU before it is known).
    pub fn text(&self) -> String {
        let cpu = self
            .cpu
            .map_or_else(|| "-".to_string(), |c| format!("{c:.1}"));
        format!("{} MB  \u{b7}  {cpu} % CPU", self.mb)
    }
}

#[derive(Default)]
pub struct UsageMeter {
    last: Option<(Instant, Option<Usage>)>,
    cpu: Option<f64>,
}

impl UsageMeter {
    /// The latest reading, read anew when the last one is older than [`EVERY`]; `None` where
    /// the system does not tell.
    pub fn read(&mut self) -> Option<Reading> {
        let now = Instant::now();
        if self.last.is_none_or(|(at, _)| now - at >= EVERY) {
            let fresh = platform::usage();
            if let (Some((at, Some(before))), Some(after)) = (self.last, fresh) {
                let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
                let used = after.cpu_time.saturating_sub(before.cpu_time);
                let seconds = (now - at).as_secs_f64().max(0.001);
                self.cpu = Some(used.as_secs_f64() / seconds / cores as f64 * 100.0);
            }
            self.last = Some((now, fresh));
        }
        let usage = self.last?.1?;
        Some(Reading {
            mb: usage.memory.div_ceil(1_048_576),
            cpu: self.cpu,
        })
    }
}

/// Long enough after going to the tray for the frames that free what the window drew.
const TRIM_AFTER: Duration = Duration::from_secs(3);
/// How often the memory is looked at in the tray: one frame, a cheap system call.
const TRIM_EVERY: Duration = Duration::from_secs(30);
/// Growth since the last trim that trims again (the stream buffers of a busy API client).
const TRIM_GROWTH: u64 = 16 << 20;

/// A while after the window goes to the tray the memory left unused goes back to the system,
/// and again whenever it grew there by [`TRIM_GROWTH`].
#[derive(Default)]
pub struct Trimmer {
    /// The next look, and the working set after the last trim.
    next: Option<(Instant, Option<u64>)>,
}

impl Trimmer {
    /// Called every frame; returns how soon to run a frame again while in the tray.
    pub fn tick(&mut self, in_tray: bool) -> Option<Duration> {
        let now = Instant::now();
        let memory = || platform::usage().map(|u| u.memory);
        match self.next {
            _ if !in_tray => {
                self.next = None;
                None
            }
            None => {
                self.next = Some((now + TRIM_AFTER, None));
                Some(TRIM_AFTER)
            }
            Some((at, floor)) if now >= at => {
                let mut after = floor;
                // Where the memory cannot be read, every time.
                if memory().is_none_or(|m| floor.is_none_or(|f| m > f + TRIM_GROWTH)) {
                    platform::trim_memory();
                    after = memory();
                }
                self.next = Some((now + TRIM_EVERY, after));
                Some(TRIM_EVERY)
            }
            Some((at, _)) => Some(at - now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_as_one_line() {
        let r = Reading {
            mb: 34,
            cpu: Some(0.44),
        };
        assert_eq!(r.text(), "34 MB  \u{b7}  0.4 % CPU");
        assert_eq!(Reading { cpu: None, ..r }.text(), "34 MB  \u{b7}  - % CPU");
    }

    #[test]
    fn trims_only_in_the_tray_after_a_pause() {
        let mut t = Trimmer::default();
        assert_eq!(t.tick(false), None);
        assert_eq!(t.tick(true), Some(TRIM_AFTER), "waits first");
        assert!(t.tick(true).is_some_and(|d| d <= TRIM_AFTER));
        assert_eq!(t.tick(false), None, "shown again: starts over");
        assert!(t.next.is_none());
    }
}
