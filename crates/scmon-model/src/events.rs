//! `/events`: what the game reports plus what ScMon derives from the telemetry.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    // Sent by the game.
    ActorSpawn,
    ActorDead,
    ActorEnterSeat,
    ActorLeaveSeat,
    ActorRespawn,
    ActorDowned,
    // Derived by ScMon.
    /// Health dropped to zero (the game does not always send `actor_dead`).
    Death,
    VehicleChanged,
    VehicleLeft,
    /// The player's own vehicle, or the one they were in (from the game's log).
    VehicleDestroyed,
    QuantumStarted,
    QuantumArrived,
    /// Dropped out of quantum travel short of the destination (interdiction, obstruction).
    QuantumInterrupted,
    ContractChanged,
    ObjectiveChanged,
    MasterModeChanged,
    TelemetryConnected,
    TelemetryLost,
    /// Where the player is now, as `travel` in the player's data.
    OnFoot,
    ShipPilot,
    ShipGunner,
    ShipCrew,
    VehicleDriver,
    VehicleGunner,
    VehicleCrew,
}

impl EventKind {
    /// Whether it only says where the player is.
    pub fn is_place(self) -> bool {
        matches!(
            self,
            Self::OnFoot
                | Self::ShipPilot
                | Self::ShipGunner
                | Self::VehicleDriver
                | Self::VehicleGunner
                | Self::ShipCrew
                | Self::VehicleCrew
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum EventSource {
    Game,
    Derived,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GameEvent {
    /// Grows by one per event since SC Monitor started.
    pub seq: u64,
    pub at_unix_ms: i64,
    pub kind: EventKind,
    pub source: EventSource,
    /// Human-readable detail (vehicle name, destination, objective).
    pub detail: Option<String>,
}
