//! The dashboard on a phone or tablet, without the top and the bottom bar. The MFD screen on a
//! phone: the two MFDs with the whole height of the display at its left and right edge, and
//! everything else between them: the controls (the screens' tabs, link, clock, settings, the
//! client channel), the warning lamps and the actions. On a tablet the actions are two rows
//! under the MFDs. The other screens have the same column (controls, lamps, actions) at the right.
//! The layout is not the user's here: there is no layout editor.

use egui::{Rect, Sense, UiBuilder, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};

use crate::app::{BAR_H, CoPilot, bar_box};
use crate::ship::{Do, MFD_BAR};

const GAP: f32 = 6.0;
/// The middle is never narrower: on a short, wide-ish phone the MFDs give way.
const MIDDLE: f32 = 156.0;
/// From the edge of the framed column of the other screens to what is in it.
const EDGE: i8 = 9;

/// Where everything on the MFD screen goes.
#[derive(Debug, PartialEq)]
struct Places {
    left: Rect,
    middle: Rect,
    right: Rect,
    /// The two rows of actions under the MFDs (tablet); `None`: at the bottom of the middle
    /// (phone).
    actions: Option<(Rect, Rect)>,
}

/// A tablet's row of actions, tiles for a finger: at least and at most this high.
const ROW: std::ops::RangeInclusive<f32> = 52.0..=170.0;

fn places(all: Rect, phone: bool) -> Places {
    let tall = 1.0 + MFD_BAR;
    let wide = (all.width() - MIDDLE) / 2.0 - GAP;
    let rows = if phone { 0.0 } else { 2.0 };
    let room = all.height() - rows * (ROW.start() + GAP);
    let side = (room / tall).min(wide).max(0.0);
    // The phone's MFDs may be lower than the display, its middle never is.
    let h = if phone { all.height() } else { side * tall };
    let row = ((all.height() - h) / 2.0 - GAP).clamp(*ROW.start(), *ROW.end());
    let used = h + rows * (row + GAP);
    let top = all.top() + ((all.height() - used) / 2.0).max(0.0);
    let bottom = top + h;
    let left = Rect::from_min_max(pos2(all.left(), top), pos2(all.left() + side, bottom));
    let right = Rect::from_min_max(pos2(all.right() - side, top), pos2(all.right(), bottom));
    Places {
        middle: Rect::from_min_max(
            pos2(left.right() + GAP, top),
            pos2(right.left() - GAP, bottom),
        ),
        left,
        right,
        actions: (!phone).then(|| {
            let size = vec2(all.width(), row);
            (
                Rect::from_min_size(pos2(all.left(), bottom + GAP), size),
                Rect::from_min_size(pos2(all.left(), bottom + GAP + row + GAP), size),
            )
        }),
    }
}

/// A place of its own in `r`.
fn part(ui: &mut egui::Ui, id: &str, r: Rect) -> egui::Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(("mobile", id))
            .max_rect(r)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(r.expand(1.0));
    child.spacing_mut().item_spacing = vec2(GAP, GAP);
    child
}

impl CoPilot {
    /// The chosen screen.
    pub fn mobile_screen(&mut self, ui: &mut egui::Ui) {
        let (Some(si), veil) = self.faded_screen() else {
            return;
        };
        let all = ui.available_rect_before_wrap();
        let mut page = ui.new_child(UiBuilder::new().id_salt("mobile-page").max_rect(all));
        self.mobile_page(&mut page, si);
        crate::fade::draw(ui, veil);
    }

    fn mobile_page(&mut self, ui: &mut egui::Ui, si: usize) {
        // The app's own screens are made for the device as it is, whatever its shape.
        let blocks: &[(&str, f32)] = match self.settings.layout.screens[si].id.as_str() {
            _ if self.settings.layout.device.is_some() => &[],
            "mfds" => return self.mobile_mfds(ui),
            "interaction" => &[("character-actions", 0.17), ("emotes", 0.83)],
            "telemetry" => &[
                ("session-info", 0.125),
                ("live-charts", 0.41),
                ("shard-stats", 0.465),
            ],
            _ => &[],
        };
        if blocks.is_empty() {
            return self.mobile_canvas(ui, si);
        }
        let all = ui.available_rect_before_wrap();
        let cut = all.right() - MIDDLE - 2.0 * f32::from(EDGE);
        let mut side = ui.new_child(
            UiBuilder::new()
                .id_salt("mobile-side")
                .max_rect(Rect::from_min_max(pos2(cut, all.top()), all.max)),
        );
        side.spacing_mut().item_spacing = vec2(GAP, GAP);
        let panel = Rect::from_min_max(all.min, pos2(cut - GAP, all.bottom()));
        let mut todo: Vec<Do> = Vec::new();
        let high = panel.height() - 8.0 * (blocks.len() - 1) as f32;
        let mut y = panel.top();
        for (id, share) in blocks {
            let size = vec2(panel.width(), high * share);
            let r = Rect::from_min_size(pos2(panel.left(), y), size);
            self.block(id, &mut part(ui, id, r), &mut todo);
            y += size.y + 8.0;
        }
        self.bare = true;
        // One panel of the console, framed as the ones beside it.
        let inner = side.available_size() - egui::Vec2::splat(2.0 * f32::from(EDGE));
        sc_ui::boxed(&mut side, 4, egui::Margin::same(EDGE - 1), |ui| {
            ui.set_min_size(inner);
            ui.set_max_size(inner);
            self.controls(ui);
            self.lamps_and_actions(ui, &mut todo);
        });
        self.bare = false;
        self.apply(todo);
    }

