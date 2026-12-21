//! POWER block: the systems as columns of pips like the game's power screen, the SCM / NAV
//! switch and the power plant.
//!
//! The telemetry has no pip allocation yet (only on/off per system, `Power::pips` is null):
//! until it does, a column is lit when its system is on, dark when off, without numbers.
//! A click on a column switches the system when the game has an action for it.

use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{ACCENT, BAD, BG_DEEP, GLOW, LINE, LINE_STRONG, MUTED, OK, PANEL, TEXT, WARN, icon};
use scmon_model::*;
use serde_json::json;

use crate::app::{CoPilot, cell_card};
use crate::ship::Do;

/// One column: name, glyph, on/off from the telemetry, its pips, the PATCH field that switches
/// it (`vehicle/power`).
struct System {
    key: &'static str,
    glyph: &'static str,
    on: Option<bool>,
    pips: Option<Pips>,
    field: Option<&'static str>,
}

/// Segments drawn for a system while the game reports no pips.
const PLAIN: u32 = 4;

/// Lit pip, the top lit pip, an empty pip.
fn lit() -> Color32 {
    WARN
}
fn top() -> Color32 {
    WARN.lerp_to_gamma(TEXT, 0.45)
}

/// How many segments a column shows and how many are lit.
pub fn segments(on: Option<bool>, pips: Option<Pips>, powered: bool) -> (u32, u32) {
    match (pips, on) {
        (Some(p), _) => {
            let cap = p.capacity.max(p.used).max(1);
            (cap, if powered { p.used.min(cap) } else { 0 })
        }
        (None, Some(true)) if powered => (PLAIN, PLAIN),
        _ => (PLAIN, 0),
    }
}

impl CoPilot {
    pub fn power_pips_block(&mut self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        cell_card(ui, &self.tr("block-power-pips"), ACCENT, |ui| {
            let rect = ui.available_rect_before_wrap();
            ui.allocate_rect(rect, Sense::hover());
            self.power_pips(ui, rect, 1.0, todo);
        });
    }

    /// The power distribution in `rect` (the POWER block, the MFD's POWER page), sizes scaled
    /// by `z`.
    pub fn power_pips(&self, ui: &egui::Ui, rect: Rect, z: f32, todo: &mut Vec<Do>) {
        let power = self.live.data::<Power>("vehicle/power");
        let mm = self.live.data::<MasterMode>("vehicle/master-mode");
        let writable = self.writable();
        let pips = power.and_then(|p| p.pips);
        let on = |f: fn(&Power) -> bool| power.as_ref().map(f);
        let systems = [
            System {
                key: "pwr-weapons",
                glyph: icon::CROSSHAIR,
                on: on(|p| p.weapons),
                pips: pips.and_then(|p| p.weapons),
                field: Some("weapons"),
            },
            System {
                key: "pwr-thrusters",
                glyph: icon::CARET_DOUBLE_RIGHT,
                on: on(|p| p.engines),
                pips: pips.and_then(|p| p.thrusters),
                field: Some("engines"),
            },
            System {
                key: "pwr-shields",
                glyph: icon::SHIELD_CHEVRON,
                on: on(|p| p.shield_generators),
                pips: pips.and_then(|p| p.shields),
                field: Some("shield_generators"),
            },
            System {
                key: "pwr-quantum",
                glyph: icon::ATOM,
                // No on/off for the quantum drive in the telemetry.
                on: None,
                pips: pips.and_then(|p| p.quantum_drive),
                field: None,
            },
            System {
                key: "pwr-radar",
                glyph: icon::RSS,
                on: on(|p| p.sensors),
                pips: pips.and_then(|p| p.radar),
                field: None,
            },
            System {
                key: "pwr-life-support",
                glyph: icon::HEARTBEAT,
                on: on(|p| p.life_support),
                pips: pips.and_then(|p| p.life_support),
                field: None,
            },
            System {
                key: "pwr-coolers",
                glyph: icon::FAN,
                on: on(|p| p.coolers),
                pips: pips.and_then(|p| p.coolers),
                field: None,
            },
        ];
        let plant = on(|p| p.powerplants);
        let powered = plant == Some(true);

        {
            let p = ui.painter().clone();
            let bar_h = (46.0 * z).min(rect.height() * 0.2);
            let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - bar_h), rect.max);
            let area = Rect::from_min_max(rect.min, pos2(rect.right(), bar.top() - 14.0 * z));
            p.line_segment(
                [
                    pos2(rect.left(), bar.top() - 7.0 * z),
                    pos2(rect.right(), bar.top() - 7.0 * z),
                ],
                Stroke::new(1.0, LINE),
            );

