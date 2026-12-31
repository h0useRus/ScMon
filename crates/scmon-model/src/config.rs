//! ScMon's settings: the settings file (`settings.toml`) and `/system/config`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Settings {
    pub game: GameSettings,
    pub api: ApiSettings,
    pub forwarding: ForwardingSettings,
    pub osc: OscSettings,
    pub general: GeneralSettings,
    /// The messages (missile, terrain, hull...): shown, spoken, where they begin.
    pub messages: crate::MessageSettings,
    /// The overlay on top of the game.
    pub overlay: crate::OverlaySettings,
    /// Access tokens and what programs on this computer get without one.
    pub access: crate::AccessSettings,
}

/// Which game client SC Monitor follows.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ChannelChoice {
    /// The running one.
    #[default]
    Auto,
    Live,
    Ptu,
    Eptu,
    TechPreview,
}

impl ChannelChoice {
    /// Whether a client from install folder `channel` (LIVE, PTU...) is followed.
    pub fn accepts(&self, channel: Option<&str>) -> bool {
        let want = match self {
            ChannelChoice::Auto => return true,
            ChannelChoice::Live => "LIVE",
            ChannelChoice::Ptu => "PTU",
            ChannelChoice::Eptu => "EPTU",
            ChannelChoice::TechPreview => "TECH-PREVIEW",
        };
        channel.is_some_and(|c| c.eq_ignore_ascii_case(want))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct GameSettings {
    pub channel: ChannelChoice,
    /// Read the gRPC port from Game.log (`Local services server is running on ...`).
    pub port_from_log: bool,
    /// Ports tried when Game.log does not name one, in order.
    pub ports: Vec<u16>,
    /// Treat the game as running even without its process (development with the mock).
    pub assume_running: bool,
    /// Add the joystick (Joystick Gobloon's vJoy output or the stick itself) to the flight data
    /// where the game sends no rotation: in space (`vehicle/flight` `controls`).
    pub joystick: bool,
    /// The game's telemetry passphrase (5.0+: Options > Comms, FOIP, VR & Head Tracking >
    /// Game Telemetry Passphrase), sent as `authorization: Bearer <passphrase>` on every call.
    /// Empty: `server.game.telemetry.passphrase` from the channel's user.cfg, if set there.
    pub passphrase: String,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            channel: ChannelChoice::Auto,
            port_from_log: true,
            ports: vec![2942, 29420],
            assume_running: false,
            joystick: false,
            passphrase: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ApiSettings {
    pub port: u16,
    /// Listen on every network interface (tablets, phones); their requests need an access
    /// token (or `token`).
    pub allow_lan: bool,
    /// A fixed Bearer token with every right, for requests that do not come from this
    /// computer (before access tokens; still accepted).
    pub token: String,
    /// Upper limit for `rate_hz` of streams.
    pub max_rate_hz: f32,
}

impl Default for ApiSettings {
    fn default() -> Self {
        Self {
            port: 8740,
            allow_lan: false,
            token: String::new(),
            max_rate_hz: 20.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ForwardMode {
    /// JSON batches by HTTP POST every `interval_ms`.
    #[default]
    HttpPost,
    /// One WebSocket connection, a frame every `interval_ms`.
    WebSocket,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ForwardingSettings {
    pub enabled: bool,
    /// `https://...` for POST, `wss://...` for WebSocket.
    pub url: String,
    pub mode: ForwardMode,
    pub interval_ms: u64,
    /// Sent as `Authorization: Bearer <token>` when set.
    pub token: String,
    /// More headers, `Name: value` per entry.
    pub headers: Vec<String>,
    /// Resources to send (see `RESOURCES`); empty: all.
    pub resources: Vec<String>,
    /// Send only while telemetry flows.
    pub only_when_connected: bool,
}

impl Default for ForwardingSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            mode: ForwardMode::HttpPost,
            interval_ms: 1000,
            token: String::new(),
            headers: Vec::new(),
            resources: Vec::new(),
            only_when_connected: true,
        }
    }
}

/// One value sent by OSC: `/scmon/<resource>/<field>` scaled to 0..1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OscMapping {
    /// `resource/field`, e.g. `vehicle/shields/level_ratio`, `vehicle/flight/speed_mps`.
    pub path: String,
    /// OSC address; empty: `/scmon/<path>`.
    pub address: String,
    /// Range mapped onto 0..1; `min == max`: send the raw value.
    pub min: f32,
    pub max: f32,
}

impl Default for OscMapping {
    fn default() -> Self {
        Self {
            path: String::new(),
            address: String::new(),
            min: 0.0,
            max: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OscSettings {
    pub enabled: bool,
    /// Where values go (JoystickGobloon's OSC input: 127.0.0.1:8000).
    pub target: String,
    pub rate_hz: f32,
    pub mappings: Vec<OscMapping>,
    /// UDP port for commands: `/scmon/action/<name> [hold_ms]`, `/scmon/set/<resource>/<field> 0|1`.
    pub listen_port: u16,
}

impl Default for OscSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            target: "127.0.0.1:8000".into(),
            rate_hz: 10.0,
            mappings: vec![
                OscMapping {
                    path: "vehicle/shields/level_ratio".into(),
                    ..OscMapping::default()
                },
                OscMapping {
                    path: "vehicle/fuel/hydrogen_ratio".into(),
                    ..OscMapping::default()
                },
                OscMapping {
                    path: "vehicle/flight/speed_mps".into(),
                    address: String::new(),
                    min: 0.0,
                    max: 1200.0,
                },
                OscMapping {
                    path: "vehicle/lights/on".into(),
                    ..OscMapping::default()
                },
            ],
            listen_port: 9010,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    All,
    #[default]
    Important,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct GeneralSettings {
    pub autostart: bool,
    /// Start SC Co-Pilot when the game's telemetry comes; it closes when that is gone.
    pub copilot_with_game: bool,
    pub log_level: LogLevel,
    /// UI language code (`ru`, `en`); empty: the system's.
    pub language: String,
    /// What the values are shown in, here and on every display.
    pub units: crate::Units,
    /// The settings window's page names beside the icons of its left rail.
    pub nav_labels: bool,
    /// The first start's passphrase question was answered (saved or put off).
    pub passphrase_asked: bool,
    /// Development options in the settings window (the game simulation switch). Not in the
    /// window itself: set by hand in the settings file, written there only while on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub developer: bool,
    /// Look for a new version on start and install it.
    pub check_updates: bool,
    /// Which builds update the apps.
    pub update_channel: UpdateChannel,
}

/// The builds an update brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    /// Final releases only.
    #[default]
    Release,
    /// Alpha builds (from `dev`) and final releases, whichever is newest.
    Alpha,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            autostart: false,
            copilot_with_game: false,
            log_level: LogLevel::Important,
            language: String::new(),
            units: crate::Units::Metric,
            nav_labels: true,
            passphrase_asked: false,
            developer: false,
            check_updates: true,
            update_channel: UpdateChannel::Release,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_settings_fill_defaults() {
        let s: Settings = serde_json::from_str(r#"{"api":{"port":9000}}"#).unwrap();
        assert_eq!(s.api.port, 9000);
        assert_eq!(s.game.ports, vec![2942, 29420]);
    }

    /// A settings file from before access tokens: programs on this computer keep every right.
    #[test]
    fn settings_from_before_tokens() {
        let old = r#"{"game":{"passphrase":"x"},"api":{"port":8740,"allow_lan":true,"token":"t"}}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(s.access.local, crate::LocalAccess::Full);
        assert!(s.access.tokens.is_empty() && !s.access.companion_off);
        assert_eq!(s.api.token, "t");
    }

    #[test]
    fn channel_choice() {
        assert!(ChannelChoice::Auto.accepts(None));
        assert!(ChannelChoice::Ptu.accepts(Some("ptu")));
        assert!(!ChannelChoice::Live.accepts(Some("PTU")));
    }
}
