//! Actions the user can trigger: today by a click or a touch on the screen, later by hot keys or
//! buttons. Each has a stable id (`mfd.<block>.next`) to bind it by.

use crate::app::{CoPilot, MfdPage};

/// The MFD blocks: the two of the MFD panel.
pub const MFDS: [&str; 2] = ["mfd-1", "mfd-2"];

pub fn is_mfd(id: &str) -> bool {
    MFDS.contains(&id)
}

/// The page an MFD starts on.
pub fn default_page(mfd: &str) -> MfdPage {
    match mfd {
        "mfd-1" => MfdPage::Navigation,
        _ => MfdPage::Status,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// An MFD (one of [`MFDS`], or one on a canvas) to its next page.
    MfdNext(&'static str),
    /// An MFD to its previous page.
    MfdPrev(&'static str),
}

// The ids and the list are for the hot key bindings to come.
#[allow(dead_code)]
impl Action {
    /// The stable id, for bindings.
    pub fn id(self) -> String {
        match self {
            Action::MfdNext(m) => format!("mfd.{m}.next"),
            Action::MfdPrev(m) => format!("mfd.{m}.prev"),
        }
    }

    /// The action of an id ([`Action::id`]).
    pub fn parse(id: &str) -> Option<Self> {
        let rest = id.strip_prefix("mfd.")?;
        let (m, what) = rest.rsplit_once('.')?;
        let m = *MFDS.iter().find(|b| **b == m)?;
        match what {
            "next" => Some(Action::MfdNext(m)),
            "prev" => Some(Action::MfdPrev(m)),
            _ => None,
        }
    }

    /// Every action, for a bindings list.
    pub fn all() -> Vec<Self> {
        MFDS.iter()
            .flat_map(|m| [Action::MfdPrev(m), Action::MfdNext(m)])
            .collect()
    }
}

/// The page `turn` leads to. On foot STATUS shows the player already: PLAYER is passed over,
/// not to come twice.
fn turned(page: MfdPage, turn: fn(MfdPage) -> MfdPage, on_foot: bool) -> MfdPage {
    let to = turn(page);
    if on_foot && to == MfdPage::Player {
        turn(to)
    } else {
        to
    }
}

impl CoPilot {
    /// The page an MFD shows.
    pub fn mfd_page(&self, mfd: &str) -> MfdPage {
        self.mfd_pages
            .get(mfd)
            .copied()
            .unwrap_or_else(|| default_page(mfd))
    }

    pub fn run_action(&mut self, a: Action) {
        match a {
            Action::MfdNext(m) => {
                let p = turned(self.mfd_page(m), MfdPage::next, self.on_foot());
                self.mfd_pages.insert(m, p);
            }
            Action::MfdPrev(m) => {
                let p = turned(self.mfd_page(m), MfdPage::prev, self.on_foot());
                self.mfd_pages.insert(m, p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for a in Action::all() {
            assert_eq!(Action::parse(&a.id()), Some(a), "{}", a.id());
        }
        assert_eq!(Action::MfdNext("mfd-1").id(), "mfd.mfd-1.next");
        assert_eq!(Action::parse("mfd.nonsense.next"), None);
        assert_eq!(Action::parse("mfd.mfd-2.sideways"), None);
    }

    #[test]
    fn pages_go_round_both_ways() {
        let mut p = MfdPage::Navigation;
        for _ in 0..MfdPage::ALL.len() {
            assert_eq!(p.next().prev(), p);
            p = p.next();
        }
        assert_eq!(p, MfdPage::Navigation);
    }

    #[test]
    fn the_player_comes_once_in_a_round() {
        let (next, prev) = (MfdPage::next, MfdPage::prev);
        assert_eq!(turned(MfdPage::Ship, next, false), MfdPage::Player);
        assert_eq!(turned(MfdPage::Navigation, prev, false), MfdPage::Player);
        assert_eq!(turned(MfdPage::Ship, next, true), MfdPage::Navigation);
        assert_eq!(turned(MfdPage::Navigation, prev, true), MfdPage::Ship);
        // Chosen in the seat it stays after getting up, and leads on from there.
        assert_eq!(turned(MfdPage::Player, next, true), MfdPage::Navigation);
    }
}
