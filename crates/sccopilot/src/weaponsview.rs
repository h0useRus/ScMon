//! The WEAPONS page of an MFD: the preset large with the master mode and weapons power beside
//! it, a table of the weapons (state, in the preset), the countermeasures, and the weapon
//! settings as switches. A switch sends the game's own on or off action (only on a tap, only
//! when the game lists it); the fallback convergence has no action and is only shown.

use egui::{Align2, Color32, FontId, Painter, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col};
use scmon_model::{
    Countermeasures, MasterMode, MasterModeKind, Power, Weapon, WeaponSettings, Weapons,
};
use serde_json::json;

use crate::app::CoPilot;
use crate::glass::glass;
use crate::ship::Do;

/// A weapon setting: its label, the game's actions to switch it on and off (none: shown only).
type Setting = (
    &'static str,
    fn(&WeaponSettings) -> bool,
    Option<(&'static str, &'static str)>,
);

pub const SETTINGS: [Setting; 8] = [
    (
        "GIMBAL LOCK",
        |s| s.gimbals_locked,
        Some((
            "v_weapon_gimbals_state_set_locked",
            "v_weapon_gimbals_state_set_unlocked",
        )),
    ),
    (
        "STAGGER",
        |s| s.staggered_fire,
        Some(("v_weapon_staggered_fire_on", "v_weapon_staggered_fire_off")),
    ),
    (
        "LAG PIPS",
        |s| s.lag_pips,
        Some(("v_weapon_pip_set_lag", "v_weapon_pip_set_lead")),
    ),
    (
        "SINGLE PIPS",
        |s| s.single_pips,
        Some((
            "v_weapon_pip_combination_type_set_single",
            "v_weapon_pip_combination_type_set_combined_weapon_group",
        )),
    ),
    (
        "FADE PIPS",
        |s| s.fading_pips,
        Some(("v_weapon_pip_fade_on", "v_weapon_pip_fade_off")),
    ),
    (
        "PREC LINES",
        |s| s.precision_lines,
        Some(("v_weapon_pip_prec_line_on", "v_weapon_pip_prec_line_off")),
    ),
    (
        "MAG UI",
        |s| s.magnified_ui,
        Some(("v_weapon_ui_scale_on", "v_weapon_ui_scale_off")),
    ),
    ("CONVERGE", |s| s.fallback_convergence_distance, None),
];

/// A weapon's state: ready, powered but not ready, off.
pub fn state(w: &Weapon) -> (&'static str, Color32) {
    if w.ready {
        ("READY", col::ok())
    } else if w.powered {
        ("NOT RDY", col::warn())
    } else {
        ("OFF", col::gray())
    }
}

/// A weapon's name to read. The game sends its internal one, `KLWE_LaserRepeater_S1_1045540448461`
/// (maker's code, kind, size, the item's own number): LASER REPEATER S1. Any other name stays.
fn weapon_name(name: &str) -> String {
    let mut parts: Vec<&str> = name.split('_').filter(|s| !s.is_empty()).collect();
    if parts.len() > 1
        && let Some(n) = parts.last()
        && n.len() >= 6
        && n.bytes().all(|b| b.is_ascii_digit())
    {
        parts.pop();
    }
    if parts.len() > 1
        && (3..=4).contains(&parts[0].len())
        && parts[0].bytes().all(|b| b.is_ascii_uppercase())
    {
        parts.remove(0);
    }
    let mut out = String::new();
    let mut last = ' ';
    for c in parts.join(" ").chars() {
        if last.is_lowercase() && c.is_uppercase() {
            out.push(' ');
        }
        out.extend(c.to_uppercase());
        last = c;
    }
    out
}

