//! Actions the user can trigger: today by a click or a touch on the screen, later by hot keys or
//! buttons.

use scmon_model::{Locomotion, Player};

use crate::app::{CoPilot, MfdPage};
use crate::skin::Seat;

/// An MFD is known by the layer it lies on and its number there ([crate::canvasview]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// An MFD to its next page.
    MfdNext(&'static str),
    /// An MFD to its previous page.
    MfdPrev(&'static str),
}

impl CoPilot {
    /// The page an MFD shows.
    pub fn mfd_page(&self, mfd: &str) -> MfdPage {
        let seat = self.mfd_pages.get(mfd).copied();
        let seat = seat.unwrap_or(MfdPage::Status);
        if !self.left_seat {
            return seat;
        }
        let foot = self.foot_pages.get(mfd).copied();
        foot.unwrap_or_else(|| seat.on_foot())
    }

    /// On foot or in EVA, or in a vehicle. While the game does not say (no link to ScMon, in the
    /// menus, loading) it stays as it was.
    pub(crate) fn follow_seat(&mut self) {
        let player = self.live.data::<Player>("player");
        match crate::skin::seat(&self.live) {
            Seat::OnFoot => self.left_seat = true,
            Seat::Vehicle(_) => self.left_seat = false,
            Seat::Unknown if player.is_some_and(|p| p.locomotion == Locomotion::Seated) => {
                self.left_seat = false;
            }
            Seat::Unknown => {}
        }
    }

    /// An MFD to the page `by` further. On foot there are only the player's.
    fn turn_mfd(&mut self, mfd: &'static str, by: isize) {
        let page = self.mfd_page(mfd);
        if self.left_seat {
            self.foot_pages
                .insert(mfd, page.turned(&MfdPage::ON_FOOT, by));
        } else {
            self.mfd_pages.insert(mfd, page.turned(&MfdPage::ALL, by));
        }
    }

    pub fn run_action(&mut self, a: Action) {
        match a {
            Action::MfdNext(m) => self.turn_mfd(m, 1),
            Action::MfdPrev(m) => self.turn_mfd(m, -1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_go_round_both_ways() {
        for pages in [&MfdPage::ALL[..], &MfdPage::ON_FOOT[..]] {
            let mut p = pages[0];
            for _ in pages {
                assert_eq!(p.turned(pages, 1).turned(pages, -1), p);
                p = p.turned(pages, 1);
            }
            assert_eq!(p, pages[0]);
        }
    }

    #[test]
    fn on_foot_only_the_players_pages() {
        for p in MfdPage::ALL {
            assert!(MfdPage::ON_FOOT.contains(&p.on_foot()), "{p:?}");
        }
        // The two MFDs show both of them.
        assert_eq!(MfdPage::Navigation.on_foot(), MfdPage::Biometrics);
        assert_eq!(MfdPage::Status.on_foot(), MfdPage::Player);
    }

    #[test]
    fn the_seat_has_its_page_again() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = CoPilot::new(&cc, Default::default());
        let sit = |app: &mut CoPilot, locomotion: Locomotion| {
            let player = Player {
                locomotion,
                ..Default::default()
            };
            let player = serde_json::json!({"data": player, "meta": scmon_model::Meta::default()});
            app.live.connected = true;
            app.live.values.insert("player".into(), player);
            app.follow_seat();
        };
        sit(&mut app, Locomotion::Seated);
        app.mfd_pages.insert("mfd-1", MfdPage::Weapons);
        sit(&mut app, Locomotion::OnFoot);
        assert_eq!(app.mfd_page("mfd-1"), MfdPage::Biometrics);
        app.run_action(Action::MfdNext("mfd-1"));
        assert_eq!(app.mfd_page("mfd-1"), MfdPage::Player);
        // Nothing said of it, then the link drops: still on foot, and the arrows leave the
        // seat's page alone.
        sit(&mut app, Locomotion::Unknown);
        assert_eq!(app.mfd_page("mfd-1"), MfdPage::Player);
        app.live.values.clear();
        app.live.connected = false;
        app.follow_seat();
        app.run_action(Action::MfdNext("mfd-1"));
        assert_eq!(app.mfd_page("mfd-1"), MfdPage::Server);
        sit(&mut app, Locomotion::Seated);
        assert_eq!(app.mfd_page("mfd-1"), MfdPage::Weapons);
        app.run_action(Action::MfdNext("mfd-1"));
        assert_eq!(app.mfd_page("mfd-1"), MfdPage::Ship);
    }
}
