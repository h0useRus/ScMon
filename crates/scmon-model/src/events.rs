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
    QuantumStarted,
    QuantumArrived,
    /// Dropped out of quantum travel short of the destination (interdiction, obstruction).
    QuantumInterrupted,
    ContractChanged,
    ObjectiveChanged,
    MasterModeChanged,
    TelemetryConnected,
    TelemetryLost,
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
