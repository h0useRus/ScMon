//! From one screen to another: the old one fades into the background, the new one out of it.

use std::time::{Duration, Instant};

use eframe::egui::{self, LayerId, Order};

use crate::app::CoPilot;

const OUT: Duration = Duration::from_millis(160);
const IN: Duration = Duration::from_millis(320);

#[derive(Default)]
pub struct Fade {
    /// The id of the screen drawn.
    drawn: Option<String>,
    /// It fades since.
    out: Option<Instant>,
    /// It appears since.
    appears: Option<Instant>,
}

/// Slow at both ends.
fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

impl Fade {
    /// Another layout: what was drawn is no more.
    pub fn renew(&mut self) {
        *self = Self::default();
    }

    /// Which screen to draw while `want` is the one shown, and how much of it the background
    /// covers, 0 to 1. `there`: the one drawn so far still can be.
    fn step(&mut self, want: &str, there: impl Fn(&str) -> bool, now: Instant) -> (String, f32) {
        let part = |since: Instant, whole: Duration| {
            ease(now.duration_since(since).as_secs_f32() / whole.as_secs_f32())
        };
        match self.drawn.clone() {
            Some(old) if old != want && there(&old) => {
                let since = *self.out.get_or_insert(now);
                if now.duration_since(since) < OUT {
                    return (old, part(since, OUT));
                }
            }
            Some(old) if old == want => {
                self.out = None;
                let veil = self.appears.map_or(0.0, |t| 1.0 - part(t, IN));
                return (old, veil);
            }
            _ => {}
        }
        *self = Self {
            drawn: Some(want.into()),
            out: None,
            appears: Some(now),
        };
        (want.into(), 1.0)
    }
}

impl CoPilot {
    /// The screen to draw in the main window, and how much of it is covered.
    pub(crate) fn faded_screen(&mut self) -> (Option<usize>, f32) {
        let Some(si) = self.shown_screen() else {
            self.fade.renew();
            return (None, 0.0);
        };
        let screens = &self.settings.layout.screens;
        let want = &screens[si].id;
        if self.editing {
            // At once: something may be dragged.
            self.fade.renew();
            self.fade.drawn = Some(want.clone());
            return (Some(si), 0.0);
        }
        let at = |id: &str| screens.iter().position(|s| s.id == id && !s.detached);
        let (id, veil) = self.fade.step(want, |id| at(id).is_some(), Instant::now());
        (at(&id).or(Some(si)), veil)
    }
}

/// Covers what `ui` has drawn.
pub fn draw(ui: &egui::Ui, veil: f32) {
    if veil <= 0.0 {
        return;
    }
    let layer = LayerId::new(Order::Foreground, egui::Id::unique("fade"));
    let p = ui.ctx().layer_painter(layer);
    p.rect_filled(
        ui.max_rect().expand(12.0),
        0.0,
        sc_ui::col::bg().gamma_multiply(veil),
    );
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_goes_before_the_other_comes() {
        let mut f = Fade::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let all = |_: &str| true;
        assert_eq!(f.step("a", all, t), ("a".into(), 1.0));
        assert_eq!(f.step("a", all, at(400)), ("a".into(), 0.0));
        // The old one first.
        assert_eq!(f.step("b", all, at(1000)), ("a".into(), 0.0));
        let (id, half) = f.step("b", all, at(1080));
        assert!(id == "a" && (0.4..0.6).contains(&half), "{half}");
        assert_eq!(f.step("b", all, at(1170)), ("b".into(), 1.0));
        assert_eq!(f.step("b", all, at(1600)), ("b".into(), 0.0));
        // It is gone with its layout: the new one at once.
        assert_eq!(f.step("c", |_| false, at(2000)), ("c".into(), 1.0));
        // Back before it was gone.
        assert_eq!(f.step("c", all, at(3000)), ("c".into(), 0.0));
        f.step("a", all, at(3010));
        assert_eq!(f.step("c", all, at(3050)), ("c".into(), 0.0));
    }
}
