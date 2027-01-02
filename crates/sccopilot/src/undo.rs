//! Undo and redo of the changes to the screens: each as it was before them, only while the app
//! runs.

use std::time::{Duration, Instant};

use crate::app::CoPilot;
use crate::boards::{Body, Op};
use crate::canvas::Edit;

/// As many steps back.
const STEPS: usize = 100;
/// Changes of one kind this soon after each other are one step: an arrow key held down, a
/// name being typed.
const TOGETHER: Duration = Duration::from_millis(600);

/// A screen as it was: its key.
type Step = (String, Body);

#[derive(Default)]
pub struct Changes {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// What the last change was ([part]), and when.
    last: Option<(String, Instant)>,
}

/// What a change that comes in many small parts is a part of.
fn part(key: &str, op: &Op) -> Option<String> {
    match op {
        Op::Canvas(at, Edit::Place(id, _)) => Some(format!("place {key} {} {id}", at.l)),
        Op::Canvas(at, Edit::Title(id, _)) => Some(format!("title {key} {} {id}", at.l)),
        Op::Scale(..) => Some(format!("scale {key}")),
        Op::Rename(..) => Some(format!("name {key}")),
        Op::RenameLayer(at, _) => Some(format!("name {key} {}", at.l)),
        _ => None,
    }
}

impl Changes {
    /// `before`: the screen of `key` before `op` was done to it.
    pub fn keep(&mut self, key: &str, before: Body, op: &Op, now: Instant) {
        self.redo.clear();
        let part = part(key, op);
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
        self.undo.push((key.to_string(), before));
    }

    /// A screen that is gone.
    pub fn forget(&mut self, key: &str) {
        self.undo.retain(|s| s.0 != key);
        self.redo.retain(|s| s.0 != key);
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
    /// The last change undone (`back`), or done again; the editor turns to where it was.
    pub fn undo(&mut self, back: bool) {
        let c = &mut self.changes;
        let (from, to) = match back {
            true => (&mut c.undo, &mut c.redo),
            false => (&mut c.redo, &mut c.undo),
        };
        let Some((key, body)) = from.pop() else {
            return;
        };
        let Some(b) = self.boards.find(&key) else {
            return;
        };
        let was = std::mem::replace(&mut self.boards.list[b].body, body);
        let now = &self.boards.list[b].body;
        // The layer it is about, else the one that is edited, if it is still there.
        let same = |id: &String| was.layers.iter().find(|l| l.id == *id);
        let changed = now.layers.iter().position(|l| same(&l.id) != Some(l));
        let others: Vec<String> = was
            .layers
            .iter()
            .filter(|l| {
                !now.layers
                    .iter()
                    .any(|n| n.id == l.id && n.canvas == l.canvas)
            })
            .map(|l| l.id.clone())
            .collect();
        let shown = self.edit_at.clone();
        let last = now.layers.len() - 1;
        let l = changed.unwrap_or(if shown.0 == key { shown.1 } else { 0 });
        to.push((key.clone(), was));
        c.last = None;
        self.edit_at = (key, l.min(last));
        // The MFDs of a canvas that changed start on their default pages.
        for id in others {
            self.forget_pages(&id);
        }
        self.editor.let_go();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::At;
    use crate::canvas::Canvas;

    fn app() -> CoPilot {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let mut app = CoPilot::new(&cc, Default::default());
        app.edit_first();
        app.editing = true;
        app
    }

    const AT: At = At { b: 0, l: 0 };

    #[test]
    fn back_and_forward_again() {
        let mut app = app();
        let body = |app: &CoPilot| app.boards.list[0].body.clone();
        let empty = body(&app);
        app.apply_ops(vec![Op::Canvas(AT, Edit::Add("ship.gear".into(), None))]);
        let one = body(&app);
        app.apply_ops(vec![Op::Canvas(AT, Edit::Remove(1))]);
        assert_eq!(body(&app), empty);
        app.undo(true);
        assert_eq!(body(&app), one);
        app.undo(true);
        assert_eq!(body(&app), empty);
        assert!(!app.changes.can(true));
        app.undo(false);
        assert_eq!(body(&app), one);
        // A new change: what was undone is gone for good.
        assert!(app.changes.can(false));
        let canvas = Canvas::new([800.0, 600.0]);
        app.apply_ops(vec![Op::AddLayer(0, "Foot".into(), canvas)]);
        assert!(!app.changes.can(false));
        // The new layer is edited; without it the one there is.
        assert_eq!(app.edited_at(), Some(At { b: 0, l: 1 }));
        app.undo(true);
        assert_eq!(app.edited_at(), Some(AT));
        // A change that changes nothing is no step.
        app.apply_ops(vec![Op::Rename(0, one.name.clone())]);
        assert!(app.changes.can(false));
        // The screen is gone, and its steps with it.
        app.changes.forget(&app.boards.list[0].key.clone());
        assert!(!app.changes.can(true) && !app.changes.can(false));
    }

    #[test]
    fn a_key_held_down_is_one_step() {
        let mut c = Changes::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for (id, ms) in [(1, 0), (1, 100), (1, 600), (2, 650), (2, 2000)] {
            let op = Op::Canvas(AT, Edit::Place(id, [0.0; 4]));
            c.keep("a", Body::default(), &op, at(ms));
        }
        assert_eq!(c.undo.len(), 3);
        for _ in 0..2 {
            let op = Op::RemoveLayer(AT);
            c.keep("a", Body::default(), &op, at(2001));
        }
        assert_eq!(c.undo.len(), 5);
    }
}
