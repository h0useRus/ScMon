//! `/vehicle/*` (and `/ship`, the same while the vehicle is a spaceship).

use serde::{Deserialize, Serialize};

use crate::Place;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum VehicleKind {
    #[default]
    Unknown,
    Spaceship,
    Ground,
    Gravlev,
    Boat,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Vehicle {
    pub name: String,
    pub class_name: String,
    pub manufacturer: String,
    pub kind: VehicleKind,
    pub health_ratio: Option<f32>,
    pub is_landed: Option<bool>,
}

/// What SC Monitor knows of a vehicle's model (not from the game).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct VehicleModel {
    /// For `/vehicle/model/images/{id}/{view}`.
    pub id: String,
    /// `Expedition`; several are parted by ` / `.
    pub role: Option<String>,
    pub career: Option<String>,
    /// Size class.
    pub size: Option<u8>,
    pub crew: Option<u8>,
    /// Only the dimensions that agree with the model's shape.
    pub length_m: Option<f32>,
    pub width_m: Option<f32>,
    pub height_m: Option<f32>,
    pub images: ModelImages,
}

/// The views there are of a model, each with the tag of its image: another tag, another image.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ModelImages {
    pub top: Option<String>,
    pub side: Option<String>,
    pub front: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Flight {
    pub speed_mps: f32,
    /// `null` when the game has no altitude (far from a surface, landed).
    pub altitude_m: Option<f32>,
    pub radar_altitude_m: Option<f32>,
    pub vertical_speed_mps: f32,
    pub heading_deg: f32,
    pub g_load: Option<f32>,
    pub g_load_max: Option<f32>,
    pub atmospheric_density: f32,
    /// The pilot's stick, read by SC Monitor (not from the game): only with the `game.joystick`
    /// setting, and only where the game sends no rotation (in space).
    #[serde(default)]
    pub controls: Option<Controls>,
}

/// How far the pilot's stick is pushed, -1..1 each. The game sends no pitch, roll or turn rate:
/// this is what the pilot asks for, not what the ship does.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Controls {
    /// Positive: nose up.
    pub pitch: f32,
    /// Positive: to the right.
    pub roll: f32,
    /// Positive: nose to the right.
    pub yaw: f32,
}

/// One IFCS assist: whether the ship has it and whether it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Assist {
    pub enabled: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Assists {
    pub coupled: Option<Assist>,
    pub esp: Option<Assist>,
    pub gravity_compensation: Option<Assist>,
    pub g_safe: Option<Assist>,
    pub cruise: Option<Assist>,
    pub speed_limiter: Option<Assist>,
    pub proximity_assist: Option<Assist>,
    pub proximity_assist_landing: Option<Assist>,
    pub stability: Option<Assist>,
    pub core: Option<Assist>,
    pub wind_compensation: Option<Assist>,
    pub command_behaviour: Option<Assist>,
    pub spacebrake_enables_boost: bool,
    pub g_safe_disabled_by_boost: bool,
}

