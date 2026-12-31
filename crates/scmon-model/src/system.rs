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
