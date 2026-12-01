//! The wrapper every resource GET answers with.

use serde::{Deserialize, Serialize};

/// Freshness and capabilities of a resource.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Meta {
    /// The game currently has this entity (the player is in a vehicle, telemetry flows...).
    /// `false` comes with `data: null` and HTTP 200, so scripts need no error handling.
    pub available: bool,
    /// The section that feeds it was not updated for more than 3 s.
    pub stale: bool,
    /// Milliseconds since the game last sent it.
    pub age_ms: Option<u64>,
    /// When the game last sent it (Unix ms, local clock).
    pub updated_at_ms: Option<i64>,
    /// The running game client accepts changes to it (5.x with actions enabled).
    pub writable: bool,
}

/// `{ data, meta }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Envelope<T> {
    pub data: Option<T>,
    pub meta: Meta,
}

impl<T> Envelope<T> {
    pub fn unavailable(writable: bool) -> Self {
        Self {
            data: None,
            meta: Meta {
                writable,
                ..Meta::default()
            },
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> Option<U>) -> Envelope<U> {
        let data = self.data.and_then(f);
        let mut meta = self.meta;
        meta.available = meta.available && data.is_some();
        Envelope { data, meta }
    }
}

impl<T> Default for Envelope<T> {
    fn default() -> Self {
        Self::unavailable(false)
    }
}

/// Error body of every non-2xx answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApiError {
    /// Machine-readable code: `actions_unsupported`, `not_found`, `bad_request`,
    /// `confirm_required`, `rate_limited`, `game_unavailable`, `forbidden`.
    pub error: String,
    pub message: String,
}
