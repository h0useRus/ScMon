//! `/system/*`: the gateway itself and the detected game client.

use serde::{Deserialize, Serialize};

/// The tray icon's four states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum LinkStatus {
    /// The game is not running.
    #[default]
    Gray,
    /// The game runs, no telemetry (loading, character not spawned, telemetry off).
    Blue,
    /// Telemetry frames arrive.
    Green,
    /// Something is wrong; see `reason`.
    Red,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SystemStatus {
    pub status: LinkStatus,
    /// Why the status is what it is (always set for red).
    pub reason: Option<String>,
    /// A game runs, of whatever channel.
    pub game_running: bool,
    pub telemetry_connected: bool,
    /// Telemetry frames per second over the last seconds.
    pub frame_rate_hz: f32,
    pub frames_total: u64,
    pub uptime_s: u64,
    /// SC Monitor version.
    pub version: String,
    /// The units the player wants to read, for displays to convert to; the API's values stay
    /// metric.
    #[serde(default)]
    pub units: crate::Units,
}

/// How high a load or a temperature is, for a display to color: green, yellow, orange, red.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum UsageLevel {
    Normal,
    /// From 70 (percent, or °C).
    Elevated,
    /// From 80.
    High,
    /// From 90.
    Critical,
}

/// `/system/usage`: what the computer SC Monitor runs on uses, and the game of it. Loads are of the
/// whole: 1 is every core busy.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct SystemUsage {
    /// That computer's clock.
    pub time_unix_ms: i64,
    /// Since the system started.
    pub uptime_s: Option<u64>,
    pub cpu_ratio: Option<f32>,
    pub cpu_level: Option<UsageLevel>,
    pub memory_used_mb: Option<u32>,
    pub memory_total_mb: Option<u32>,
    pub memory_level: Option<UsageLevel>,
    pub gpu: GpuUsage,
    /// `null` while no game runs.
    pub game: Option<GameUsage>,
}

/// The graphics card the game runs on, else the busiest, with everything that uses it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct GpuUsage {
    pub load_ratio: Option<f32>,
    pub memory_used_mb: Option<u32>,
    pub memory_total_mb: Option<u32>,
    pub temperature_c: Option<f32>,
    pub temperature_level: Option<UsageLevel>,
    /// Of what the card may draw.
    pub power_ratio: Option<f32>,
    pub fan_rpm: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct GameUsage {
    pub cpu_ratio: Option<f32>,
    pub cpu_level: Option<UsageLevel>,
    /// The memory it holds in RAM.
    pub memory_mb: u32,
    /// By its share of all the memory.
    pub memory_level: Option<UsageLevel>,
    /// Windows only.
    pub gpu_ratio: Option<f32>,
    /// Since the game started.
    pub running_s: u64,
}

/// Which game builds can do what.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Capabilities {
    /// The telemetry stream works.
    pub telemetry: bool,
    /// Game actions can be triggered (5.x). `None` until probed.
    pub actions: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ClientInfo {
    pub running: bool,
    pub pid: Option<u32>,
    pub exe_path: Option<String>,
    /// LIVE, PTU, EPTU, TECH-PREVIEW, HOTFIX... (the install folder's name).
    pub channel: Option<String>,
    /// Which client SC Monitor is set to follow.
    pub follows: Option<crate::ChannelChoice>,
    /// A game runs in this channel, but SC Monitor is set to follow another one.
    pub other_channel: Option<String>,
    /// Game version from Game.log (`5.0.205`...).
    pub version: Option<String>,
    /// Build / changelist from Game.log.
    pub build: Option<String>,
    /// gRPC port of the game's local telemetry service.
    pub grpc_port: Option<u16>,
    /// Game.log says telemetry is enabled (`server.game.telemetry.enabled=true`).
    pub telemetry_enabled: Option<bool>,
    pub capabilities: Capabilities,
    /// How to fix a missing telemetry link, for the user.
    pub hint: Option<String>,
}

/// Forwarding and OSC counters.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ForwardingStatus {
    pub enabled: bool,
    pub connected: bool,
    pub sent: u64,
    pub failed: u64,
    pub last_error: Option<String>,
    pub osc_enabled: bool,
    pub osc_sent: u64,
    pub osc_received: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ForwardingPatch {
    pub enabled: Option<bool>,
    pub osc_enabled: Option<bool>,
}
