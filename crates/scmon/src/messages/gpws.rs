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
//! Only over a planet or moon ([over_ground]): in space the radar altitude is that of a station, an
//! asteroid or another ship.
//!
//! With the landing gear (or the VTOL) out the ship is landing: no warning at all.
//!
//! A warning starts after it held 0.4 s (radar altitude jumps over cliffs and buildings) and steps
//! down after 1.5 s below it. TOO LOW TERRAIN is worse with each 20 % of the radar altitude lost
//! (said again then, as Honeywell's EGPWS does). messages.rs feeds it, shows it and says it.

/// Warnings by rising priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Callout {
    TooLowTerrain,
    Terrain,
    PullUp,
}

pub const TERRAIN_S: f32 = 30.0;
pub const PULL_UP_S: f32 = 10.0;
/// Nothing above this radar altitude (descents from orbit) or below this one (touching down).
const CEILING_M: f32 = scmon_model::TERRAIN_M;
const FLOOR_M: f32 = 8.0;
/// Closing slower than this never warns.
const MIN_CLOSURE_MPS: f32 = 2.0;
/// TOO LOW TERRAIN: only faster than this.
const TOO_LOW_SPEED_MPS: f32 = 50.0;
const RAISE_S: f64 = 0.4;
const LOWER_S: f64 = 1.5;
/// TOO LOW TERRAIN is worse at this much of the radar altitude it was last said at.
const WORSE: f32 = 0.8;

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
    /// A spaceship with fresh flight data, [over_ground].
    pub flying: bool,
    /// TERRAIN only at this radar altitude or lower.
    pub terrain_m: f32,
    /// TOO LOW TERRAIN under this one.
    pub too_low_m: f32,
}

/// The ground cannot be higher than this over a planet's zero: what the radar sees there is a
/// station in orbit.
const HIGHEST_GROUND_M: f32 = 20_000.0;

/// Whether what is below is the ground of a planet or moon. In space, and in a station, the game
/// sends no altitude, though the radar altitude may be there.
pub fn over_ground(f: &scmon_model::Flight) -> bool {
    f.altitude_m
        .is_some_and(|a| a - f.radar_altitude_m.unwrap_or(0.0) < HIGHEST_GROUND_M)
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
    /// The radar altitude TOO LOW TERRAIN began or last got worse at, and how often it did.
    low: Option<f32>,
    worse: u32,
}

impl Monitor {
    /// How many times the warning in force got worse since it began.
    pub fn worse(&self) -> u32 {
        self.worse
    }

    #[cfg(test)]
    fn active(&self) -> Option<Callout> {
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
            self.low = None;
            self.worse = 0;
        }
        // Not while it is on its way to another warning, or none.
        if let (Some(Callout::TooLowTerrain), true, Some(radar)) =
            (self.active, want == self.active, s.radar_m)
        {
            match self.low {
                Some(low) if radar > low * WORSE => {}
                Some(_) => {
                    self.low = Some(radar);
                    self.worse += 1;
                }
                None => self.low = Some(radar),
            }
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
            if tti < TERRAIN_S && radar <= s.terrain_m {
                return Some(Callout::Terrain);
            }
        }
        (radar < s.too_low_m && s.speed_mps > TOO_LOW_SPEED_MPS && s.vertical_mps <= 0.5)
            .then_some(Callout::TooLowTerrain)
    }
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
            terrain_m: CEILING_M,
            too_low_m: scmon_model::TOO_LOW_M,
            ..Default::default()
        }
    }

    #[test]
    fn stations_are_no_ground() {
        let at = |altitude_m, radar_altitude_m| {
            over_ground(&scmon_model::Flight {
                altitude_m,
                radar_altitude_m,
                ..Default::default()
            })
        };
        assert!(at(Some(520.0), Some(400.0)));
        // A moon's valley below its zero, high mountains, too high for the radar.
        assert!(at(Some(-300.0), Some(40.0)));
        assert!(at(Some(9000.0), Some(50.0)));
        assert!(at(Some(15_000.0), None));
        // Open space over a station's deck, and a station in a low orbit.
        assert!(!at(None, Some(40.0)));
        assert!(!at(None, None));
        assert!(!at(Some(120_000.0), Some(40.0)));
    }

    #[test]
    fn leaving_the_ground_clears_at_once() {
        let mut m = Monitor::default();
        let dive = |t: f64| flying(300.0 - 50.0 * t as f32, -50.0, 100.0);
        assert_eq!(run(&mut m, 0.0, 1.0, dive), Some(Callout::PullUp));
        let space = |t| Sample {
            flying: false,
            ..dive(t)
        };
        assert_eq!(run(&mut m, 1.0, 0.2, space), None);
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
    fn altitudes_are_the_users() {
        // 24 s from the ground, but above the altitude set for TERRAIN.
        let mut m = Monitor::default();
        let high = |t: f64| Sample {
            terrain_m: 1000.0,
            too_low_m: 100.0,
            ..flying(1200.0 - 50.0 * t as f32, -50.0, 150.0)
        };
        assert_eq!(run(&mut m, 0.0, 1.0, high), None);
        assert_eq!(run(&mut m, 5.0, 1.0, high), Some(Callout::Terrain));
        let mut m = Monitor::default();
        let low = |_| Sample {
            too_low_m: 100.0,
            ..flying(80.0, 0.0, 120.0)
        };
        assert_eq!(run(&mut m, 0.0, 1.0, low), Some(Callout::TooLowTerrain));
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
    fn too_low_gets_worse_by_a_fifth() {
        let mut m = Monitor::default();
        let at = |radar| {
            move |_| Sample {
                too_low_m: 30.0,
                ..flying(radar, 0.0, 120.0)
            }
        };
        for (i, (radar, worse)) in [
            (28.0, 0),
            (24.0, 0),
            (22.0, 1),
            (18.0, 1),
            (17.0, 2),
            (25.0, 2),
        ]
        .into_iter()
        .enumerate()
        {
            // Slowly, or the falling altitude is a PULL UP.
            m.radar = None;
            m.radar_closure = 0.0;
            let r = run(&mut m, i as f64, 1.0, at(radar));
            assert_eq!(
                (r, m.worse()),
                (Some(Callout::TooLowTerrain), worse),
                "{radar}"
            );
        }
        // Over, and again: from the start.
        run(&mut m, 6.0, 2.0, |_| flying(400.0, 5.0, 120.0));
        m.radar = None;
        run(&mut m, 8.0, 1.0, at(20.0));
        assert_eq!((m.active(), m.worse()), (Some(Callout::TooLowTerrain), 0));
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
