//! The player, on foot, in EVA or in a seat: health, hydration, nutrition, radiation and the air
//! (for messages.rs). The game sends them everywhere.

use scmon_model::{Environment, Gauge, Locomotion, Message, MessageSettings, MessageStyle, Vitals};

use super::{Found, NEWS_S, level, limits};
use level::Level;

/// Radiation around the player, R/s, as the biometrics display colors it: amber, red.
const RADIATION: level::Limits = level::Limits {
    // As a level that falls: 1 is none.
    low: 1.0 - 0.05,
    critical: 1.0 - 0.5,
};
/// Dangerous again only after this long below it, s: not at each step along its edge.
const AGAIN_S: f64 = 30.0;
/// The air is another one after this long, s: a door or an airlock flickers.
const AIR_S: f64 = 1.0;

/// The air around the player: news when it changes, and when it is bad to begin with.
#[derive(Debug, Default)]
struct Air {
    breathable: Option<bool>,
    /// Since when it is another one.
    other: Option<f64>,
    news: Option<(Message, f64)>,
    seen: f64,
}

impl Air {
    fn update(&mut self, t: f64, breathable: Option<bool>) -> Option<Message> {
        // Without data for long it may be another place: from the start.
        if t - self.seen > level::KEEP_S {
            *self = Self::default();
        }
        if breathable.is_some() {
            self.seen = t;
        }
        match breathable {
            Some(now) if self.breathable != Some(now) => {
                if t - *self.other.get_or_insert(t) >= AIR_S {
                    self.other = None;
                    // Good air to begin with is no news.
                    let news = match (self.breathable, now) {
                        (_, false) => Some(Message::AirBad),
                        (Some(false), true) => Some(Message::AirOk),
                        _ => None,
                    };
                    self.news = news.map(|m| (m, t + NEWS_S));
                    self.breathable = Some(now);
                }
            }
            _ => self.other = None,
        }
        self.news.filter(|(_, until)| t < *until).map(|(m, _)| m)
    }
}

/// The health falls a little every few seconds while the player bleeds: steady this long, s, and
/// it is over.
const STEADY_S: f64 = 10.0;

/// Bleeding, of which the game's log tells only the beginning.
#[derive(Debug, Default)]
struct Bleeding {
    on: bool,
    health: f32,
    /// When the health fell last.
    fell: f64,
}

impl Bleeding {
    fn update(&mut self, t: f64, told: bool, health: Option<f32>) -> bool {
        if told {
            self.on = true;
            self.fell = t;
        }
        if let Some(health) = health {
            if health < self.health {
                self.fell = t;
            }
            self.health = health;
        }
        self.on &= t - self.fell < STEADY_S;
        self.on
    }
}

#[derive(Debug, Default)]
pub struct Monitor {
    health: level::Monitor,
    hydration: level::Monitor,
    nutrition: level::Monitor,
    radiation: level::Monitor,
    /// When it was last dangerous, and how often it became so since it began.
    danger: Option<f64>,
    worse: u32,
    air: Air,
    bleeding: Bleeding,
}

