//! Finding ScMon on the local network (ScCoPilot on a phone or tablet): a UDP datagram with
//! [`DISCOVERY_ASK`] to [`DISCOVERY_PORT`] is answered with a [`Hello`] as JSON, only while the
//! player allows access from the local network. It says where the API is and nothing about the
//! game or the player; the API itself still wants an access token.

use serde::{Deserialize, Serialize};

/// Always this UDP port, also when the player moved the API to another one.
pub const DISCOVERY_PORT: u16 = 8740;

pub const DISCOVERY_ASK: &[u8] = b"scmon.discover/1";

/// SC Monitor's answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    /// Always `scmon`.
    pub app: String,
    /// The computer's name.
    pub name: String,
    /// The API's TCP port.
    pub port: u16,
    pub version: String,
}

impl Hello {
    pub fn new(name: String, port: u16, version: &str) -> Self {
        Self {
            app: "scmon".into(),
            name,
            port,
            version: version.into(),
        }
    }

    /// An answer as received; `None` when it is something else.
    pub fn parse(data: &[u8]) -> Option<Self> {
        serde_json::from_slice::<Self>(data)
            .ok()
            .filter(|h| h.app == "scmon" && h.port != 0)
    }
}
