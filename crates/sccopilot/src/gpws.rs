//! Ground proximity warning, after an airliner's GPWS: spoken TERRAIN / PULL UP / TOO LOW TERRAIN
//! and a box on the flight display.
//!
//! The telemetry has no terrain ahead, only the radar altitude straight down, the vertical speed
//! and the speed. The closure rate is the faster of the descent and the radar altitude falling
//! (rising ground below), the time to impact the radar altitude over it:
//! - TERRAIN at under 30 s;
//! - PULL UP at under 10 s;
//! - TOO LOW TERRAIN fast and low, not climbing.
//!
//! With the landing gear (or the VTOL) out the ship is landing: no warning at all.
//!
//! A warning starts after it held 0.4 s (radar altitude jumps over cliffs and buildings) and steps
//! down after 1.5 s below it. It runs on its own thread with its own stream from ScMon, so it
//! speaks whatever page is shown and while the window is minimized.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use scmon_client::{Client, Live};
use scmon_model::{Flight, LandingGear, Vehicle, VehicleKind};

/// Warnings by rising priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Callout {
    TooLowTerrain,
    Terrain,
    PullUp,
}

impl Callout {
    /// Shown on the flight display (aviation English, like the voice).
    pub fn label(self) -> &'static str {
        match self {
            Callout::TooLowTerrain => "TOO LOW TERRAIN",
            Callout::Terrain => "TERRAIN",
            Callout::PullUp => "PULL UP",
        }
    }

    /// Red warning, else amber caution.
    pub fn is_warning(self) -> bool {
        self == Callout::PullUp
    }

    fn clip(self) -> &'static str {
        match self {
            Callout::TooLowTerrain => "too_low_terrain.wav",
            Callout::Terrain => "terrain.wav",
            Callout::PullUp => "pull_up.wav",
        }
    }

    fn speech(self) -> &'static str {
        match self {
            Callout::TooLowTerrain => "Too low. Terrain.",
            Callout::Terrain => "Terrain. Terrain.",
            Callout::PullUp => "Pull up. Pull up.",
        }
    }

    /// Seconds from one callout to the next while it lasts.
    fn repeat_s(self) -> f64 {
        match self {
            Callout::PullUp => 1.6,
            _ => 4.0,
        }
    }
}

pub const TERRAIN_S: f32 = 30.0;
pub const PULL_UP_S: f32 = 10.0;
/// Nothing above this radar altitude (descents from orbit) or below this one (touching down).
const CEILING_M: f32 = 3000.0;
const FLOOR_M: f32 = 8.0;
/// Closing slower than this never warns.
const MIN_CLOSURE_MPS: f32 = 2.0;
/// TOO LOW TERRAIN: below this radar altitude, faster than this.
const TOO_LOW_M: f32 = 25.0;
const TOO_LOW_SPEED_MPS: f32 = 50.0;
const RAISE_S: f64 = 0.4;
const LOWER_S: f64 = 1.5;

/// One look at the telemetry.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sample {
    /// Seconds, any origin.
    pub t: f64,
    pub radar_m: Option<f32>,
    pub vertical_mps: f32,
    pub speed_mps: f32,
    pub gear_out: bool,
    pub landed: bool,
    /// A spaceship with fresh flight data.
    pub flying: bool,
}

/// Seconds to impact at `closure` m/s from `radar` m; `None` when not closing.
pub fn time_to_impact(radar: f32, closure: f32) -> Option<f32> {
    (closure >= MIN_CLOSURE_MPS).then(|| radar / closure)
}

#[derive(Debug, Default)]
pub struct Monitor {
    /// The last radar altitude that differed from the one before, and when.
    radar: Option<(f64, f32)>,
    /// Radar altitude falling, m/s, smoothed.
    radar_closure: f32,
    /// What the last samples asked for and since when.
    wanted: Option<(Option<Callout>, f64)>,
    active: Option<Callout>,
}