            // Columns: pips, then the glyph and the state under them.
            let n = systems.len() as f32;
            let cw = area.width() / n;
            let pip_w = (cw * 0.62).clamp(14.0 * z, 64.0 * z);
            let glyph_h = (cw * 0.42).clamp(16.0 * z, 34.0 * z);
            let label_h = 16.0 * z;
            let num_h = 20.0 * z;
            let stack = Rect::from_min_max(
                pos2(area.left(), area.top() + num_h),
                pos2(area.right(), area.bottom() - glyph_h - label_h - 10.0),
            );
            let max_cap = systems
                .iter()
                .map(|s| segments(s.on, s.pips, powered).0)
                .max()
                .unwrap_or(PLAIN)
                .max(PLAIN);
            let gap = (stack.height() / max_cap as f32 * 0.18).clamp(2.0, 6.0);
            let seg_h = ((stack.height() - gap * (max_cap as f32 - 1.0)) / max_cap as f32)
                .clamp(4.0, 30.0)
                .min(pip_w * 0.75);
            // The pips, glyphs and states as one group in the middle of the free height.
            let stack_h = seg_h * max_cap as f32 + gap * (max_cap as f32 - 1.0);
            let shift = ((stack.height() - stack_h) / 2.0).max(0.0);
            let stack = Rect::from_min_max(
                pos2(stack.left(), stack.top() + shift),
                pos2(stack.right(), stack.top() + shift + stack_h),
            );
            for (i, s) in systems.iter().enumerate() {
                let cx = area.left() + cw * (i as f32 + 0.5);
                let col = Rect::from_center_size(
                    pos2(cx, area.center().y),
                    vec2(cw - 4.0, area.height()),
                );
                let known = s.on.is_some() || s.pips.is_some();
                let (cap, used) = segments(s.on, s.pips, powered);
                let r = CornerRadius::same(3);
                for k in 0..cap {
                    let y1 = stack.bottom() - k as f32 * (seg_h + gap);
                    let seg = Rect::from_min_max(
                        pos2(cx - pip_w / 2.0, y1 - seg_h),
                        pos2(cx + pip_w / 2.0, y1),
                    );
                    let fill = if k < used {
                        if k + 1 == used { top() } else { lit() }
                    } else if known {
                        LINE_STRONG
                    } else {
                        PANEL
                    };
                    if k < used {
                        p.rect_filled(seg.expand(2.0), r, fill.gamma_multiply(0.18));
                    }
                    p.rect_filled(seg, r, fill);
                }
                // The count on the top lit pip (on the bottom one when none is lit); only
                // with real pips.
                if let Some(px) = s.pips {
                    let k = used.max(1) - 1;
                    let cy = stack.bottom() - k as f32 * (seg_h + gap) - seg_h / 2.0;
                    p.text(
                        pos2(cx, cy),
                        Align2::CENTER_CENTER,
                        px.used.to_string(),
                        FontId::proportional((seg_h * 0.75).clamp(9.0 * z, 17.0 * z)),
                        if used > 0 { BG_DEEP } else { MUTED },
                    );
                } else if !known {
                    p.text(
                        pos2(cx, stack.bottom() - seg_h * 1.5),
                        Align2::CENTER_CENTER,
                        "—",
                        FontId::proportional(15.0 * z),
                        MUTED,
                    );
                }
                let on_now = s.on == Some(true) && powered;
                let gcol = if !known {
                    MUTED
                } else if on_now || used > 0 {
                    WARN
                } else {
                    MUTED
                };
                let gy = stack.bottom() + 8.0 + glyph_h / 2.0;
                p.text(
                    pos2(cx, gy),
                    Align2::CENTER_CENTER,
                    s.glyph,
                    FontId::proportional(glyph_h * 0.8),
                    gcol,
                );
                let state = match s.on {
                    _ if s.pips.is_some() => String::new(),
                    Some(true) if powered => "ON".into(),
                    Some(_) => "OFF".into(),
                    None => String::new(),
                };
                p.text(
                    pos2(cx, gy + glyph_h / 2.0 + label_h / 2.0 + 2.0),
                    Align2::CENTER_CENTER,
                    state,
                    FontId::proportional(10.5 * z),
                    if on_now { OK } else { MUTED },
                );
                // Click to switch the system; the name and state in the tooltip.
                let can = writable && s.field.is_some() && s.on.is_some();
                let resp = ui.interact(
                    col,
                    ui.scope_id().with(("pip-col", s.key)),
                    if can { Sense::click() } else { Sense::hover() },
                );
                if resp.hovered() {
                    p.rect_stroke(
                        col,
                        4.0,
                        Stroke::new(1.0, if can { GLOW } else { LINE }),
                        StrokeKind::Inside,
                    );
                }
                let mut tip = self.tr(s.key);
                if let Some(px) = s.pips {
                    tip = format!("{tip}: {} / {}", px.used, px.capacity);
                } else if let Some(o) = s.on {
                    tip = format!("{tip}: {}", if o { "ON" } else { "OFF" });
                }
                if can {
                    tip = format!("{tip}\n{}", self.tr("pwr-click"));
                } else if s.field.is_some() && !writable {
                    tip = format!("{tip}\n{}", self.tr("readonly-tip"));
                }
                if resp.on_hover_text(tip).clicked()
                    && let (Some(field), Some(cur)) = (s.field, s.on)
                {
                    todo.push(Do::Patch("POWER", "vehicle/power", json!({ field: !cur })));
                }
            }
            if !powered {
                let msg = if plant.is_some() {
                    self.tr("pwr-plant-off")
                } else {
                    self.tr("no-vehicle")
                };
                let g = p.layout_no_wrap(msg, FontId::proportional(14.0 * z), BAD);
                let b = Rect::from_center_size(
                    pos2(area.center().x, stack.top() + stack.height() * 0.3),
                    g.size() + vec2(18.0, 10.0),
                );
                p.rect_filled(b, 3.0, BG_DEEP);
                p.rect_stroke(b, 3.0, Stroke::new(1.0, BAD), StrokeKind::Inside);
                p.galley(b.center() - g.size() / 2.0, g, BAD);
            }

