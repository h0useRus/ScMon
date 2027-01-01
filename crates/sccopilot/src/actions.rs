//! Actions the user can trigger: today by a click or a touch on the screen, later by hot keys or
//! buttons. Each has a stable id (`mfd.<block>.next`) to bind it by.

use scmon_model::{Locomotion, Player};

use crate::app::{CoPilot, MfdPage};
use crate::skin::Seat;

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

impl CoPilot {
    /// The page an MFD shows.
    pub fn mfd_page(&self, mfd: &str) -> MfdPage {
        let seat = self.mfd_pages.get(mfd).copied();
        let seat = seat.unwrap_or_else(|| default_page(mfd));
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
        assert_eq!(default_page("mfd-1").on_foot(), MfdPage::Biometrics);
        assert_eq!(default_page("mfd-2").on_foot(), MfdPage::Player);
    }

    #[test]
    fn the_dashboard_turns_with_the_player() {
        use crate::layout::{Op, Places};
        use scmon_model::Travel;
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = CoPilot::new(&cc, Default::default());
        let go = |app: &mut CoPilot, travel: Option<Travel>| {
            let player = Player {
                travel,
                ..Default::default()
            };
            let player = serde_json::json!({"data": player, "meta": scmon_model::Meta::default()});
            app.live.values.insert("player".into(), player);
            app.follow_travel();
        };
        let l = &mut app.settings.layout;
        // Screen 0 for the seat, a new one for walking.
        l.screens[0].places = Places::only(&Travel::AT_CONTROLS);
        let canvas = crate::canvas::Canvas::new([800.0, 600.0]);
        l.apply(Op::AddCanvas("Foot".into(), canvas, None));
        let foot = l.screens.len() - 1;
        l.screens[foot].places = Places::only(&[Travel::FOOT]);
        go(&mut app, Some(Travel::SHIP_PILOT));
        assert_eq!(app.shown_screen(), Some(0));
        go(&mut app, Some(Travel::FOOT));
        assert_eq!(app.shown_screen(), Some(foot));
        // The menus change nothing, nor does the editor turn away from what is edited.
        go(&mut app, None);
        assert_eq!(app.shown_screen(), Some(foot));
        app.editing = true;
        go(&mut app, Some(Travel::SHIP_PILOT));
        assert_eq!(app.shown_screen(), Some(foot));
        app.editing = false;
        assert_eq!(app.shown_screen(), Some(0));

        // Back to the screen that was shown, though no tab was clicked.
        app.travel = None;
        app.tabs.clear();
        app.settings.page = app.settings.layout.screens[1].id.clone();
        go(&mut app, Some(Travel::SHIP_PILOT));
        assert_eq!(app.shown_screen(), Some(1));
        go(&mut app, Some(Travel::FOOT));
        assert_eq!(app.shown_screen(), Some(foot));
        go(&mut app, Some(Travel::SHIP_PILOT));
        assert_eq!(app.shown_screen(), Some(1));
        // A tick set: the screen made for it comes first again.
        app.apply_ops(vec![Op::Show(1, Travel::FOOT, false, Travel::ALL.to_vec())]);
        assert!(app.tabs.is_empty());
    }

    #[test]
    fn a_typed_name_stays_and_a_profile_has_its_own_screen() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = CoPilot::new(&cc, Default::default());
        let canvas = crate::canvas::Canvas::new([800.0, 600.0]);
        app.apply_ops(vec![crate::layout::Op::AddCanvas(
            "Wide".into(),
            canvas,
            None,
        )]);
        let si = app.settings.layout.screens.len() - 1;
        let id = app.settings.layout.screens[si].id.clone();
        app.editing = true;
        app.follow_editing();
        app.editor.name = Some((id, "Gunner".into()));
        app.settle_name();
        assert_eq!(app.settings.layout.screens[si].name, "Wide", "still typed");
        // Closed without Enter.
        app.editing = false;
        app.settle_name();
        assert_eq!(app.settings.layout.screens[si].name, "Gunner");

        // Where the player is is not known: the display keeps the one edited last.
        let at = [0.0, 0.0, 800.0, 600.0];
        let canvas = crate::canvas::Canvas::new([800.0, 600.0]);
        app.apply_ops(vec![
            crate::layout::Op::Fill(si, at, at),
            crate::layout::Op::AddCanvas("Foot".into(), canvas, Some(si)),
        ]);
        app.follow_editing();
        app.editing = true;
        app.follow_editing();
        app.screen = si + 1;
        assert_eq!(app.open_windows()[si..], [false, true]);
        app.editing = false;
        app.follow_editing();
        assert_eq!(app.open_windows()[si..], [false, true]);
        let player = Player {
            travel: Some(scmon_model::Travel::SHIP_PILOT),
            ..Default::default()
        };
        let player = serde_json::json!({"data": player, "meta": scmon_model::Meta::default()});
        app.live.values.insert("player".into(), player);
        app.follow_travel();
        assert_eq!(app.open_windows()[si..], [true, false]);
        // With the game its place counts at once.
        app.editing = true;
        app.follow_editing();
        assert_eq!(app.open_windows()[si..], [false, true]);
        app.editing = false;
        app.follow_editing();
        assert_eq!(app.open_windows()[si..], [true, false]);

        // A click on the other one's tab: nothing while the game says where the player is.
        let foot = app.settings.layout.screens[si + 1].id.clone();
        app.show_instead(&foot);
        assert_eq!(app.open_windows()[si..], [true, false]);
        // Without the game all have their tabs, and the click turns the display to it.
        app.live.values.remove("player");
        let status = serde_json::json!({
            "data": scmon_model::SystemStatus::default(),
            "meta": scmon_model::Meta::default(),
        });
        app.live.values.insert("system/status".into(), status);
        app.follow_travel();
        assert!(
            app.travel.is_some(),
            "a ScMon that starts looks for it first"
        );
        app.no_game = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(6));
        app.follow_travel();
        assert!(app.travel.is_none() && app.screens_seen().iter().all(|s| *s));
        app.show_instead(&foot);
        assert_eq!(app.open_windows()[si..], [false, true]);
        let ship = app.settings.layout.screens[si].id.clone();
        app.show_instead(&ship);
        assert_eq!(app.open_windows()[si..], [true, false]);
        // Two on another display: each display keeps its own choice.
        let there = [800.0, 0.0, 800.0, 600.0];
        for (s, name) in [(si + 2, "C"), (si + 3, "D")] {
            let canvas = crate::canvas::Canvas::new([800.0, 600.0]);
            let l = &mut app.settings.layout;
            l.apply(crate::layout::Op::AddCanvas(name.into(), canvas, None));
            l.apply(crate::layout::Op::Fill(s, there, there));
        }
        let last = app.settings.layout.screens[si + 3].id.clone();
        app.show_instead(&foot);
        app.show_instead(&last);
        assert_eq!(app.open_windows()[si..], [false, true, false, true]);

        // Another profile while the editor is open: nothing of the screen of before.
        app.editing = true;
        app.follow_editing();
        app.take_layout(crate::layout::Layout::default());
        app.screen = 1;
        app.follow_editing();
        assert_eq!(app.shown_screen(), Some(1));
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