impl Monitor {
    pub fn active(&self) -> Option<Callout> {
        self.active
    }

    pub fn update(&mut self, s: &Sample) -> Option<Callout> {
        let want = self.want(s);
        let since = match self.wanted {
            Some((w, since)) if w == want => since,
            _ => s.t,
        };
        self.wanted = Some((want, since));
        let held = s.t - since;
        let raise = want > self.active && held >= RAISE_S;
        // Out of the envelope (landed, no radar altitude) or the gear out clears at once.
        let lower = want < self.active && (held >= LOWER_S || !s.flying || s.landed || s.gear_out);
        if raise || lower {
            self.active = want;
        }
        self.active
    }

    fn want(&mut self, s: &Sample) -> Option<Callout> {
        let radar = match s.radar_m {
            Some(r) if s.flying && !s.landed && r.is_finite() && r >= 0.0 => r,
            _ => {
                self.radar = None;
                self.radar_closure = 0.0;
                return None;
            }
        };
        match self.radar {
            Some((t0, r0)) if r0 != radar => {
                let dt = (s.t - t0) as f32;
                if dt > 0.0 && dt < 1.0 {
                    let rate = ((r0 - radar) / dt).clamp(-500.0, 500.0);
                    let k = (dt / 0.7).min(1.0);
                    self.radar_closure += (rate - self.radar_closure) * k;
                } else {
                    self.radar_closure = 0.0;
                }
                self.radar = Some((s.t, radar));
            }
            Some((t0, _)) if s.t - t0 > 1.0 => self.radar_closure = 0.0,
            Some(_) => {}
            None => self.radar = Some((s.t, radar)),
        }
        if s.gear_out || !(FLOOR_M..=CEILING_M).contains(&radar) {
            return None;
        }
        let closure = self.radar_closure.max(-s.vertical_mps);
        if let Some(tti) = time_to_impact(radar, closure) {
            if tti < PULL_UP_S {
                return Some(Callout::PullUp);
            }
            if tti < TERRAIN_S {
                return Some(Callout::Terrain);
            }
        }
        (radar < TOO_LOW_M && s.speed_mps > TOO_LOW_SPEED_MPS && s.vertical_mps <= 0.5)
            .then_some(Callout::TooLowTerrain)
    }
}

