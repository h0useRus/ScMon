//! Hull and shield levels: low and critical, each under a limit of the user's (for messages.rs).

/// By rising priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Low,
    Critical,
}

/// Under which ratio (0..1) each begins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub low: f32,
    pub critical: f32,
}

/// A level ends this much above where it began: a repair, not a value trembling at the limit.
const HYSTERESIS: f32 = 0.02;
/// One odd frame is no damage.
const RAISE_S: f64 = 0.3;
/// Without data the warning stays this long (a dropout), then ends (the player left the ship).
pub const KEEP_S: f64 = 4.0;

#[derive(Debug, Default)]
pub struct Monitor {
    active: Option<Level>,
    /// Since when it is worse than `active` says.
    worse: Option<f64>,
    seen: f64,
    ship: String,
}

impl Monitor {
    /// `value` 0..1 of the vehicle `ship` (its class name); `None` without fresh data.
    pub fn update(
        &mut self,
        t: f64,
        ship: &str,
        value: Option<f32>,
        limits: Limits,
    ) -> Option<Level> {
        let Some(h) = value.filter(|h| h.is_finite()) else {
            self.worse = None;
            if t - self.seen > KEEP_S {
                self.active = None;
            }
            return self.active;
        };
        self.seen = t;
        if self.ship != ship {
            *self = Self {
                seen: t,
                ship: ship.to_string(),
                ..Self::default()
            };
        }
        let level = |margin: f32| {
            if h < limits.critical + margin {
                Some(Level::Critical)
            } else if h < limits.low + margin {
                Some(Level::Low)
            } else {
                None
            }
        };
        if level(0.0) > self.active {
            if t - *self.worse.get_or_insert(t) >= RAISE_S {
                self.active = level(0.0);
                self.worse = None;
            }
        } else {
            self.worse = None;
            self.active = self.active.min(level(HYSTERESIS));
        }
        self.active
    }
}

/// Shields that are off, or still charging after they were switched on, are no damage: their level
/// counts from the moment it was up.
#[derive(Debug, Default)]
pub struct ShieldGuard {
    up: bool,
    ship: String,
}

impl ShieldGuard {
    /// Charged enough to count: half, or more when the warning begins higher.
    const UP: f32 = 0.5;

    /// The level to watch: a full one while the shields do not count.
    pub fn level(&mut self, ship: &str, level: Option<f32>, on: bool, low: f32) -> Option<f32> {
        // First: a dropout has no ship either, and is no other ship.
        let level = level?;
        if self.ship != ship {
            self.ship = ship.to_string();
            self.up = false;
        }
        self.up = on && (self.up || level >= Self::UP.max(low + HYSTERESIS));
        Some(if self.up { level } else { 1.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        low: 0.30,
        critical: 0.15,
    };

    /// The state after `hull` for a second, from `t`.
    fn hold(m: &mut Monitor, t: f64, hull: Option<f32>) -> Option<Level> {
        (0..10)
            .map(|i| m.update(t + f64::from(i) * 0.1, "DRAK_Corsair", hull, LIMITS))
            .last()
            .flatten()
    }

    #[test]
    fn levels() {
        let mut m = Monitor::default();
        assert_eq!(hold(&mut m, 0.0, Some(1.0)), None);
        assert_eq!(hold(&mut m, 1.0, Some(0.30)), None);
        assert_eq!(hold(&mut m, 2.0, Some(0.29)), Some(Level::Low));
        assert_eq!(hold(&mut m, 3.0, Some(0.15)), Some(Level::Low));
        assert_eq!(hold(&mut m, 4.0, Some(0.14)), Some(Level::Critical));
        assert_eq!(hold(&mut m, 5.0, Some(0.0)), Some(Level::Critical));
        // Repaired.
        assert_eq!(hold(&mut m, 6.0, Some(0.2)), Some(Level::Low));
        assert_eq!(hold(&mut m, 7.0, Some(0.9)), None);
    }

    #[test]
    fn trembling_at_the_limit_keeps_one_level() {
        let mut m = Monitor::default();
        assert_eq!(hold(&mut m, 0.0, Some(0.14)), Some(Level::Critical));
        assert_eq!(hold(&mut m, 1.0, Some(0.16)), Some(Level::Critical));
        assert_eq!(hold(&mut m, 2.0, Some(0.18)), Some(Level::Low));
        assert_eq!(hold(&mut m, 3.0, Some(0.31)), Some(Level::Low));
    }

    #[test]
    fn one_odd_frame_is_ignored() {
        let mut m = Monitor::default();
        hold(&mut m, 0.0, Some(1.0));
        assert_eq!(m.update(1.0, "DRAK_Corsair", Some(0.0), LIMITS), None);
        assert_eq!(hold(&mut m, 1.1, Some(1.0)), None);
        assert_eq!(m.update(2.1, "DRAK_Corsair", Some(0.0), LIMITS), None);
    }

    #[test]
    fn dropout_and_leaving() {
        let mut m = Monitor::default();
        hold(&mut m, 0.0, Some(0.1));
        assert_eq!(hold(&mut m, 1.0, None), Some(Level::Critical));
        assert_eq!(hold(&mut m, 6.0, None), None);
        // Another ship starts anew.
        hold(&mut m, 7.0, Some(0.1));
        assert_eq!(m.update(8.0, "ORIG_100i", Some(1.0), LIMITS), None);
    }

    #[test]
    fn shields_count_once_they_were_up() {
        let mut g = ShieldGuard::default();
        // Just switched on, charging.
        assert_eq!(g.level("a", Some(0.1), true, 0.3), Some(1.0));
        assert_eq!(g.level("a", Some(0.6), true, 0.3), Some(0.6));
        // Hit.
        assert_eq!(g.level("a", Some(0.1), true, 0.3), Some(0.1));
        assert_eq!(g.level("", None, true, 0.3), None);
        assert_eq!(g.level("a", Some(0.0), true, 0.3), Some(0.0));
        // Off, on again, another ship.
        assert_eq!(g.level("a", Some(0.0), false, 0.3), Some(1.0));
        assert_eq!(g.level("a", Some(0.2), true, 0.3), Some(1.0));
        assert_eq!(g.level("a", Some(0.9), true, 0.3), Some(0.9));
        assert_eq!(g.level("b", Some(0.2), true, 0.3), Some(1.0));
    }

    #[test]
    fn the_limits_are_the_users() {
        let limits = Limits {
            low: 0.8,
            critical: 0.6,
        };
        let mut m = Monitor::default();
        m.update(0.0, "a", Some(0.7), limits);
        assert_eq!(m.update(1.0, "a", Some(0.7), limits), Some(Level::Low));
        // Shields charging past a high limit do not warn on the way.
        let mut g = ShieldGuard::default();
        assert_eq!(g.level("a", Some(0.7), true, limits.low), Some(1.0));
        assert_eq!(g.level("a", Some(0.9), true, limits.low), Some(0.9));
        assert_eq!(g.level("a", Some(0.7), true, limits.low), Some(0.7));
    }
}
