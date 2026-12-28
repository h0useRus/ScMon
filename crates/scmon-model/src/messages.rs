//! The messages ScMon finds in the telemetry: missile, proximity, terrain, hull and shields.
//! What each is called, where it begins, and the player's choice (`/vehicle/messages`, the
//! settings' `messages`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Message {
    PullUp,
    Missile,
    Terrain,
    TooLowTerrain,
    HullCritical,
    ShieldsCritical,
    HullLow,
    ShieldsLow,
    Proximity,
}

/// TERRAIN is never said higher than this radar altitude.
pub const TERRAIN_M: f32 = 3000.0;
/// TOO LOW TERRAIN begins under this one.
pub const TOO_LOW_M: f32 = 25.0;

impl Message {
    /// The most urgent first: said in this order.
    pub const ALL: [Message; 9] = [
        Message::PullUp,
        Message::Missile,
        Message::Terrain,
        Message::TooLowTerrain,
        Message::HullCritical,
        Message::ShieldsCritical,
        Message::HullLow,
        Message::ShieldsLow,
        Message::Proximity,
    ];

    /// The same, as the settings list them: those without a threshold first, then what belongs
    /// together one under another.
    pub const LISTED: [Message; 9] = [
        Message::PullUp,
        Message::Missile,
        Message::Proximity,
        Message::Terrain,
        Message::TooLowTerrain,
        Message::HullLow,
        Message::HullCritical,
        Message::ShieldsLow,
        Message::ShieldsCritical,
    ];

    /// Its name in the settings, of its clips and (with `msg-`) of its description; the same as
    /// in JSON.
    pub fn id(self) -> &'static str {
        match self {
            Message::PullUp => "pull_up",
            Message::Missile => "missile",
            Message::Terrain => "terrain",
            Message::TooLowTerrain => "too_low_terrain",
            Message::HullCritical => "hull_critical",
            Message::ShieldsCritical => "shields_critical",
            Message::HullLow => "hull_low",
            Message::ShieldsLow => "shields_low",
            Message::Proximity => "proximity",
        }
    }

    /// Shown on the displays (aviation English, like the voice).
    pub fn label(self) -> &'static str {
        match self {
            Message::PullUp => "PULL UP",
            Message::Missile => "MISSILE",
            Message::Terrain => "TERRAIN",
            Message::TooLowTerrain => "TOO LOW TERRAIN",
            Message::HullCritical => "HULL CRITICAL",
            Message::ShieldsCritical => "SHIELDS CRITICAL",
            Message::HullLow => "HULL LOW",
            Message::ShieldsLow => "SHIELDS LOW",
            Message::Proximity => "PROXIMITY",
        }
    }

    /// An amber caution, else a red warning.
    pub fn is_caution(self) -> bool {
        matches!(
            self,
            Message::Terrain | Message::TooLowTerrain | Message::HullLow | Message::ShieldsLow
        )
    }

    /// About the ground: a flight display draws these in the middle of the attitude.
    pub fn is_terrain(self) -> bool {
        matches!(
            self,
            Message::PullUp | Message::Terrain | Message::TooLowTerrain
        )
    }

    /// The value it begins at, if the player can set one.
    pub fn threshold(self) -> Option<Threshold> {
        let percent = |default| Threshold {
            default,
            min: 1.0,
            max: 95.0,
            step: 1.0,
            unit: " %",
        };
        Some(match self {
            Message::HullLow | Message::ShieldsLow => percent(30.0),
            Message::HullCritical | Message::ShieldsCritical => percent(15.0),
            Message::Terrain => Threshold {
                default: TERRAIN_M,
                min: 100.0,
                max: TERRAIN_M,
                step: 100.0,
                unit: " m",
            },
            Message::TooLowTerrain => Threshold {
                default: TOO_LOW_M,
                min: 10.0,
                max: 500.0,
                step: 5.0,
                unit: " m",
            },
            Message::PullUp | Message::Missile | Message::Proximity => return None,
        })
    }

    fn rank(self) -> usize {
        Self::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }

    pub fn more_urgent(self, than: Message) -> bool {
        self.rank() < than.rank()
    }

    /// The milder message of the same thing: out of place while this one is shown.
    pub fn milder(self) -> Option<Message> {
        match self {
            Message::HullCritical => Some(Message::HullLow),
            Message::ShieldsCritical => Some(Message::ShieldsLow),
            _ => None,
        }
    }
}