/// What the flight display reads; dropping it stops the thread.
pub struct Gpws {
    pub state: Arc<Mutex<Option<Callout>>>,
    pub enabled: Arc<AtomicBool>,
    /// The callouts spoken (the sound setting); off, they only show.
    pub sound: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Gpws {
    pub fn start(client: &Client, enabled: bool, sound: bool, ctx: egui::Context) -> Self {
        let state = Arc::new(Mutex::new(None));
        let enabled = Arc::new(AtomicBool::new(enabled));
        let sound = Arc::new(AtomicBool::new(sound));
        let stop = Arc::new(AtomicBool::new(false));
        let (client, st, en, so, sp) = (
            client.clone(),
            state.clone(),
            enabled.clone(),
            sound.clone(),
            stop.clone(),
        );
        let _ = std::thread::Builder::new()
            .name("gpws".into())
            .spawn(move || watch(client, st, en, so, sp, ctx));
        Self {
            state,
            enabled,
            sound,
            stop,
        }
    }

    pub fn active(&self) -> Option<Callout> {
        if !self.enabled.load(Ordering::Relaxed) {
            return None;
        }
        self.state.lock().ok().and_then(|s| *s)
    }
}

impl Drop for Gpws {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

const RESOURCES: &[&str] = &["vehicle", "vehicle/flight", "vehicle/landing-gear"];

fn watch(
    client: Client,
    state: Arc<Mutex<Option<Callout>>>,
    enabled: Arc<AtomicBool>,
    sound: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let mut live = Live::start(&client, RESOURCES, 20.0, || {});
    let speaker = speaker();
    let start = Instant::now();
    let mut monitor = Monitor::default();
    let mut last_said: Option<(Callout, f64)> = None;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
        live.drain();
        let t = start.elapsed().as_secs_f64();
        let flight = live.get::<Flight>("vehicle/flight");
        let veh = live.data::<Vehicle>("vehicle");
        let gear = live.data::<LandingGear>("vehicle/landing-gear");
        let fresh = flight.meta.available && !flight.meta.stale;
        let f = flight.data.filter(|_| fresh);
        let sample = Sample {
            t,
            radar_m: f.as_ref().and_then(|f| f.radar_altitude_m),
            vertical_mps: f.as_ref().map_or(0.0, |f| f.vertical_speed_mps),
            speed_mps: f.as_ref().map_or(0.0, |f| f.speed_mps),
            gear_out: gear.is_some_and(|g| {
                [g.gear, g.vtol]
                    .iter()
                    .any(|d| d.and_then(|d| d.is_out()) == Some(true))
            }),
            landed: veh.as_ref().and_then(|v| v.is_landed).unwrap_or(false),
            flying: f.is_some() && veh.as_ref().map(|v| v.kind) == Some(VehicleKind::Spaceship),
        };
        let before = monitor.active();
        let now = monitor.update(&sample);
        if now != before {
            if let Ok(mut s) = state.lock() {
                *s = now;
            }
            ctx.request_repaint();
        }
        let Some(c) =
            now.filter(|_| enabled.load(Ordering::Relaxed) && sound.load(Ordering::Relaxed))
        else {
            last_said = None;
            continue;
        };
        let due = match last_said {
            Some((said, at)) => said != c || t - at >= c.repeat_s(),
            None => true,
        };
        if due {
            let _ = speaker.send(c);
            last_said = Some((c, t));
        }
    }
}

/// The voice thread: plays the newest callout asked for, the clip if there is one, else speech.
fn speaker() -> Sender<Callout> {
    let (tx, rx) = mpsc::channel::<Callout>();
    let _ = std::thread::Builder::new()
        .name("gpws-voice".into())
        .spawn(move || speak(rx));
    tx
}

fn speak(rx: Receiver<Callout>) {
    let dirs = crate::settings::sound_dirs();
    let mut voice: Option<Option<crate::platform::Voice>> = None;
    while let Ok(mut c) = rx.recv() {
        // Skip what queued up while the last one played: only the newest counts.
        while let Ok(next) = rx.try_recv() {
            c = next;
        }
        if let Some(path) = clip(&dirs, c)
            && crate::platform::play_wav(&path)
        {
            continue;
        }
        if let Some(v) = voice.get_or_insert_with(crate::platform::Voice::new) {
            v.say(c.speech());
        }
    }
}

fn clip(dirs: &[PathBuf], c: Callout) -> Option<PathBuf> {
    dirs.iter().map(|d| d.join(c.clip())).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut Monitor, from: f64, secs: f64, f: impl Fn(f64) -> Sample) -> Option<Callout> {
        let mut t = from;
        let mut last = None;
        while t < from + secs {
            let mut s = f(t);
            s.t = t;
            last = m.update(&s);
            t += 0.1;
        }
        last
    }

    fn flying(radar: f32, vs: f32, speed: f32) -> Sample {
        Sample {
            radar_m: Some(radar),
            vertical_mps: vs,
            speed_mps: speed,
            flying: true,
            ..Default::default()
        }
    }

    #[test]
    fn level_flight_is_quiet() {
        let mut m = Monitor::default();
        assert_eq!(run(&mut m, 0.0, 5.0, |_| flying(500.0, 0.0, 200.0)), None);
    }

