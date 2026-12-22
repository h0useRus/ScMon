//! Game actions (5.x): the catalog and the results of changes.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GameAction {
    pub name: String,
    /// The game's category: `spaceship_general`, `player_emotes`...
    pub category: String,
    /// Accepts `hold_ms`.
    pub holdable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvokeRequest {
    /// Hold the action for this long (1..10000 ms; the game clamps to 10 s); only holdable actions.
    pub hold_ms: Option<u32>,
    /// Required for dangerous actions (eject, self destruct, power off...).
    #[serde(default)]
    pub confirm: bool,
}

/// What the game answered for one action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ActionStatus {
    #[default]
    Unspecified,
    Ok,
    UnknownAction,
    MapInactive,
    RateLimited,
    Failed,
    HoldNotAllowed,
    Filtered,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ActionOutcome {
    pub action: String,
    pub status: ActionStatus,
    pub message: String,
}

/// Answer to a PATCH/PUT/POST that changes the game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CommandResult {
    /// The body as understood.
    pub requested: serde_json::Value,
    /// Actions sent, in order; empty when the state already matched.
    pub sent: Vec<ActionOutcome>,
    /// Every action the game answered OK.
    pub ok: bool,
}