/// What the player can set for a message to begin at, in `unit`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threshold {
    pub default: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub unit: &'static str,
}

/// The player's switches of one message.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Switches {
    pub show: bool,
    /// Spoken, when shown and the voice is on.
    pub voice: bool,
    /// Where it begins, when not at the default: % left of the hull or shields, metres above
    /// the ground.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f32>,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            show: true,
            voice: true,
            threshold: None,
        }
    }
}

/// By [`Message::id`]; one without an entry is on.
pub type MessageChoice = BTreeMap<String, Switches>;

/// The ship's computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    #[default]
    Female,
    Male,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct MessageSettings {
    /// Say them aloud on this computer.
    pub sound: bool,
    pub voice: Voice,
    /// The switches by message (`pull_up`, `hull_low`...); one not listed is on.
    pub list: MessageChoice,
}

impl MessageSettings {
    pub fn switches(&self, m: Message) -> Switches {
        self.list.get(m.id()).copied().unwrap_or_default()
    }

    /// Where a message begins, in the unit of its threshold; 0 when it has none.
    pub fn threshold(&self, m: Message) -> f32 {
        m.threshold().map_or(0.0, |t| {
            let own = self.switches(m).threshold.filter(|v| v.is_finite());
            own.unwrap_or(t.default).clamp(t.min, t.max)
        })
    }
}

/// A message in force.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ActiveMessage {
    pub message: Message,
    /// As displays write it: `PULL UP`.
    pub label: String,
    /// An amber caution, else a red warning.
    pub caution: bool,
    pub flashing: bool,
    /// The player wants it said (where a voice is on).
    pub spoken: bool,
}

impl ActiveMessage {
    pub fn new(message: Message, flashing: bool, spoken: bool) -> Self {
        Self {
            message,
            label: message.label().into(),
            caution: message.is_caution(),
            flashing,
            spoken,
        }
    }
}

/// `/vehicle/messages`: only what the player wants to see.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Messages {
    /// The most urgent first.
    pub active: Vec<ActiveMessage>,
    /// The one the player tries out in the settings, for a few seconds.
    pub test: Option<Message>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_is_listed_once_by_its_json_name() {
        let mut listed = Message::LISTED.map(Message::id);
        let mut all = Message::ALL.map(Message::id);
        listed.sort_unstable();
        all.sort_unstable();
        assert_eq!(listed, all);
        assert!(all.windows(2).all(|w| w[0] != w[1]));
        for m in Message::ALL {
            assert_eq!(serde_json::to_value(m).unwrap(), m.id());
        }
    }

    #[test]
    fn thresholds() {
        let mut s = MessageSettings::default();
        assert_eq!(s.threshold(Message::HullLow), 30.0);
        assert_eq!(s.threshold(Message::Missile), 0.0);
        let mut set = |m: Message, v| {
            let own = Switches {
                threshold: Some(v),
                ..Default::default()
            };
            s.list.insert(m.id().into(), own);
        };
        set(Message::HullLow, 40.0);
        // Typed into the file by hand.
        set(Message::TooLowTerrain, -5.0);
        set(Message::Terrain, f32::NAN);
        assert_eq!(s.threshold(Message::HullLow), 40.0);
        assert_eq!(s.threshold(Message::TooLowTerrain), 10.0);
        assert_eq!(s.threshold(Message::Terrain), TERRAIN_M);
    }
}
