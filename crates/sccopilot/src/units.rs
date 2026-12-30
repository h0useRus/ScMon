//! The units everything is shown in: the player's choice in ScMon, for the whole app like the
//! skin.

use std::sync::atomic::{AtomicBool, Ordering};

pub use scmon_model::Units;

static IMPERIAL: AtomicBool = AtomicBool::new(false);

pub fn set(units: Units) {
    IMPERIAL.store(units == Units::Imperial, Ordering::Relaxed);
}

pub fn current() -> Units {
    if IMPERIAL.load(Ordering::Relaxed) {
        Units::Imperial
    } else {
        Units::Metric
    }
}