    #[test]
    fn descent_warns_then_pulls_up() {
        let mut m = Monitor::default();
        // 50 m/s down from 1200 m: 24 s to impact.
        let r = run(&mut m, 0.0, 1.0, |t| {
            flying(1200.0 - 50.0 * t as f32, -50.0, 150.0)
        });
        assert_eq!(r, Some(Callout::Terrain));
        // 400 m at 50 m/s: 8 s.
        let r = run(&mut m, 1.0, 1.0, |t| {
            flying(400.0 - 50.0 * (t - 1.0) as f32, -50.0, 150.0)
        });
        assert_eq!(r, Some(Callout::PullUp));
    }

    #[test]
    fn rising_ground_counts_without_descent() {
        let mut m = Monitor::default();
        // Level, ground rising 40 m/s under the ship from 300 m: 7.5 s.
        let r = run(&mut m, 0.0, 2.0, |t| {
            flying(300.0 - 40.0 * t as f32, 0.0, 200.0)
        });
        assert_eq!(r, Some(Callout::PullUp));
    }

    #[test]
    fn short_spike_is_ignored() {
        let mut m = Monitor::default();
        run(&mut m, 0.0, 2.0, |_| flying(500.0, 0.0, 200.0));
        // One frame over a tower, then back.
        let r = run(&mut m, 2.0, 0.2, |_| flying(500.0, -100.0, 200.0));
        assert_eq!(r, None);
        assert_eq!(run(&mut m, 2.2, 2.0, |_| flying(500.0, 0.0, 200.0)), None);
    }

    #[test]
    fn landing_with_gear_is_quiet() {
        let mut m = Monitor::default();
        // Gear out, 5 m/s down from 60 m: 12 s, then 6 s; a normal landing.
        let r = run(&mut m, 0.0, 10.0, |t| Sample {
            gear_out: true,
            ..flying(60.0 - 5.0 * t as f32, -5.0, 10.0)
        });
        assert_eq!(r, None);
        // Gear out, even diving at 30 m/s or fast and low: no warning.
        let mut m = Monitor::default();
        let r = run(&mut m, 0.0, 1.0, |t| Sample {
            gear_out: true,
            ..flying(250.0 - 30.0 * t as f32, -30.0, 60.0)
        });
        assert_eq!(r, None);
        let r = run(&mut m, 1.0, 1.0, |_| Sample {
            gear_out: true,
            ..flying(15.0, 0.0, 120.0)
        });
        assert_eq!(r, None);
    }

    #[test]
    fn too_low_and_clears() {
        let mut m = Monitor::default();
        assert_eq!(
            run(&mut m, 0.0, 1.0, |_| flying(15.0, 0.0, 120.0)),
            Some(Callout::TooLowTerrain)
        );
        // Climbing away: stays a moment, then clears.
        assert_eq!(
            run(&mut m, 1.0, 0.5, |_| flying(40.0, 5.0, 120.0)),
            Some(Callout::TooLowTerrain)
        );
        assert_eq!(run(&mut m, 1.5, 2.0, |_| flying(40.0, 5.0, 120.0)), None);
    }

    #[test]
    fn landing_clears_at_once() {
        let mut m = Monitor::default();
        run(&mut m, 0.0, 1.0, |t| {
            flying(300.0 - 50.0 * t as f32, -50.0, 100.0)
        });
        assert_eq!(m.active(), Some(Callout::PullUp));
        // Gear out in the middle of it: quiet at once.
        let mut g = Monitor::default();
        run(&mut g, 0.0, 1.0, |t| {
            flying(300.0 - 50.0 * t as f32, -50.0, 100.0)
        });
        assert_eq!(g.active(), Some(Callout::PullUp));
        let r = run(&mut g, 1.0, 0.2, |t| Sample {
            gear_out: true,
            ..flying(250.0 - 50.0 * t as f32, -50.0, 100.0)
        });
        assert_eq!(r, None);
        let r = run(&mut m, 1.0, 0.2, |_| Sample {
            landed: true,
            ..flying(0.5, 0.0, 0.0)
        });
        assert_eq!(r, None);
    }
}
