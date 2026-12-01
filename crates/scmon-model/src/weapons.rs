//! `/vehicle/weapons`, `/vehicle/countermeasures`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Weapon {
    pub name: String,
    pub powered: bool,
    pub ready: bool,
    pub in_preset: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WeaponSettings {
    pub gimbals_locked: bool,
    pub staggered_fire: bool,
    pub precision_lines: bool,
    pub magnified_ui: bool,
    pub fallback_convergence_distance: bool,
    pub lag_pips: bool,
    pub single_pips: bool,
    pub fading_pips: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Weapons {
    pub preset_index: u32,
    pub preset_name: String,
    pub weapons: Vec<Weapon>,
    pub settings: WeaponSettings,
}

/// Counts per type; `null`: the vehicle carries none of that type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Countermeasures {
    pub decoy: Option<u32>,
    pub noise: Option<u32>,
}
