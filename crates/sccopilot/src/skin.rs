//! Which skin (sc-ui's skin.rs) the dashboard wears: the one of the manufacturer of the vehicle
//! the player sits in, or the one forced in the settings. On foot, in EVA and for an unknown
//! manufacturer the default.

pub use sc_ui::makers::{alien, of_vehicle};
pub use sc_ui::switcher::{AUTO, Seat, Switcher};
use scmon_client::Live;
use scmon_model::{Locomotion, Player, Vehicle};

pub fn seat(live: &Live) -> Seat {
    let player = live.get::<Player>("player");
    if !live.connected || player.meta.stale {
        return Seat::Unknown;
    }
    if player
        .data
        .is_some_and(|p| matches!(p.locomotion, Locomotion::OnFoot | Locomotion::Eva))
    {
        return Seat::OnFoot;
    }
    let vehicle = live.get::<Vehicle>("vehicle");
    match vehicle.data {
        Some(v) if !vehicle.meta.stale => Seat::Vehicle(of_vehicle(&v.manufacturer, &v.class_name)),
        _ => Seat::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_makers_get_the_default() {
        for (maker, class) in [
            ("", ""),
            ("ScMon", "MOCK_Rover"),
            ("", "Cutlass"),
            ("?", "_"),
        ] {
            assert_eq!(of_vehicle(maker, class).id, "default", "{maker} {class}");
        }
        // An unknown name still finds the maker by the class.
        assert_eq!(of_vehicle("@unknown", "DRAK_Corsair").id, "drake");
    }
}