/// Desired assist states; only the fields given are changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AssistsPatch {
    pub coupled: Option<bool>,
    pub esp: Option<bool>,
    pub g_safe: Option<bool>,
    pub proximity_assist: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Boost {
    pub engaged: bool,
    pub output_ratio: f32,
    pub reserves_ratio: f32,
    pub critical: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Fuel {
    pub hydrogen_ratio: f32,
    pub quantum_ratio: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Deployment {
    #[default]
    Unknown,
    Retracted,
    Deploying,
    Deployed,
    Retracting,
}

impl Deployment {
    /// Deployed or on its way there.
    pub fn is_out(self) -> Option<bool> {
        match self {
            Deployment::Deployed | Deployment::Deploying => Some(true),
            Deployment::Retracted | Deployment::Retracting => Some(false),
            Deployment::Unknown => None,
        }
    }
}

/// Absent fields: the vehicle has no such part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LandingGear {
    pub gear: Option<Deployment>,
    pub vtol: Option<Deployment>,
    pub transformation: Option<Deployment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LandingGearPatch {
    /// `true`: deploy, `false`: retract.
    pub gear: Option<bool>,
    pub vtol: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Lights {
    pub on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LightsPatch {
    pub on: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Power {
    pub powerplants: bool,
    pub engines: bool,
    pub weapons: bool,
    pub coolers: bool,
    pub life_support: bool,
    pub gravity_generators: bool,
    pub sensors: bool,
    pub shield_generators: bool,
    pub shield_emitters: bool,
    /// Pips per system, as the game's power screen; `null` while the game does not report them
    /// (no build sends them yet: the telemetry has only on/off per system).
    pub pips: Option<PowerPips>,
}

/// Power pips of one system: given to it, and the most it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Pips {
    pub used: u32,
    pub capacity: u32,
}

/// Pips of the systems on the game's power screen; `null` for a system the ship lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PowerPips {
    pub weapons: Option<Pips>,
    pub thrusters: Option<Pips>,
    pub shields: Option<Pips>,
    pub quantum_drive: Option<Pips>,
    pub radar: Option<Pips>,
    pub life_support: Option<Pips>,
    pub coolers: Option<Pips>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PowerPatch {
    pub powerplants: Option<bool>,
    pub engines: Option<bool>,
    pub weapons: Option<bool>,
    pub shield_generators: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Shields {
    pub level_ratio: f32,
    /// Per face, 0..1; the game does not name them (4 faces seen: front, rear, left, right
    /// is the usual guess, unconfirmed).
    pub faces: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Doors {
    pub open: Option<bool>,
    pub locked: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DoorsPatch {
    pub open: Option<bool>,
    pub locked: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MasterModeKind {
    #[default]
    Unknown,
    Nav,
    Scm,
    Stealth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MasterMode {
    pub mode: MasterModeKind,
    pub spooled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MasterModePatch {
    pub mode: MasterModeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum QuantumState {
    #[default]
    Unknown,
    Off,
    Idle,
    Aligning,
    Traveling,
    Cooldown,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Quantum {
    pub state: QuantumState,
    pub spool_ratio: f32,
    pub calibration_ratio: f32,
    /// Where the jump goes; null without a target, or without its name.
    pub destination: Option<Place>,
    /// A target is chosen, also one whose name is not known (then only the game's log tells).
    #[serde(default)]
    pub target_selected: bool,
    pub eta_s: Option<f32>,
    pub distance_m: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum WarningLevel {
    #[default]
    Unknown,
    Nominal,
    Off,
    Minor,
    MinorFlashing,
    Major,
    MajorFlashing,
}

impl WarningLevel {
    pub fn is_major(self) -> bool {
        matches!(self, Self::Major | Self::MajorFlashing)
    }
    pub fn is_minor(self) -> bool {
        matches!(self, Self::Minor | Self::MinorFlashing)
    }
    pub fn is_flashing(self) -> bool {
        matches!(self, Self::MinorFlashing | Self::MajorFlashing)
    }
}

/// Cockpit annunciators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Warnings {
    pub pwr: WarningLevel,
    pub wpn: WarningLevel,
    pub thr: WarningLevel,
    pub shld: WarningLevel,
    pub cool: WarningLevel,
    pub qdrv: WarningLevel,
    pub radr: WarningLevel,
    pub prox: WarningLevel,
    pub hit: WarningLevel,
    pub misl: WarningLevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Hud {
    pub advanced_scm: bool,
    pub advanced_nav: bool,
    pub labels: bool,
    pub course_prediction: bool,
    pub night_vision: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HudPatch {
    pub night_vision: Option<bool>,
    /// Advanced HUD of the current master mode.
    pub advanced: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Turret {
    pub light_amplification: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AxisFeedback {
    pub resistance: f32,
    pub damping: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FeedbackAxes {
    pub x: AxisFeedback,
    pub y: AxisFeedback,
    pub z: AxisFeedback,
}

/// Force feedback the game asks for.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Haptics {
    pub angular: FeedbackAxes,
    pub linear: FeedbackAxes,
    pub gunfire: f32,
    pub stick_shaker: f32,
}

/// `/navigation/heading-marker`: a heading to fly, set by the player or another app; dashboards
/// show it on their heading scale (SC Co-Pilot: a purple diamond). SC Monitor keeps it until it is
/// cleared or SC Monitor stops; the game does not know it. The telemetry has no position, so it is a
/// heading, not a point.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HeadingMarker {
    /// Heading on the game's compass, degrees (taken modulo 360).
    pub heading_deg: f32,
    /// Shown next to the marker, at most 40 characters.
    #[serde(default)]
    pub label: Option<String>,
}

impl HeadingMarker {
    /// The heading within 0..360 and a trimmed, shortened label; `None` without a finite heading.
    pub fn normalized(mut self) -> Option<Self> {
        if !self.heading_deg.is_finite() {
            return None;
        }
        self.heading_deg = self.heading_deg.rem_euclid(360.0);
        self.label = self
            .label
            .map(|l| l.trim().chars().take(40).collect::<String>())
            .filter(|l| !l.is_empty());
        Some(self)
    }
}
