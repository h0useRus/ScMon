//! The player on foot or in EVA: health, hydration, nutrition, radiation and the air (for
//! messages.rs). In a seat the ship looks after them, and nothing is said.

use scmon_model::{Environment, Gauge, Locomotion, Message, MessageSettings, MessageStyle, Vitals};

use super::{Found, NEWS_S, level, limits};
use level::Level;

/// Radiation around the player, R/s, as the biometrics display colors it: amber, red.
const RADIATION: level::Limits = level::Limits {
    // As a level that falls: 1 is none.
    low: 1.0 - 0.05,
    critical: 1.0 - 0.5,
};
/// The air is another one after this long, s: a door or an airlock flickers.
const AIR_S: f64 = 1.0;

/// The air around the player: news when it changes, and when it is bad to begin with.
#[derive(Debug, Default)]
struct Air {
    breathable: Option<bool>,
    /// Since when it is another one.
    other: Option<f64>,
    news: Option<(Message, f64)>,
}

impl Air {
    fn update(&mut self, t: f64, breathable: Option<bool>) -> Option<Message> {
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

#[derive(Debug, Default)]
pub struct Monitor {
    health: level::Monitor,
    hydration: level::Monitor,
    nutrition: level::Monitor,
    radiation: level::Monitor,
    air: Air,
}

impl Monitor {
    /// `None`: no fresh data.
    pub fn update(
        &mut self,
        t: f64,
        locomotion: Option<Locomotion>,
        vitals: Option<&Vitals>,
        around: Option<&Environment>,
        s: &MessageSettings,
    ) -> Vec<Found> {
        let ratio = |g: fn(&Vitals) -> Option<Gauge>| vitals.and_then(g).and_then(|g| g.ratio);
        let health = ratio(|v| v.health);
        // In a seat, or dead: over, and from the start afterwards.
        if locomotion == Some(Locomotion::Seated) || health.is_some_and(|h| h <= 0.0) {
            *self = Self::default();
            return Vec::new();
        }
        let walks = matches!(locomotion, Some(Locomotion::OnFoot | Locomotion::Eva));
        let mut found = Vec::new();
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
            let level = monitor.update(t, "", value.filter(|_| walks), limits(s, critical, low));
            if level == Some(Level::Critical) {
                found.push(Found::new(critical).flashing(true));
            }
            if level.is_some() {
                found.push(Found::new(low));
            }
        }
        let around = around.filter(|_| walks);
        let radiation = around.map(|e| 1.0 - e.radiation_rate);
        match self.radiation.update(t, "", radiation, RADIATION) {
            Some(Level::Critical) => found.push(Found {
                style: MessageStyle::Warning,
                worse: 1,
                ..Found::new(Message::Radiation).flashing(true)
            }),
            Some(Level::Low) => found.push(Found::new(Message::Radiation)),
            None => {}
        }
        let air = self.air.update(t, around.map(|e| e.breathable));
        found.extend(air.map(Found::new));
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
            found = m.update(t, Some(p.locomotion), Some(&vitals), Some(&around), &s);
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
        // In a seat nothing, and outside again.
        let seated = Player {
            locomotion: Locomotion::Seated,
            ..thirst(14.0)
        };
        assert_eq!(hold(&mut m, 14.0, 1.0, &seated), []);
        assert_eq!(hold(&mut m, 16.0, 1.0, &thirst(14.0)), critical);
    }

    #[test]
    fn radiation_and_worse() {
        let mut m = Monitor::default();
        let rate = |radiation| Player { radiation, ..FINE };
        assert_eq!(hold(&mut m, 0.0, 1.0, &rate(0.04)), []);
        assert_eq!(hold(&mut m, 2.0, 1.0, &rate(0.1)), [Message::Radiation]);
        let around = Environment {
            radiation_rate: 3.0,
            breathable: true,
            ..Default::default()
        };
        let s = MessageSettings::default();
        let mut at = |t| m.update(t, Some(Locomotion::Eva), None, Some(&around), &s);
        at(4.0);
        let found = at(5.0);
        assert_eq!((found[0].style, found[0].worse), (MessageStyle::Warning, 1));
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
        // Out of a ship into bad air.
        let mut m = Monitor::default();
        assert_eq!(hold(&mut m, 0.0, 2.0, &bad), [Message::AirBad]);
    }
}
