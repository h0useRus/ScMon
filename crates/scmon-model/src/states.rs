//! What the player's game is doing right now, as names a screen's layout can be for
//! ([`crate::ScreenLayout::activate`]), and which screens are open (`/system/screens`). Only what
//! the telemetry says for sure.

use serde::{Deserialize, Serialize};

use crate::Travel;

/// The states by what they are about, in the order of a list to choose from. A layout of a name
/// that is not here never turns up by itself.
pub const GAME_STATES: [(&str, &[&str]); 7] = [
    (
        "place",
        &[
            "on_foot",
            "eva",
            "ship_pilot",
            "ship_gunner",
            "ship_crew",
            "vehicle_driver",
            "vehicle_gunner",
            "vehicle_crew",
        ],
    ),
    (
        "quantum",
        &["quantum_aligning", "quantum_traveling", "quantum_cooldown"],
    ),
    ("master_mode", &["mode_nav", "mode_scm", "mode_stealth"]),
    (
        "operator_mode",
        &[
            "operator_flight",
            "operator_combat",
            "operator_turret",
            "operator_missile",
            "operator_scanning",
            "operator_mining",
            "operator_salvage",
            "operator_refuel",
            "operator_quantum_navigation",
        ],
    ),
    (
        "vehicle",
        &[
            "engines_on",
            "engines_off",
            "gear_out",
            "landed",
            "vtol",
            "transformed",
            "missile",
            "hit",
            "radar_lock",
        ],
    ),
    ("player", &["dead", "armistice", "crime_stat", "contract"]),
    ("game", &["main_menu", "loading", "in_world", "menu_open"]),
];

/// Whether it is where the player is: of these there is one at a time (besides `eva`), and it has
/// settled already.
pub fn is_place_state(name: &str) -> bool {
    Travel::ALL.iter().any(|t| t.name() == name)
}

/// The states a layout can be for, those of one kind together.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct GameStateGroup {
    pub group: String,
    pub states: Vec<String>,
}

impl GameStateGroup {
    /// Those that this version knows.
    pub fn all() -> Vec<Self> {
        let group = |(group, states): (&str, &[&str])| Self {
            group: group.into(),
            states: states.iter().map(|s| s.to_string()).collect(),
        };
        GAME_STATES.map(group).into()
    }
}

/// A screen that is open.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OpenScreen {
    /// As in `/screens`.
    pub file: String,
    /// Of the file as it is now: with another one the screen is fetched again.
    pub revision: String,
    /// Which of its layouts is shown, from 0.
    pub layout: usize,
}

/// `/system/screens`: what the computer SC Monitor runs on shows now.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ScreensNow {
    /// The states that hold now.
    pub states: Vec<String>,
    /// The screens that are open, by name. Those of phones and tablets are not among them: such a
    /// device chooses the layout of its screen by `states`.
    pub open: Vec<OpenScreen>,
    /// Another one each time a screen's file comes, changes or goes.
    pub revision: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_is_a_state_and_no_name_comes_twice() {
        let all: Vec<&str> = GAME_STATES.iter().flat_map(|(_, s)| *s).copied().collect();
        for t in Travel::ALL {
            assert!(all.contains(&t.name()), "{t:?}");
        }
        let once: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(once.len(), all.len());
    }
}
