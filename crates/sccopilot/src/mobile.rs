//! The dashboard on a phone or tablet, without the top and the bottom bar: the one screen that is
//! for it, and the button that opens the controls over it (the layers, link, clock, settings, the
//! client channel). There is no editor here.

use egui::{Rect, Sense, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};

use crate::app::{BAR_H, CoPilot, bar_box};
use crate::boards::At;

const GAP: f32 = 6.0;
/// The controls are this wide.
const WIDTH: f32 = 200.0;
/// From their frame to what is in it.
const EDGE: i8 = 9;

impl CoPilot {
    /// The layer shown on a phone or tablet: the one the player chose, until the game's state
    /// turns to another one.
    fn mobile_layer(&mut self) -> Option<At> {
        self.boards.list.first()?;
        let told = self.boards.shown(0);
        match self.picked {
            Some((was, l)) if was == told.l && l < self.boards.list[0].body.layers.len() => {
                Some(At { b: 0, l })
            }
            _ => {
                self.picked = None;
                Some(told)
            }
        }
    }

    pub fn mobile_screen(&mut self, ui: &mut egui::Ui) {
        let all = ui.available_rect_before_wrap();
        let want = self.mobile_layer();
        if let Some(want) = want {
            let (at, veil) = self.fade.follow(&self.boards, want, false);
            self.canvas_ui(ui, at, false, &mut Vec::new());
            crate::fade::draw(ui, veil);
        } else if self.live.connected {
            // Not for the moment it takes, but when ScMon has none or does not give it.
            let since = *self.no_screen.get_or_insert_with(std::time::Instant::now);
            if since.elapsed().as_secs() >= 3 {
                ui.painter().text(
                    all.center(),
                    egui::Align2::CENTER_CENTER,
                    self.tr("screen-none-here"),
                    egui::FontId::proportional(18.0),
                    col::muted(),
                );
            }
        }
        if want.is_some() || !self.live.connected {
            self.no_screen = None;
        }
        let [w, h] = crate::canvas::HANDLE;
        let at = Rect::from_min_size(pos2(all.center().x - w / 2.0, all.top()), vec2(w, h));
        let foreground = |id: &str| egui::Area::new(egui::Id::unique(("mobile", id)));
        let tapped = foreground("handle")
            .fixed_pos(at.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (r, resp) = ui.allocate_exact_size(at.size(), Sense::click());
                crate::canvasview::handle(ui.painter(), r);
                resp.clicked()
            });
        if tapped.inner {
            self.devices.controls = !self.devices.controls;
            return;
        }
        if !self.devices.controls {
            return;
        }
        let shown = foreground("controls")
            .fixed_pos(pos2(at.center().x - WIDTH / 2.0 - 10.0, at.bottom() + GAP))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                sc_ui::boxed(ui, 4, egui::Margin::same(EDGE), |ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                    self.controls(ui, want);
                });
            });
        // A tap beside it closes it, as the settings opened from it do.
        if shown.response.clicked_elsewhere() || self.show_settings {
            self.devices.controls = false;
        }
    }

    /// The layers, then the top bar's controls of the desktop.
    fn controls(&mut self, ui: &mut egui::Ui, now: Option<At>) {
        let w = ui.available_width();
        if let Some(now) = now {
            let names = self.boards.list[0].body.layers.iter();
            let names: Vec<String> = names.map(|l| l.name.clone()).collect();
            if names.len() > 1 {
                for (l, name) in names.iter().enumerate() {
                    if self.layer_tab(ui, now.l == l, name, w).clicked() {
                        self.picked = Some((self.boards.shown(0).l, l));
                    }
                }
            }
        }
        ui.horizontal(|ui| {
            let clock = bar_box(ui, w - BAR_H - GAP);
            let (h, m, _) = crate::platform::local_time();
            let p = ui.painter();
            p.text(
                clock.center() + vec2(9.0, 0.0),
                egui::Align2::CENTER_CENTER,
                format!("{h:02}:{m:02}"),
                egui::FontId::proportional(18.0),
                col::text(),
            );
            let dot = pos2(clock.left() + 18.0, clock.center().y);
            let color = self.link_state().0;
            p.circle_filled(dot, 8.0, color.gamma_multiply(0.2));
            p.circle_filled(dot, 4.5, color);
            if self
                .square(ui, icon::GEAR_SIX, &self.tr("settings"))
                .clicked()
            {
                self.open_settings();
            }
        });
        self.channel_switch(ui, w);
    }

    fn layer_tab(&self, ui: &mut egui::Ui, on: bool, name: &str, width: f32) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, BAR_H), Sense::click());
        let p = ui.painter();
        p.skin_fill(rect, 3.0, if on { col::selected() } else { col::panel() });
        let stroke = if on {
            egui::Stroke::new(1.5, col::accent())
        } else {
            egui::Stroke::new(1.0, col::line())
        };
        p.skin_frame(rect, 3.0, stroke, egui::StrokeKind::Inside);
        let color = if on { col::text() } else { col::muted() };
        let g = crate::playerview::line(p, name, 14.0, color, width - 16.0);
        p.galley(rect.center() - g.size() / 2.0, g, color);
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::tests::{body, with_boards};
    use crate::canvas::Canvas;
    use scmon_model::ScreensNow;

    #[test]
    fn a_layer_chosen_by_hand_stays_until_the_game_turns() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = CoPilot::new(&cc, Default::default());
        let c = Canvas::new([1281.0, 572.0]);
        let mut b = body("Phone", &[c.clone(), c]);
        b.layers[1].activate = vec!["on_foot".into()];
        with_boards(&mut app, &[b]);
        app.boards.here = false;
        assert_eq!(app.mobile_layer().map(|at| at.l), Some(0));
        app.picked = Some((0, 1));
        assert_eq!(app.mobile_layer().map(|at| at.l), Some(1));
        let now = ScreensNow {
            states: vec!["on_foot".into()],
            ..Default::default()
        };
        let when = std::time::Instant::now();
        app.boards.hear(Some(now), when);
        assert_eq!(app.mobile_layer().map(|at| at.l), Some(1));
        app.boards.hear(Some(ScreensNow::default()), when);
        assert_eq!(app.mobile_layer().map(|at| at.l), Some(0));
    }
}
