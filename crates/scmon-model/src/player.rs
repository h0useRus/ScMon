//! `/player/*`, `/wallet`, `/contracts/tracked`.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::{Gauge, Place};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Locomotion {
    #[default]
    Unknown,
    OnFoot,
    Eva,
    Seated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum CrewRole {
    #[default]
    None,
    Pilot,
    Gunner,
    Crew,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum OperatorMode {
    #[default]
    Unknown,
    Inactive,
    Flight,
    Combat,
    Turret,
    Missile,
    Scanning,
    Mining,
    QuantumNavigation,
    Refuel,
    Salvage,
}

/// Where the player is and what they do there: `on_foot` (EVA too), `ship_pilot`, `ship_gunner`,
/// `ship_crew`, `vehicle_driver`, `vehicle_gunner` or `vehicle_crew` (on wheels, gravlev or a boat).
/// Crew is everybody else in a seat: co-pilots, engineers, and passengers, whom the game gives no
/// role. An event of this name comes with each change. Later versions may send others: a dashboard
/// only compares the name with those its layout has.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(value_type = String))]
#[serde(from = "String")]
pub struct Travel(Cow<'static, str>);

impl Travel {
    pub const FOOT: Self = Self(Cow::Borrowed("on_foot"));
    pub const SHIP_PILOT: Self = Self(Cow::Borrowed("ship_pilot"));
    pub const SHIP_GUNNER: Self = Self(Cow::Borrowed("ship_gunner"));
    pub const SHIP_CREW: Self = Self(Cow::Borrowed("ship_crew"));
    pub const VEHICLE_DRIVER: Self = Self(Cow::Borrowed("vehicle_driver"));
    pub const VEHICLE_GUNNER: Self = Self(Cow::Borrowed("vehicle_gunner"));
    pub const VEHICLE_CREW: Self = Self(Cow::Borrowed("vehicle_crew"));
    /// Those that this version sends.
    pub const ALL: [Self; 7] = [
        Self::FOOT,
        Self::SHIP_PILOT,
        Self::SHIP_GUNNER,
        Self::SHIP_CREW,
        Self::VEHICLE_DRIVER,
        Self::VEHICLE_GUNNER,
        Self::VEHICLE_CREW,
    ];
    /// Those who control the ship or vehicle or its guns: one screen in the first layouts.
    pub const AT_CONTROLS: [Self; 4] = [
        Self::SHIP_PILOT,
        Self::SHIP_GUNNER,
        Self::VEHICLE_DRIVER,
        Self::VEHICLE_GUNNER,
    ];
    /// The others: the other one.
    pub const FREE: [Self; 3] = [Self::FOOT, Self::SHIP_CREW, Self::VEHICLE_CREW];

    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        // As the first alphas with it called them.
        match name.as_str() {
            "foot" => Self::FOOT,
            "ship" => Self::SHIP_PILOT,
            "ground" => Self::VEHICLE_DRIVER,
            _ => Self(Cow::Owned(name)),
        }
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

impl From<String> for Travel {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Player {
    pub name: Option<String>,
    pub locomotion: Locomotion,
    /// Null while the game does not say (menus, loading, a seat of no known vehicle).
    pub travel: Option<Travel>,
    pub crew_role: CrewRole,
    pub seat: Option<String>,
    pub operator_mode: Option<OperatorMode>,
    pub crime_stat: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Vitals {
    pub health: Option<Gauge>,
    pub oxygen: Option<Gauge>,
    pub hunger: Option<Gauge>,
    pub thirst: Option<Gauge>,
    pub body_temperature_c: Option<Gauge>,
    pub heart_rate_bpm: f32,
    pub gravity_g: f32,
    /// Around the player, in atmospheres (1.0 = sea level on Earth).
    pub pressure: f32,
    pub intoxication_level: i32,
    /// Injuries by body part, from the game's log (the telemetry has only the whole-body
    /// `health`); null while it is not known whether or where the player is hurt.
    pub injuries: Option<BodyParts>,
}

/// Injury of one body part, as the game's medical system: minor is tier 3, moderate tier 2,
/// severe tier 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Injury {
    #[default]
    None,
    Minor,
    Moderate,
    Severe,
}

/// One value per body part. Left and right are the character's own sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BodyParts {
    pub head: Injury,
    pub torso: Injury,
    pub left_arm: Injury,
    pub right_arm: Injury,
    pub left_leg: Injury,
    pub right_leg: Injury,
}

/// A body part, for iterating [`BodyParts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyPart {
    Head,
    Torso,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

impl BodyPart {
    pub const ALL: [BodyPart; 6] = [
        BodyPart::Head,
        BodyPart::Torso,
        BodyPart::LeftArm,
        BodyPart::RightArm,
        BodyPart::LeftLeg,
        BodyPart::RightLeg,
    ];

    /// The short lowercase name, as the field names of [`BodyParts`].
    pub fn key(self) -> &'static str {
        match self {
            BodyPart::Head => "head",
            BodyPart::Torso => "torso",
            BodyPart::LeftArm => "left_arm",
            BodyPart::RightArm => "right_arm",
            BodyPart::LeftLeg => "left_leg",
            BodyPart::RightLeg => "right_leg",
        }
    }
}

impl BodyParts {
    pub fn get(&self, part: BodyPart) -> Injury {
        match part {
            BodyPart::Head => self.head,
            BodyPart::Torso => self.torso,
            BodyPart::LeftArm => self.left_arm,
            BodyPart::RightArm => self.right_arm,
            BodyPart::LeftLeg => self.left_leg,
            BodyPart::RightLeg => self.right_leg,
        }
    }

    pub fn set(&mut self, part: BodyPart, injury: Injury) {
        *match part {
            BodyPart::Head => &mut self.head,
            BodyPart::Torso => &mut self.torso,
            BodyPart::LeftArm => &mut self.left_arm,
            BodyPart::RightArm => &mut self.right_arm,
            BodyPart::LeftLeg => &mut self.left_leg,
            BodyPart::RightLeg => &mut self.right_leg,
        } = injury;
    }

    /// The worst injury of all parts.
    pub fn worst(&self) -> Injury {
        BodyPart::ALL
            .iter()
            .map(|p| self.get(*p))
            .max()
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Environment {
    pub external_temperature_c: f32,
    pub radiation_rate: f32,
    pub breathable: bool,
    /// What the air is like; none from a ScMon that does not say.
    #[serde(default)]
    pub air: Option<Air>,
}

/// The air around the player, as far as the game tells: no figures of what is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Air {
    Breathable,
    /// There is some, but not to breathe.
    Unbreathable,
    /// Next to none.
    Vacuum,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Location {
    /// From the widest (system) to the narrowest place.
    pub hierarchy: Vec<Place>,
    pub jurisdiction: Option<Place>,
    pub armistice_zone: bool,
    /// Whether crimes are seen here, from the game's log; null while it did not say.
    #[serde(default)]
    pub monitored_space: Option<MonitoredSpace>,
}

/// Monitored space: where a comm array reports crimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MonitoredSpace {
    Monitored,
    /// It would be, but its comm array is off.
    Down,
    Unmonitored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Wallet {
    pub balance_auec: i64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Contract {
    pub id: String,
    pub title: String,
    pub giver: String,
    pub objective: Option<String>,
    pub objectives_completed: u32,
    pub objectives_total: u32,
    pub progress_ratio: Option<f32>,
    pub ends_at_unix_ms: Option<i64>,
    /// Seconds until it ends, by the clock of the game's computer; 0 once over, none without
    /// an end. It counts down, so a stream with `changes_only` sends the contract every
    /// second: compare `revision` to see whether the contract itself changed.
    #[serde(default)]
    pub seconds_left: Option<u64>,
    /// Bumped by the game whenever the contract changes.
    pub revision: u32,
}