    /// A screen of a layout made on the computer, with the button for the controls over it.
    fn mobile_canvas(&mut self, ui: &mut egui::Ui, si: usize) {
        let all = ui.available_rect_before_wrap();
        self.canvas_ui(ui, si, &mut Vec::new());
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
            .fixed_pos(pos2(at.center().x - MIDDLE / 2.0 - 10.0, at.bottom() + GAP))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                sc_ui::boxed(ui, 4, egui::Margin::same(EDGE), |ui| {
                    ui.set_width(MIDDLE);
                    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                    self.controls(ui);
                });
            });
        // A tap beside it closes it, as the settings opened from it do.
        if shown.response.clicked_elsewhere() || self.show_settings {
            self.devices.controls = false;
        }
    }

    /// What is left of the column under the controls: the lamps (six rows) and the actions (four).
    fn lamps_and_actions(&mut self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let rest = ui.available_rect_before_wrap();
        let cut = rest.top() + (rest.height() - 2.0 * GAP) * 0.46;
        let lamps = Rect::from_min_max(rest.min, pos2(rest.right(), cut));
        let actions = Rect::from_min_max(pos2(rest.left(), cut + 2.0 * GAP), rest.max);
        self.warning_lamps(&mut part(ui, "lamps", lamps));
        self.main_actions(&mut part(ui, "actions", actions), todo);
    }

    fn mobile_mfds(&mut self, ui: &mut egui::Ui) {
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        let at = places(all, crate::platform::phone());
        let mut todo: Vec<Do> = Vec::new();
        // Bare: without the cards around them.
        self.bare = true;
        self.mfd(&mut part(ui, "mfd-1", at.left), &mut todo, "mfd-1");
        self.mfd(&mut part(ui, "mfd-2", at.right), &mut todo, "mfd-2");
        let mut mid = part(ui, "middle", at.middle);
        self.controls(&mut mid);
        if let Some((first, second)) = at.actions {
            let rest = mid.available_rect_before_wrap();
            self.warning_lamps(&mut part(ui, "lamps", rest));
            let mut first = part(ui, "actions-1", first);
            let mut second = part(ui, "actions-2", second);
            self.tablet_actions(&mut first, &mut second, &mut todo);
        } else {
            self.lamps_and_actions(&mut mid, &mut todo);
        }
        self.bare = false;
        self.apply(todo);
    }

    /// The top bar's controls of the desktop, in three short rows.
    fn controls(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let seen = self.screens_seen();
        let screens: Vec<usize> = (0..seen.len()).filter(|si| seen[*si]).collect();
        let count = screens.len().max(1) as f32;
        let each = (w - GAP * (count - 1.0)) / count;
        ui.horizontal(|ui| {
            for si in screens {
                let on = self.shown_screen() == Some(si);
                let glyph = self.screen_glyph(si);
                if self.icon_tab(ui, on, glyph, each).clicked() {
                    self.select_screen(si);
                }
            }
        });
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

    fn icon_tab(&self, ui: &mut egui::Ui, on: bool, glyph: &str, width: f32) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, BAR_H), Sense::click());
        let p = ui.painter();
        p.skin_fill(rect, 3.0, if on { col::selected() } else { col::panel() });
        let stroke = if on {
            egui::Stroke::new(1.5, col::accent())
        } else {
            egui::Stroke::new(1.0, col::line())
        };
        p.skin_frame(rect, 3.0, stroke, egui::StrokeKind::Inside);
        p.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            egui::FontId::proportional(18.0),
            if on { col::text() } else { col::muted() },
        );
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))
    }

    #[test]
    fn mfds_leave_the_middle_and_stay_on_the_display() {
        // 19.5:9 and 16:9 phones; 16:10 and 4:3 tablets.
        for (w, h, phone) in [
            (1257.0, 580.0, true),
            (1031.0, 580.0, true),
            (1180.0, 737.0, false),
            (1180.0, 885.0, false),
        ] {
            let at = places(screen(w, h), phone);
            assert!(
                at.middle.width() >= MIDDLE - 0.1,
                "{w}: {}",
                at.middle.width()
            );
            assert_eq!(at.left.width(), at.right.width());
            assert_eq!((at.left.left(), at.right.right()), (0.0, w));
            let highest = at.left.top();
            let lowest = at.actions.map_or(at.left.bottom(), |(first, second)| {
                assert!(first.top() > at.left.bottom() && second.top() > first.bottom());
                second.bottom()
            });
            assert!(
                highest >= -0.1 && lowest <= h + 0.1,
                "{w} x {h}: {highest} {lowest}"
            );
        }
    }

    #[test]
    fn a_long_phone_shows_the_mfds_at_full_height() {
        let at = places(screen(1257.0, 580.0), true);
        assert!((at.left.width() * (1.0 + MFD_BAR) - 580.0).abs() < 0.5);
        assert_eq!(at.actions, None);
    }
}