impl Monitor {
    /// `None`: no fresh data. `bleeding`: the game has just said so.
    pub fn update(
        &mut self,
        t: f64,
        locomotion: Option<Locomotion>,
        vitals: Option<&Vitals>,
        around: Option<&Environment>,
        bleeding: bool,
        s: &MessageSettings,
    ) -> Vec<Found> {
        let ratio = |g: fn(&Vitals) -> Option<Gauge>| vitals.and_then(g).and_then(|g| g.ratio);
        let health = ratio(|v| v.health);
        // Dead: over, and from the start afterwards.
        if health.is_some_and(|h| h <= 0.0) {
            *self = Self::default();
            return Vec::new();
        }
        let there = matches!(
            locomotion,
            Some(Locomotion::OnFoot | Locomotion::Eva | Locomotion::Seated)
        );
        let mut found = Vec::new();
        if self.bleeding.update(t, bleeding, health) {
            found.push(Found::new(Message::Bleeding).flashing(true));
        }
        for (monitor, value, critical, low) in [
            (
                &mut self.health,
                health,
                Message::HealthCritical,
                Message::HealthLow,
            ),
            (
                &mut self.hydration,
                ratio(|v| v.thirst),
                Message::HydrationCritical,
                Message::HydrationLow,
            ),
            (
                &mut self.nutrition,
                ratio(|v| v.hunger),
                Message::NutritionCritical,
                Message::NutritionLow,
            ),
        ] {
            let level = monitor.update(t, "", value.filter(|_| there), limits(s, critical, low));
            if level == Some(Level::Critical) {
                found.push(Found::new(critical).flashing(true));
            }
            if level.is_some() {
                found.push(Found::new(low));
            }
        }
        let around = around.filter(|_| there);
        let radiation = around.map(|e| 1.0 - e.radiation_rate);
        let level = self.radiation.update(t, "", radiation, RADIATION);
        let dangerous = level == Some(Level::Critical);
        if level.is_none() {
            self.worse = 0;
            self.danger = None;
        }
        if dangerous {
            if self.danger.is_none_or(|last| t - last >= AGAIN_S) {
                self.worse += 1;
            }
            self.danger = Some(t);
        }
        if level.is_some() {
            let mut f = Found::new(Message::Radiation).flashing(dangerous);
            f.worse = self.worse;
            if dangerous {
                f.style = MessageStyle::Warning;
            }
            found.push(f);
        }
        let air = self.air.update(t, around.map(|e| e.breathable));
        let vacuum = around.is_some_and(|e| e.air == Some(scmon_model::Air::Vacuum));
        found.extend(air.map(|m| Found {
            detail: (vacuum && m == Message::AirBad).then(|| "VACUUM".into()),
            ..Found::new(m)
        }));
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Player {
        health: f32,
        thirst: f32,
        radiation: f32,
        breathable: bool,
        locomotion: Locomotion,
    }

    const FINE: Player = Player {
        health: 100.0,
        thirst: 100.0,
        radiation: 0.0,
        breathable: true,
        locomotion: Locomotion::OnFoot,
    };

    /// What is found after `secs` like this, from `t`.
    fn hold(m: &mut Monitor, t: f64, secs: f64, p: &Player) -> Vec<Message> {
        let vitals = Vitals {
            health: Some(Gauge::new(p.health, 100.0)),
            thirst: Some(Gauge::new(p.thirst, 100.0)),
            hunger: Some(Gauge::new(80.0, 100.0)),
            ..Default::default()
        };
        let around = Environment {
            radiation_rate: p.radiation,
            breathable: p.breathable,
            ..Default::default()
        };
        let s = MessageSettings::default();
        let mut found = Vec::new();
        for i in 0..=(secs * 10.0) as u32 {
            let t = t + f64::from(i) / 10.0;
            found = m.update(
                t,
                Some(p.locomotion),
                Some(&vitals),
                Some(&around),
                false,
                &s,
            );
        }
        found.into_iter().map(|f| f.message).collect()
    }

    #[test]
    fn levels_at_the_players_limits() {
        use Message::{HealthCritical, HealthLow, HydrationCritical, HydrationLow};
        let mut m = Monitor::default();
        assert_eq!(hold(&mut m, 0.0, 1.0, &FINE), []);
        let health = |health| Player { health, ..FINE };
        assert_eq!(hold(&mut m, 2.0, 1.0, &health(50.0)), []);
        assert_eq!(hold(&mut m, 4.0, 1.0, &health(49.0)), [HealthLow]);
        let critical = [HealthCritical, HealthLow];
        assert_eq!(hold(&mut m, 6.0, 1.0, &health(29.0)), critical);
        // Dead.
        assert_eq!(hold(&mut m, 8.0, 1.0, &health(0.0)), []);
        let thirst = |thirst| Player { thirst, ..FINE };
        assert_eq!(hold(&mut m, 10.0, 1.0, &thirst(29.0)), [HydrationLow]);
        let critical = [HydrationCritical, HydrationLow];
        assert_eq!(hold(&mut m, 12.0, 1.0, &thirst(14.0)), critical);
        // In a seat too: the same one goes on.
        let seated = |thirst| Player {
            thirst,
            locomotion: Locomotion::Seated,
            ..FINE
        };
        assert_eq!(hold(&mut m, 14.0, 1.0, &seated(14.0)), critical);
        let mut m = Monitor::default();
        assert_eq!(hold(&mut m, 0.0, 1.0, &seated(22.5)), [HydrationLow]);
    }

    #[test]
    fn radiation_and_worse() {
        let mut m = Monitor::default();
        let rate = |radiation| Player { radiation, ..FINE };
        assert_eq!(hold(&mut m, 0.0, 1.0, &rate(0.04)), []);
        assert_eq!(hold(&mut m, 2.0, 1.0, &rate(0.1)), [Message::Radiation]);
        let s = MessageSettings::default();
        let mut at = |t, radiation_rate| {
            let around = Environment {
                radiation_rate,
                breathable: true,
                ..Default::default()
            };
            m.update(t, Some(Locomotion::Eva), None, Some(&around), false, &s);
            let found = m.update(
                t + 1.0,
                Some(Locomotion::Eva),
                None,
                Some(&around),
                false,
                &s,
            );
            found.first().map(|f| (f.style, f.worse))
        };
        assert_eq!(at(4.0, 3.0), Some((MessageStyle::Warning, 1)));
        assert_eq!(at(6.0, 0.2), Some((MessageStyle::Caution, 1)));
        // Along the edge of it, not said each time; after a while it is.
        assert_eq!(at(8.0, 3.0), Some((MessageStyle::Warning, 1)));
        assert_eq!(at(10.0, 0.2), Some((MessageStyle::Caution, 1)));
        assert_eq!(at(39.0, 3.0), Some((MessageStyle::Warning, 2)));
        assert_eq!(at(42.0, 0.0), None);
        assert_eq!(at(44.0, 3.0), Some((MessageStyle::Warning, 1)));
    }

    #[test]
    fn a_vacuum_is_named() {
        use scmon_model::Air;
        for (air, detail) in [(Air::Vacuum, Some("VACUUM")), (Air::Unbreathable, None)] {
            let around = Environment {
                air: Some(air),
                ..Default::default()
            };
            let mut m = Monitor::default();
            let s = MessageSettings::default();
            let mut at = |t| m.update(t, Some(Locomotion::Eva), None, Some(&around), false, &s);
            assert!(at(0.0).is_empty());
            let found = at(1.5);
            assert_eq!(found[0].message, Message::AirBad);
            assert_eq!(found[0].detail.as_deref(), detail);
        }
    }

    #[test]
    fn the_air_when_it_changes() {
        let bad = Player {
            breathable: false,
            ..FINE
        };
        let mut m = Monitor::default();
        assert_eq!(hold(&mut m, 0.0, 2.0, &FINE), []);
        // A flicker.
        assert_eq!(hold(&mut m, 3.0, 0.5, &bad), []);
        assert_eq!(hold(&mut m, 4.0, 1.0, &FINE), []);
        assert_eq!(hold(&mut m, 6.0, 2.0, &bad), [Message::AirBad]);
        assert_eq!(hold(&mut m, 9.0, 8.0, &bad), []);
        assert_eq!(hold(&mut m, 18.0, 2.0, &FINE), [Message::AirOk]);
        // Away for a while, then in another place: from the start.
        assert_eq!(hold(&mut m, 21.0, 2.0, &bad), [Message::AirBad]);
        assert_eq!(hold(&mut m, 60.0, 2.0, &FINE), []);
        assert_eq!(hold(&mut m, 63.0, 2.0, &bad), [Message::AirBad]);
        assert_eq!(hold(&mut m, 90.0, 2.0, &bad), [Message::AirBad]);
        // Bad to begin with, then into a ship's seat.
        let mut m = Monitor::default();
        assert_eq!(hold(&mut m, 0.0, 2.0, &bad), [Message::AirBad]);
        let seated = Player {
            locomotion: Locomotion::Seated,
            ..FINE
        };
        assert_eq!(hold(&mut m, 2.5, 2.0, &seated), [Message::AirOk]);
    }

    #[test]
    fn bleeding_while_the_health_falls() {
        let s = MessageSettings::default();
        let mut m = Monitor::default();
        let mut at = |t, told, health| {
            let vitals = Vitals {
                health: Some(Gauge::new(health, 100.0)),
                ..Default::default()
            };
            let found = m.update(t, Some(Locomotion::OnFoot), Some(&vitals), None, told, &s);
            found.iter().any(|f| f.message == Message::Bleeding)
        };
        assert!(!at(0.0, false, 90.0));
        assert!(!at(1.0, false, 80.0), "a hit alone is no bleeding");
        assert!(at(2.0, true, 80.0));
        assert!(at(9.0, false, 79.0) && at(18.0, false, 78.0));
        // Healed with a pen, and steady since.
        assert!(at(20.0, false, 95.0) && !at(28.5, false, 95.0));
        assert!(!at(30.0, false, 60.0), "over until the game says it again");
        assert!(at(31.0, true, 60.0));
        assert!(!at(32.0, false, 0.0), "dead");
        assert!(!at(33.0, false, 100.0));
    }
}
