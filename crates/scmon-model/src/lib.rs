//! Resource model of the ScMon REST API, shared by the gateway (ScMon) and the dashboard
//! (ScCoPilot).
//!
//! The API is built around game entities (player, wallet, vehicle, weapons, session), not
//! around the game's protobuf sections. Units are part of field names (`speed_mps`,
//! `altitude_m`), fractions are `*_ratio` in 0..1, enums are short lowercase strings, and
//! "no value" is `null`.

pub mod access;
pub mod actions;
pub mod config;
pub mod dashboards;
pub mod dates;
pub mod discovery;
pub mod envelope;
pub mod events;
pub mod messages;
pub mod overlay;
pub mod player;
pub mod resources;
#[cfg(feature = "xml")]
pub mod screen_xml;
pub mod screens;
pub mod session;
pub mod shards;
pub mod states;
pub mod system;
pub mod units;
pub mod vehicle;
pub mod weapons;

pub use access::*;
pub use actions::*;
pub use config::*;
pub use dashboards::*;
pub use dates::*;
pub use discovery::*;
pub use envelope::*;
pub use events::*;
pub use messages::*;
pub use overlay::*;
pub use player::*;
pub use resources::*;
pub use screens::*;
pub use session::*;
pub use shards::*;
pub use states::*;
pub use system::*;
pub use units::*;
pub use vehicle::*;
pub use weapons::*;

/// `{current, max, ratio}` of a game gauge; `ratio` is `current / max` when `max > 0`.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Gauge {
    pub current: f32,
    pub max: f32,
    pub ratio: Option<f32>,
}

impl Gauge {
    pub fn new(current: f32, max: f32) -> Self {
        let ratio = (max > 0.0).then(|| (current / max).clamp(0.0, 1.0));
        Self {
            current,
            max,
            ratio,
        }
    }
}

/// A named place (location hierarchy, quantum destination, jurisdiction).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Place {
    pub id: String,
    pub name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_ratio() {
        assert_eq!(Gauge::new(50.0, 100.0).ratio, Some(0.5));
        assert_eq!(Gauge::new(5.0, 0.0).ratio, None);
        assert_eq!(Gauge::new(150.0, 100.0).ratio, Some(1.0));
    }
}
