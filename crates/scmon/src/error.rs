//! Failures of API operations, with their HTTP status and machine-readable code.

use scmon_model::ApiError;

#[derive(Debug, Clone, PartialEq)]
pub struct Fail {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl Fail {
    pub fn new(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, "bad_request", message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(404, "not_found", message)
    }
    pub fn unsupported() -> Self {
        Self::new(
            501,
            "actions_unsupported",
            "the running game client does not accept actions (turn on Game Telemetry Actions \
             in the game's options, or add server.game.telemetry.trigger.actions.enabled=1 to \
             user.cfg)",
        )
    }
    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::new(503, "game_unavailable", message)
    }
    /// The token (or this computer's access without one) lacks `scope`.
    pub fn insufficient(scope: &str) -> Self {
        Self::new(
            403,
            "insufficient_scope",
            format!("this needs the access scope {scope}"),
        )
    }
    pub fn body(&self) -> ApiError {
        ApiError {
            error: self.code.to_string(),
            message: self.message.clone(),
        }
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
