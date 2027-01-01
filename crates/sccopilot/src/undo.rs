//! Undo and redo of the layout's changes: the layouts from before them, of the open profile only
//! and only while the app runs.

use std::time::{Duration, Instant};

use crate::app::CoPilot;
use crate::canvas::Edit;
use crate::layout::{Layout, Op};

/// As many steps back.
const STEPS: usize = 100;
/// Changes of one kind this soon after each other are one step: an arrow key held down, a gap
/// being dragged.
const TOGETHER: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct Changes {
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    /// What the last change was ([part]), and when.
    last: Option<(String, Instant)>,
}

/// What a change that comes in many small parts is a part of.
fn part(ops: &[Op]) -> Option<String> {
    match ops {
        [Op::ResizeColumn(s, c, _)] => Some(format!("column {s} {c}")),
        [Op::ResizeRow(s, c, r, _)] => Some(format!("row {s} {c} {r}")),
        [Op::Canvas(s, Edit::Place(id, _))] => Some(format!("place {s} {id}")),
        _ => None,
    }
}

impl Changes {
    /// The part that `ops` are, to be given to [Self::keep] once they are done.
    pub fn part_of(ops: &[Op]) -> Option<String> {
        part(ops)
    }

    /// `before`: the layout before a change just made.
    pub fn keep(&mut self, before: Layout, part: Option<String>, now: Instant) {
        self.redo.clear();
        let same = self.last.as_ref().is_some_and(|(p, at)| {
            Some(p) == part.as_ref() && now.saturating_duration_since(*at) < TOGETHER
        });
        self.last = part.map(|p| (p, now));
        if same {
            return;
        }
        if self.undo.len() == STEPS {
            self.undo.remove(0);
        }
        self.undo.push(before);
    }

    /// The layout a step back, or forward again; `now`: the present one.
    fn step(&mut self, now: &Layout, back: bool) -> Option<Layout> {
        let (from, to) = match back {
            true => (&mut self.undo, &mut self.redo),
            false => (&mut self.redo, &mut self.undo),
        };
        let mut l = from.pop()?;
        to.push(now.clone());
        self.last = None;
        // Where windows were put by hand meanwhile is no step: they stay there.
        for s in &mut l.screens {
            let same = now.screens.iter().find(|n| n.id == s.id);
            if let Some(n) = same.filter(|n| n.detached == s.detached && n.display == s.display) {
                s.window = n.window;
            }
        }
        for f in &mut l.floating {
            if let Some(n) = now.floating.iter().find(|n| n.id == f.id) {
                f.window = n.window;
            }
        }
        Some(l)
    }

    pub fn can(&self, back: bool) -> bool {
        !if back { &self.undo } else { &self.redo }.is_empty()
    }
}

/// The step asked for by the keyboard, `true` back: Z and Y, or Shift+Z. Without Ctrl on Windows,
/// where the game has it for an action; elsewhere with it too.
pub fn key(i: &egui::InputState) -> Option<bool> {
    let m = i.modifiers;
    if m.alt || cfg!(windows) && (m.ctrl || m.command) {
        return None;
    }
    if i.key_pressed(egui::Key::Z) {
        Some(!m.shift)
    } else {
        (i.key_pressed(egui::Key::Y) && !m.shift).then_some(false)
    }
}