/// `text` in one line, cut with `…` to `w`.
pub(crate) fn fit(
    p: &Painter,
    text: &str,
    size: f32,
    color: Color32,
    w: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_string(),
        egui::TextFormat::simple(FontId::proportional(size), color),
    );
    job.wrap = egui::text::TextWrapping {
        max_width: w.max(1.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    p.layout_job(job)
}

/// The weapons with their state in `table`; as many as there is room for.
fn weapons_list(p: &Painter, table: Rect, wp: &Weapons, fs: f32) {
    let (pad, gap) = (fs * 0.6, fs * 0.45);
    let rows = wp.weapons.len().max(1);
    let rh = (table.height() / rows as f32).clamp(fs * 1.7, fs * 4.4);
    let fit_rows = ((table.height() + gap * 0.5) / rh).floor().max(1.0) as usize;
    let shown = if wp.weapons.len() > fit_rows {
        fit_rows - 1
    } else {
        wp.weapons.len()
    };
    let rfs = (rh / 3.2).clamp(fs * 0.8, fs * 1.4);
    if wp.weapons.is_empty() {
        p.text(
            table.center(),
            Align2::CENTER_CENTER,
            "NO WEAPONS",
            FontId::proportional(fs),
            col::muted(),
        );
    }
    for (i, w) in wp.weapons.iter().take(shown).enumerate() {
        let row = Rect::from_min_size(
            pos2(table.left(), table.top() + i as f32 * rh),
            vec2(table.width(), rh - gap * 0.6),
        );
        let (st, col) = state(w);
        p.skin_fill(row, 2.0, col::panel_2());
        p.skin_frame(row, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
        p.rect_filled(
            Rect::from_min_size(row.min, vec2(fs * 0.35, row.height())),
            1.0,
            col,
        );
        let cy = row.center().y;
        p.text(
            pos2(row.left() + fs * 1.1, cy),
            Align2::LEFT_CENTER,
            (i + 1).to_string(),
            FontId::proportional(rfs),
            col::muted(),
        );
        let pill_w = rfs * 5.2;
        let pill = Rect::from_center_size(
            pos2(row.right() - pad - pill_w / 2.0, cy),
            vec2(pill_w, (row.height() * 0.62).min(rfs * 1.9)),
        );
        let lit = (col != col::gray()).then_some((col, 1.0));
        let text = glass(p, pill, 3.0, lit);
        p.text(
            pill.center(),
            Align2::CENTER_CENTER,
            st,
            FontId::proportional(rfs * 0.85),
            text,
        );
        let mut right = pill.left() - pad;
        if w.in_preset {
            let b = Rect::from_center_size(pos2(right - rfs * 0.9, cy), vec2(rfs * 1.8, rfs * 1.4));
            p.skin_frame(b, 2.0, Stroke::new(1.0, col::glow()), StrokeKind::Inside);
            p.text(
                b.center(),
                Align2::CENTER_CENTER,
                "P",
                FontId::proportional(rfs * 0.8),
                col::glow(),
            );
            right = b.left() - pad;
        }
        let nx = row.left() + fs * 2.6;
        let color = if w.in_preset {
            col::text()
        } else {
            col::muted()
        };
        let g = fit(p, &weapon_name(&w.name), rfs * 1.1, color, right - nx);
        p.galley(pos2(nx, cy - g.size().y / 2.0), g, color);
    }
    if shown < wp.weapons.len() {
        p.text(
            pos2(table.center().x, table.top() + shown as f32 * rh + rh * 0.4),
            Align2::CENTER_CENTER,
            format!("+{} MORE", wp.weapons.len() - shown),
            FontId::proportional(rfs),
            col::muted(),
        );
    }
}

/// How many decoys (`k` 0) or noise charges (1) are left.
fn counter(p: &Painter, b: Rect, cm: Option<&Countermeasures>, k: usize, fs: f32) {
    let (label, n, color) = match k {
        0 => ("DECOY", cm.and_then(|c| c.decoy), col::text()),
        _ => ("NOISE", cm.and_then(|c| c.noise), col::warn()),
    };
    p.skin_fill(b, 2.0, col::panel_2());
    p.skin_frame(b, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    p.text(
        pos2(b.center().x, b.top() + fs * 0.9),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(fs * 0.95),
        col::muted(),
    );
    let (text, c) = match n {
        Some(0) => ("0".to_string(), sc_ui::col::bad()),
        Some(n) => (n.to_string(), color),
        None => ("—".to_string(), col::muted()),
    };
    p.text(
        pos2(b.center().x, b.center().y + fs * 0.5),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional((b.height() * 0.42).min(fs * 2.8)),
        c,
    );
}

impl CoPilot {
    pub(crate) fn mfd_weapons(&self, ui: &mut egui::Ui, r: Rect, fs: f32, todo: &mut Vec<Do>) {
        let p = ui.painter().clone().with_clip_rect(r);
        let Some(wp) = self.live.data::<Weapons>("vehicle/weapons") else {
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                "NO WEAPONS DATA",
                FontId::proportional(fs * 1.3),
                col::muted(),
            );
            return;
        };
        let cm = self.live.data::<Countermeasures>("vehicle/countermeasures");
        let power = self.live.data::<Power>("vehicle/power");
        let writable = self.writable();
        let pad = fs * 0.6;
        let r = r.shrink(pad * 0.5);

        // Header: the preset, then the master mode and weapons power (switches).
        let head = Rect::from_min_size(r.min, vec2(r.width(), fs * 4.0));
        p.text(
            head.left_top() + vec2(pad, 0.0),
            Align2::LEFT_TOP,
            format!("PRESET {}", wp.preset_index),
            FontId::proportional(fs * 1.0),
            col::muted(),
        );
        let bw = fs * 7.5;
        let name = fit(
            &p,
            &wp.preset_name.to_uppercase(),
            fs * 2.1,
            col::glow(),
            head.width() - 2.0 * bw - pad * 3.0,
        );
        p.galley(head.left_top() + vec2(pad, fs * 1.05), name, col::glow());
        let by = head.top() + fs * 0.9;
        let pwr_r = Rect::from_min_size(pos2(head.right() - bw, by), vec2(bw, fs * 2.8));
        let mode_r = pwr_r.translate(vec2(-bw - pad, 0.0));
        self.mode_switch(ui, mode_r, false, fs * 1.4, todo);
        let on = power.map(|p| p.weapons);
        let (pwr_text, pwr_color) = match on {
            Some(true) => ("PWR ON", col::ok()),
            Some(false) => ("PWR OFF", col::gray()),
            None => ("PWR —", col::gray()),
        };
        if self.switch(
            ui,
            &p,
            pwr_r,
            ("pwr", 0),
            pwr_text,
            None,
            pwr_color,
            on == Some(true),
            writable && on.is_some(),
            fs * 1.25,
        ) && let Some(cur) = on
        {
            todo.push(Do::Patch(
                "WEAPONS",
                "vehicle/power",
                json!({ "weapons": !cur }),
            ));
        }

        // The settings along the bottom: two rows of four switches.
        let sh = r.height() * 0.3;
        let sets = Rect::from_min_max(pos2(r.left(), r.bottom() - sh), r.max);
        p.text(
            pos2(sets.left() + pad, sets.top() - fs * 0.3),
            Align2::LEFT_BOTTOM,
            "SETTINGS",
            FontId::proportional(fs * 0.95),
            col::muted(),
        );
        let gap = fs * 0.45;
        let tw = (sets.width() - 3.0 * gap) / 4.0;
        let th = (sets.height() - gap) / 2.0;
        for i in 0..SETTINGS.len() {
            let t = Rect::from_min_size(
                pos2(
                    sets.left() + (i % 4) as f32 * (tw + gap),
                    sets.top() + (i / 4) as f32 * (th + gap),
                ),
                vec2(tw, th),
            );
            let size = (th * 0.2).clamp(fs * 0.85, fs * 1.4);
            self.setting_switch(ui, t, i, Some(&wp.settings), size, todo);
        }

        // Between: the weapons table and the countermeasures beside it.
        let mid = Rect::from_min_max(
            pos2(r.left(), head.bottom() + fs * 0.6),
            pos2(r.right(), sets.top() - fs * 1.6),
        );
        let cmw = (mid.width() * 0.24).max(fs * 6.0);
        let table = Rect::from_min_max(mid.min, pos2(mid.right() - cmw - gap, mid.bottom()));
        weapons_list(&p, table, &wp, fs);
        let cmx = mid.right() - cmw;
        let ch = ((mid.height() - gap) / 2.0).min(fs * 7.5);
        for k in 0..2 {
            let at = pos2(cmx, mid.top() + k as f32 * (ch + gap));
            let b = Rect::from_min_size(at, vec2(cmw, ch));
            counter(&p, b, cm.as_ref(), k, fs);
        }
    }

    /// The master mode, to switch between SCM and NAV; `named` with what it is over it.
    fn mode_switch(&self, ui: &mut egui::Ui, r: Rect, named: bool, size: f32, todo: &mut Vec<Do>) {
        let mode = self.live.data::<MasterMode>("vehicle/master-mode");
        let kind = mode.map(|m| m.mode);
        let (mode_text, mode_to) = match kind {
            Some(MasterModeKind::Scm) => ("SCM", Some("nav")),
            Some(MasterModeKind::Nav) => ("NAV", Some("scm")),
            Some(MasterModeKind::Stealth) => ("STEALTH", None),
            _ => ("—", None),
        };
        let (label, sub) = match named {
            true => ("MASTER MODE", Some(mode_text)),
            false => (mode_text, None),
        };
        let lit = named && mode_text != "—";
        let can = self.writable() && mode_to.is_some();
        let p = ui.painter().clone();
        let key = ("mode", 0);
        if self.switch(ui, &p, r, key, label, sub, col::mode(), lit, can, size)
            && let Some(to) = mode_to
        {
            todo.push(Do::Patch(
                "MASTER MODE",
                "vehicle/master-mode",
                json!({ "mode": to }),
            ));
        }
    }

    /// The switch of [SETTINGS] `i`; without `now` it is not known and does nothing.
    fn setting_switch(
        &self,
        ui: &mut egui::Ui,
        r: Rect,
        i: usize,
        now: Option<&WeaponSettings>,
        size: f32,
        todo: &mut Vec<Do>,
    ) {
        let (label, get, actions) = SETTINGS[i];
        let on = now.map(get);
        let lit = on == Some(true);
        let send = actions
            .filter(|_| on.is_some())
            .map(|(on, off)| if lit { off } else { on });
        let can = send.is_some_and(|a| self.can(a));
        let sub = match on {
            Some(true) => "ON",
            Some(false) => "OFF",
            None => "—",
        };
        let p = ui.painter().clone();
        let key = ("set", i);
        if self.switch(ui, &p, r, key, label, Some(sub), col::ok(), lit, can, size)
            && let Some(a) = send
        {
            todo.push(Do::Post(label, format!("vehicle/actions/{a}"), json!({})));
        }
    }

    /// One part of the page alone ([crate::canvas::WEAPONS]).
    pub(crate) fn one_weapons(&self, ui: &mut egui::Ui, r: Rect, i: usize, todo: &mut Vec<Do>) {
        let (w, h) = (r.width(), r.height());
        // Two lines, the longest name of eleven letters.
        let size = (h * 0.22).min(w * 0.12);
        let p = ui.painter().clone();
        let weapons = || self.live.data::<Weapons>("vehicle/weapons");
        let rest = match i.checked_sub(SETTINGS.len()) {
            None => {
                let now = weapons().map(|w| w.settings);
                return self.setting_switch(ui, r, i, now.as_ref(), size, todo);
            }
            Some(rest) => rest,
        };
        match rest {
            0 => self.mode_switch(ui, r, true, size, todo),
            1 | 2 => {
                let cm = self.live.data::<Countermeasures>("vehicle/countermeasures");
                counter(&p, r, cm.as_ref(), rest - 1, (h / 6.0).min(w / 5.0));
            }
            3 => {
                p.skin_fill(r, 2.0, col::panel_2());
                p.skin_frame(r, 2.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
                let fs = (h / 4.6).min(w / 11.0);
                let (title, name) = match weapons() {
                    Some(w) => (
                        format!("PRESET {}", w.preset_index),
                        w.preset_name.to_uppercase(),
                    ),
                    None => ("PRESET".into(), "—".into()),
                };
                let at = pos2(r.left() + fs * 0.8, r.center().y - fs * 1.7);
                let font = FontId::proportional(fs);
                p.text(at, Align2::LEFT_TOP, title, font, col::muted());
                let g = fit(&p, &name, fs * 2.0, col::glow(), w - fs * 1.6);
                p.galley(at + vec2(0.0, fs * 1.05), g, col::glow());
            }
            _ => {
                let fs = (w / 28.0).min(h / 6.0).max(7.0);
                match weapons() {
                    Some(w) => weapons_list(&p, r, &w, fs),
                    None => {
                        let font = FontId::proportional(fs * 1.3);
                        let middle = Align2::CENTER_CENTER;
                        p.text(r.center(), middle, "NO WEAPONS DATA", font, col::muted());
                    }
                }
            }
        }
    }

    /// A switch tile: lit while on; true when tapped (only when `can`).
    #[allow(clippy::too_many_arguments)]
    fn switch(
        &self,
        ui: &mut egui::Ui,
        p: &Painter,
        r: Rect,
        key: (&'static str, usize),
        label: &str,
        sub: Option<&str>,
        color: Color32,
        lit: bool,
        can: bool,
        size: f32,
    ) -> bool {
        let resp = ui.interact(
            r,
            ui.scope_id().with(("weapons", key)),
            if can { Sense::click() } else { Sense::hover() },
        );
        let down = resp.is_pointer_button_down_on();
        let hot = can && (resp.hovered() || down);
        let fill = if down {
            col::glow().gamma_multiply(0.25)
        } else if lit {
            color.gamma_multiply(0.2)
        } else if hot {
            col::glow().gamma_multiply(0.1)
        } else {
            col::deep()
        };
        p.skin_fill(r, 3.0, fill);
        let edge = if hot {
            col::glow()
        } else if lit {
            color
        } else if can {
            col::line_strong()
        } else {
            col::line()
        };
        p.skin_frame(
            r,
            3.0,
            Stroke::new(if lit || hot { 1.5 } else { 1.0 }, edge),
            StrokeKind::Inside,
        );
        let text = if lit {
            col::text()
        } else if can {
            col::text().lerp_to_gamma(col::muted(), 0.3)
        } else {
            col::muted().gamma_multiply(0.5)
        };
        match sub {
            Some(s) => {
                p.text(
                    r.center() - vec2(0.0, size * 0.55),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(size),
                    text,
                );
                p.text(
                    r.center() + vec2(0.0, size * 0.75),
                    Align2::CENTER_CENTER,
                    s,
                    FontId::proportional(size * 0.85),
                    if lit { color } else { text },
                );
            }
            None => {
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(size),
                    if lit || matches!(label, "SCM" | "NAV") {
                        color
                    } else {
                        text
                    },
                );
            }
        }
        let clicked = resp.clicked();
        if !can && resp.hovered() && !self.writable() {
            resp.on_hover_text(self.readonly_tip());
        }
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_switch_with_explicit_actions() {
        // Every setting but the convergence has an on and an off action, all different.
        let mut names: Vec<&str> = SETTINGS
            .iter()
            .filter_map(|(_, _, a)| *a)
            .flat_map(|(on, off)| [on, off])
            .collect();
        assert_eq!(names.len(), 14);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 14);
        let s = WeaponSettings {
            gimbals_locked: true,
            ..Default::default()
        };
        // The canvas names them as here, in this order.
        for (s, (_, name)) in SETTINGS.iter().zip(crate::canvas::WEAPONS) {
            assert_eq!(s.0, name);
        }
        assert!(SETTINGS[0].1(&s));
        assert!(!SETTINGS[1].1(&s));
    }

    #[test]
    fn weapon_names_can_be_read() {
        for (game, shown) in [
            // As the game sent them (Drake Golem OX, 5.0.205).
            ("KLWE_LaserRepeater_S1_1045540448461", "LASER REPEATER S1"),
            ("KLWE_LaserRepeater_S1", "LASER REPEATER S1"),
            ("GATS_BallisticGatling_S3_12345678", "BALLISTIC GATLING S3"),
            // Names that are not like that stay whole.
            ("Omnisky VI Cannon", "OMNISKY VI CANNON"),
            ("M4A", "M4A"),
            ("KLWE", "KLWE"),
            ("1045540448461", "1045540448461"),
            ("", ""),
        ] {
            assert_eq!(weapon_name(game), shown);
        }
    }

    #[test]
    fn weapon_states() {
        let w = |powered, ready| Weapon {
            powered,
            ready,
            ..Default::default()
        };
        assert_eq!(state(&w(true, true)).0, "READY");
        assert_eq!(state(&w(true, false)).0, "NOT RDY");
        assert_eq!(state(&w(false, false)).0, "OFF");
    }
}
