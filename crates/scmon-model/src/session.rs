//! `/session/*`: the game session, performance and network.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum GameState {
    #[default]
    Unknown,
    FrontEnd,
    Loading,
    InGame,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Session {
    pub state: GameState,
    pub menu_open: bool,
    /// As the game calls it, e.g. `SC_Default`.
    pub game_mode: Option<String>,
    /// In words, e.g. `Persistent Universe`.
    pub game_mode_name: Option<String>,
    pub universe_time_unix_ms: Option<i64>,
    pub shard_id: Option<String>,
    pub shard_name: Option<String>,
    /// Game clock of the last frame (Unix ms).
    pub game_time_unix_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Performance {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub main_thread_ms: f32,
    pub render_thread_ms: f32,
    pub gpu_ms: Option<f32>,
    pub vram_used_mb: Option<u32>,
    pub vram_budget_mb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Network {
    pub ping_ms: Option<f32>,
    pub packet_loss_ratio: Option<f32>,
    pub bits_per_second_in: Option<u32>,
    pub bits_per_second_out: Option<u32>,
    pub server_fps: Option<f32>,
    pub server_min_frame_time_ms: Option<f32>,
    pub server_max_frame_time_ms: Option<f32>,
    pub server_hitch_count: Option<u32>,
}