impl CoPilot {
    /// The layout's last change undone (`back`), or done again.
    pub fn undo(&mut self, back: bool) {
        let Some(l) = self.changes.step(&self.settings.layout, back) else {
            return;
        };
        let now = std::mem::replace(&mut self.settings.layout, l);
        let screens = &self.settings.layout.screens;
        let was = |id: &str| now.screens.iter().find(|n| n.id == id);
        // The screen it is about is shown, else the one shown before.
        let changed = screens.iter().position(|s| was(&s.id) != Some(s));
        let shown = now.screens.get(self.screen).map(|s| &s.id);
        let same = screens.iter().position(|s| Some(&s.id) == shown);
        self.screen = changed.or(same).unwrap_or(0);
        if let Some(s) = screens.get(self.screen) {
            self.settings.page = s.id.clone();
        }
        // The MFDs of a canvas that changed start on their default pages.
        let other: Vec<String> = now
            .screens
            .iter()
            .filter(|n| {
                let s = screens.iter().find(|s| s.id == n.id);
                n.canvas.is_some() && s.is_none_or(|s| s.canvas != n.canvas)
            })
            .map(|n| format!("{}.", n.id))
            .collect();
        for pages in [&mut self.mfd_pages, &mut self.foot_pages] {
            pages.retain(|k, _| !other.iter().any(|o| k.starts_with(o.as_str())));
        }
        self.tabs.clear();
        self.editor.let_go();
        crate::settings::save(&self.settings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use crate::layout::Device;

    fn app() -> CoPilot {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = CoPilot::new(&cc, Default::default());
        app.editing = true;
        let c = Canvas::new([2000.0, 1000.0]);
        app.apply_ops(vec![Op::AddCanvas("Test".into(), c, None)]);
        app
    }

    #[test]
    fn back_and_forward_again() {
        let mut app = app();
        let si = app.settings.layout.screens.len() - 1;
        let empty = app.settings.layout.clone();
        app.apply_ops(vec![Op::Canvas(si, Edit::Add("ship.gear".into(), None))]);
        let one = app.settings.layout.clone();
        app.apply_ops(vec![Op::Canvas(si, Edit::Remove(1))]);
        assert_eq!(app.settings.layout, empty);
        app.undo(true);
        assert_eq!(app.settings.layout, one);
        app.undo(true);
        assert_eq!(app.settings.layout, empty);
        app.undo(false);
        assert_eq!((&app.settings.layout, app.screen), (&one, si));
        // A new change: what was undone is gone for good.
        assert!(app.changes.can(false));
        app.apply_ops(vec![Op::Rename(si, "Other".into())]);
        assert!(!app.changes.can(false));
        // The canvas itself too, and then nothing is left to undo.
        for _ in 0..3 {
            app.undo(true);
        }
        assert_eq!(app.settings.layout.screens.len(), si);
        assert!(!app.changes.can(true));
        app.undo(true);
        // A change that changes nothing is no step.
        app.undo(false);
        let name = app.settings.layout.screens[si].name.clone();
        app.apply_ops(vec![Op::Rename(si, name)]);
        assert!(app.changes.can(false));
        // Another profile has none of them.
        app.take_layout(Layout::default());
        assert!(!app.changes.can(true) && !app.changes.can(false));
    }

    #[test]
    fn the_device_goes_back_with_its_canvases() {
        let mut app = app();
        let device = |phone, size| Device {
            phone,
            size,
            ..Default::default()
        };
        app.take_layout(Layout::for_device(device(true, [800.0, 360.0])));
        let before = app.settings.layout.clone();
        let tablet = device(false, [1200.0, 800.0]);
        app.apply_ops(vec![Op::Device(tablet.clone())]);
        assert_eq!(app.settings.layout.device, Some(tablet));
        app.undo(true);
        assert_eq!(app.settings.layout, before);
    }

    #[test]
    fn a_key_held_down_is_one_step() {
        let mut c = Changes::default();
        let (l, start) = (Layout::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        let place = |id| part(&[Op::Canvas(3, Edit::Place(id, [0.0; 4]))]);
        for (id, ms) in [(1, 0), (1, 100), (1, 600), (2, 650), (2, 2000)] {
            c.keep(l.clone(), place(id), at(ms));
        }
        assert_eq!(c.undo.len(), 3);
        for _ in 0..2 {
            c.keep(l.clone(), None, at(2001));
        }
        assert_eq!(c.undo.len(), 5);
    }

    #[test]
    fn a_window_moved_meanwhile_stays() {
        let mut app = app();
        let si = app.settings.layout.screens.len() - 1;
        app.apply_ops(vec![Op::Rename(si, "Other".into())]);
        let at = Some([5.0, 6.0, 700.0, 400.0]);
        app.settings.layout.screens[si].window = at;
        app.undo(true);
        let s = &app.settings.layout.screens[si];
        assert_eq!((s.name.as_str(), s.window), ("Test", at));
    }
}