            // Bottom bar: SCM / NAV on the left, the power plant on the right.
            let mode = mm.map(|m| m.mode);
            let seg_w = (bar.width() * 0.22).clamp(70.0 * z, 130.0 * z);
            let sw = Rect::from_min_size(bar.min, vec2(seg_w * 2.0 + 6.0, bar.height()));
            p.rect_filled(sw, 6.0, BG_DEEP);
            for (j, (label, kind)) in [
                ("SCM MODE", MasterModeKind::Scm),
                ("NAV MODE", MasterModeKind::Nav),
            ]
            .into_iter()
            .enumerate()
            {
                let r = Rect::from_min_size(
                    pos2(sw.left() + 3.0 + seg_w * j as f32, sw.top() + 3.0),
                    vec2(seg_w, sw.height() - 6.0),
                );
                let active = mode == Some(kind);
                let resp = ui.interact(
                    r,
                    ui.scope_id().with(("pip-mode", j)),
                    if writable {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                if active {
                    p.rect_filled(r, 5.0, PANEL);
                } else if resp.hovered() && writable {
                    p.rect_stroke(r, 5.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
                }
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(12.5 * z),
                    if active { TEXT } else { MUTED },
                );
                if resp.on_hover_text(self.readonly_tip()).clicked() && !active {
                    let m = if kind == MasterModeKind::Nav {
                        "nav"
                    } else {
                        "scm"
                    };
                    todo.push(Do::Patch(
                        label,
                        "vehicle/master-mode",
                        json!({ "mode": m }),
                    ));
                }
            }
            let pw = (bar.width() * 0.24).clamp(90.0 * z, 150.0 * z);
            let pr = Rect::from_min_size(
                pos2(bar.right() - pw, bar.top() + 3.0),
                vec2(pw, bar.height() - 6.0),
            );
            let can = writable && plant.is_some();
            let resp = ui.interact(
                pr,
                ui.scope_id().with("pip-plant"),
                if can { Sense::click() } else { Sense::hover() },
            );
            let c = match plant {
                Some(true) => WARN,
                Some(false) => BAD,
                None => MUTED,
            };
            p.rect_filled(
                pr,
                6.0,
                c.gamma_multiply(if resp.hovered() && can { 0.22 } else { 0.12 }),
            );
            p.rect_stroke(pr, 6.0, Stroke::new(1.5, c), StrokeKind::Inside);
            p.text(
                pr.center(),
                Align2::CENTER_CENTER,
                format!(
                    "{}  PWR {}",
                    icon::LIGHTNING,
                    match plant {
                        Some(true) => "ON",
                        Some(false) => "OFF",
                        None => "—",
                    }
                ),
                FontId::proportional(13.0 * z),
                c,
            );
            if resp.on_hover_text(self.readonly_tip()).clicked()
                && let Some(cur) = plant
            {
                let mut body = json!({ "powerplants": !cur });
                if cur {
                    body["confirm"] = json!(true);
                }
                todo.push(Do::Patch("PWR PLANT", "vehicle/power", body));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_counts() {
        // No pips from the game: four segments, all lit when on and powered.
        assert_eq!(segments(Some(true), None, true), (4, 4));
        assert_eq!(segments(Some(true), None, false), (4, 0));
        assert_eq!(segments(Some(false), None, true), (4, 0));
        assert_eq!(segments(None, None, true), (4, 0));
        // Real pips.
        let p = Pips {
            used: 3,
            capacity: 10,
        };
        assert_eq!(segments(Some(true), Some(p), true), (10, 3));
        assert_eq!(segments(Some(true), Some(p), false), (10, 0));
        let over = Pips {
            used: 5,
            capacity: 2,
        };
        assert_eq!(segments(None, Some(over), true), (5, 5));
    }
}
