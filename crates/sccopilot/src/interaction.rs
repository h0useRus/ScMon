//! INTERACTION panel: CHARACTER (mobiGlas, inventory, helmet, visor, flashlight, starmap) and
//! EMOTES, each a tile with its own preview icon that sends the game's action on a tap. A tile
//! works only when the game's action catalog lists its action; the game reports no state for
//! any of them (a helmet on or off), so none is lit. Actions only on a deliberate tap.

use std::time::Duration;

use egui::{Align2, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};
use scmon_model::*;
use serde_json::json;

use crate::app::{CoPilot, cell_card};
use crate::ship::{Danger, Do};

/// Caption, the game's action, icon.
pub type Item = (&'static str, &'static str, &'static str);

pub const CHARACTER: [Item; 6] = [
    ("MOBIGLAS", "mobiglas", icon::DEVICE_MOBILE),
    ("INVENTORY", "pc_pit_inventory", icon::BACKPACK),
    ("HELMET", "toggleEquipHelmet", icon::HARD_HAT),
    ("VISOR WIPE", "visor_wipe", icon::DROP),
    ("FLASHLIGHT", "toggle_flashlight", icon::FLASHLIGHT),
    ("STARMAP", "v_starmap", icon::PLANET),
];

/// The game's 34 emotes in three groups.
pub const EMOTES: [(&str, &[Item]); 3] = [
    (
        "greetings",
        &[
            ("WAVE", "emote_wave", icon::HAND_WAVING),
            ("GREET", "emote_greet", icon::HANDSHAKE),
            ("SALUTE", "emote_salute", icon::HAND_PALM),
            ("BOW", "emote_bow", icon::HANDS_PRAYING),
            ("ATTENTION", "emote_attention", icon::PERSON_SIMPLE),
            ("AT EASE", "emote_atease", icon::PERSON),
            ("COME", "emote_come", icon::ARROW_BEND_DOWN_LEFT),
            ("POINT", "emote_point", icon::HAND_POINTING),
            ("WAIT", "emote_wait", icon::HOURGLASS),
        ],
    ),
    (
        "feelings",
        &[
            ("AGREE", "emote_agree", icon::THUMBS_UP),
            ("DISAGREE", "emote_disagree", icon::THUMBS_DOWN),
            ("LAUGH", "emote_laugh", icon::SMILEY),
            ("CHEER", "emote_cheer", icon::CONFETTI),
            ("CLAP", "emote_clap", icon::HANDS_CLAPPING),
            ("CRY", "emote_cry", icon::SMILEY_SAD),
            ("ANGRY", "emote_angry", icon::SMILEY_ANGRY),
            ("BORED", "emote_bored", icon::SMILEY_MEH),
            ("GASP", "emote_gasp", icon::SMILEY_NERVOUS),
            ("FLIRT", "emote_flirt", icon::SMILEY_WINK),
            ("GLOAT", "emote_gloat", icon::CROWN),
            ("FAILURE", "emote_failure", icon::SMILEY_X_EYES),
        ],
    ),
    (
        "fun",
        &[
            ("DANCE", "emote_dance", icon::MUSIC_NOTES),
            ("FLEX", "emote_flex", icon::BARBELL),
            ("CHICKEN", "emote_chicken", icon::BIRD),
            ("WHISTLE", "emote_whistle", icon::MUSIC_NOTE),
            ("TAUNT", "emote_taunt", icon::SMILEY_STICKER),
            ("THREATEN", "emote_threaten", icon::SWORD),
            ("RUDE", "emote_rude", icon::HAND_FIST),
            ("BURP", "emote_burp", icon::SMILEY_MELTING),
            ("BLAH", "emote_blah", icon::CHAT_CIRCLE_DOTS),
            ("SMELL", "emote_smell", icon::WIND),
            ("SIT", "emote_sit", icon::ARMCHAIR),
            ("SLEEP", "emote_sleep", icon::MOON_STARS),
            ("LAUNCH", "emote_launch", icon::ROCKET_LAUNCH),
        ],
    ),
];

/// The game's other actions, for canvases: each group with its title's key. An action that is a
/// switch is there once, as its toggle; what has buttons of its own (ship.rs, weaponsview.rs) and
/// the emergency actions are not here.
pub const MORE: [(&str, &[Item]); 7] = [
    (
        "canvas-tap-modes",
        &[
            ("FLIGHT MODE", "v_set_flight_mode", icon::AIRPLANE_TILT),
            ("GUNS MODE", "v_set_guns_mode", icon::CROSSHAIR),
            ("SCAN MODE", "v_set_scan_mode", icon::SCAN),
            ("QUANTUM MODE", "v_set_quantum_mode", icon::ATOM),
            ("MINING MODE", "v_set_mining_mode", icon::HAMMER),
            ("SALVAGE MODE", "v_set_salvage_mode", icon::RECYCLE),
            ("REFUEL MODE", "v_set_refuel_mode", icon::GAS_PUMP),
            (
                "MODE BACK",
                "v_operator_mode_cycle_back",
                icon::CARET_CIRCLE_LEFT,
            ),
            (
                "MODE NEXT",
                "v_operator_mode_cycle_forward",
                icon::CARET_CIRCLE_RIGHT,
            ),
        ],
    ),
    (
        "canvas-tap-ship",
        &[
            ("RADAR PING", "v_invoke_ping", icon::BROADCAST),
            ("HAIL TARGET", "v_target_hail", icon::PHONE_OUTGOING),
            ("NIGHT VISION", "v_light_amplification_toggle", icon::MOON),
            (
                "ADVANCED HUD",
                "v_flight_advanced_hud_toggle",
                icon::GOGGLES,
            ),
            ("VTOL", "v_vtol_toggle", icon::ARROWS_CLOCKWISE),
            ("TRANSFORM", "v_transform_cycle", icon::SHAPES),
            ("PORT LOCKS", "v_toggle_all_portlocks", icon::LOCK_KEY),
            (
                "TURRET 1",
                "v_enter_remote_turret_1",
                icon::NUMBER_CIRCLE_ONE,
            ),
            (
                "TURRET 2",
                "v_enter_remote_turret_2",
                icon::NUMBER_CIRCLE_TWO,
            ),
            (
                "TURRET 3",
                "v_enter_remote_turret_3",
                icon::NUMBER_CIRCLE_THREE,
            ),
        ],
    ),
    (
        "canvas-tap-assists",
        &[
            (
                "DECOUPLED",
                "v_ifcs_vector_decoupling_toggle",
                icon::LINK_BREAK,
            ),
            ("G-SAFE", "v_ifcs_toggle_gforce_safety", icon::SHIELD_CHECK),
            ("ESP", "v_ifcs_toggle_esp", icon::TARGET),
            ("STABILITY", "v_ifcs_stability_toggle", icon::SCALES),
            (
                "GRAVITY COMP",
                "v_ifcs_gravity_compensation_toggle",
                icon::PARACHUTE,
            ),
            ("WIND COMP", "v_ifcs_wind_compensation_toggle", icon::WIND),
            (
                "PROXIMITY",
                "v_ifcs_proximity_assist_toggle",
                icon::ARROWS_IN,
            ),
            ("COMMAND", "v_ifcs_command_toggle", icon::STEERING_WHEEL),
            ("IFCS CORE", "v_ifcs_core_toggle", icon::GEAR_SIX),
            ("SPEED LIMIT", "v_ifcs_speed_limiter_toggle", icon::GAUGE),
            (
                "LIMIT DOWN",
                "v_ifcs_speed_limiter_down",
                icon::MINUS_CIRCLE,
            ),
            ("LIMIT UP", "v_ifcs_speed_limiter_up", icon::PLUS_CIRCLE),
            ("THROTTLE SWAP", "v_ifcs_throttle_swap_mode", icon::SWAP),
            ("THR. STICKY", "v_ifcs_throttle_set_sticky", icon::PUSH_PIN),
            ("THR. NORMAL", "v_ifcs_throttle_set_normal", icon::SLIDERS),
            (
                "RESET MAX G",
                "v_ifcs_reset_gmeter_max",
                icon::ARROW_COUNTER_CLOCKWISE,
            ),
        ],
    ),
    (
        "canvas-tap-scanning",
        &[
            ("SCAN", "v_scanning_trigger_scan", icon::BINOCULARS),
            (
                "FOCUS IN",
                "v_inc_scan_focus_level",
                icon::MAGNIFYING_GLASS_PLUS,
            ),
            (
                "FOCUS OUT",
                "v_dec_scan_focus_level",
                icon::MAGNIFYING_GLASS_MINUS,
            ),
        ],
    ),
    (
        "canvas-tap-mining",
        &[
            ("LASER TYPE", "v_toggle_mining_laser_type", icon::SWAP),
            (
                "MODULE 1",
                "v_mining_use_consumable1",
                icon::NUMBER_CIRCLE_ONE,
            ),
            (
                "MODULE 2",
                "v_mining_use_consumable2",
                icon::NUMBER_CIRCLE_TWO,
            ),
            (
                "MODULE 3",
                "v_mining_use_consumable3",
                icon::NUMBER_CIRCLE_THREE,
            ),
            (
                "PERM. MODULE",
                "v_mining_use_permanent_modifier",
                icon::DIAMOND,
            ),
            (JETTISON, "v_jettison_volatile_cargo", icon::WARNING_OCTAGON),
        ],
    ),
    (
        "canvas-tap-salvage",
        &[
            (
                "ALL HEADS",
                "v_salvage_focus_all_heads",
                icon::SELECTION_ALL,
            ),
            ("LEFT HEAD", "v_salvage_focus_left", icon::ARROW_LEFT),
            ("RIGHT HEAD", "v_salvage_focus_right", icon::ARROW_RIGHT),
            ("FRACTURE", "v_salvage_focus_fracture", icon::ARROWS_SPLIT),
            ("DISINTEGRATE", "v_salvage_focus_disintegrate", icon::FIRE),
            (
                "NEXT MODULE",
                "v_salvage_cycle_modifiers_focused",
                icon::ARROWS_CLOCKWISE,
            ),
            (
                "LEFT MODULE",
                "v_salvage_cycle_modifiers_left",
                icon::CARET_CIRCLE_LEFT,
            ),
            (
                "RIGHT MODULE",
                "v_salvage_cycle_modifiers_right",
                icon::CARET_CIRCLE_RIGHT,
            ),
            (
                "STRUCT. MODULE",
                "v_salvage_cycle_modifiers_structural",
                icon::CUBE_FOCUS,
            ),
            (
                "BEAMS WIDER",
                "v_salvage_increase_beam_spacing",
                icon::ARROWS_OUT,
            ),
            (
                "BEAMS CLOSER",
                "v_salvage_decrease_beam_spacing",
                icon::ARROWS_IN,
            ),
            (
                "BEAM AXIS",
                "v_salvage_toggle_beam_spacing_axis",
                icon::ARROWS_HORIZONTAL,
            ),
            (
                "SALV. GIMBAL",
                "v_salvage_toggle_gimbal_mode",
                icon::CROSSHAIR_SIMPLE,
            ),
            (
                "RESET GIMBAL",
                "v_salvage_reset_gimbal",
                icon::ARROW_COUNTER_CLOCKWISE,
            ),
            (
                "TRACTOR AWAY",
                "tractor_beam_vehicle_increase_distance",
                icon::ARROW_UP,
            ),
            (
                "TRACTOR NEAR",
                "tractor_beam_vehicle_decrease_distance",
                icon::ARROW_DOWN,
            ),
        ],
    ),
    (
        "canvas-tap-tracking",
        &[
            ("FOIP CHANNEL", "foip_cyclechannel", icon::HEADSET),
            ("FOIP SELF", "foip_viewownplayer", icon::VIDEO_CAMERA),
            ("HEAD TRACKING", "headtrack_enabled", icon::USER_FOCUS),
            (
                "RECENTER HEAD",
                "headtrack_recenter_device",
                icon::CROSSHAIR_SIMPLE,
            ),
            ("VR HEADSET", "hmd_toggle", icon::VIRTUAL_REALITY),
            ("RECENTER VR", "hmd_recenter", icon::FRAME_CORNERS),
            ("VR THEATER", "hmd_theater_mode_toggle", icon::FILM_STRIP),
        ],
    ),
];

/// Cannot be taken back: a second tap sends it.
const JETTISON: &str = "JETTISON CARGO";

/// Actions that do their work only while held, and for how long a tap holds them.
const HELD: [(&str, u32); 2] = [
    ("foip_viewownplayer", 3000),
    ("v_scanning_trigger_scan", 2000),
];

/// ScMon wants these confirmed: the tap is, as with the door locks.
const CONFIRMED: [&str; 1] = ["v_toggle_all_portlocks"];

/// What a tap on the tile of `action` sends.
fn body(action: &str) -> serde_json::Value {
    if CONFIRMED.contains(&action) {
        return json!({"confirm": true});
    }
    let hold = HELD.iter().find(|(a, _)| *a == action);
    hold.map_or_else(|| json!({}), |(_, ms)| json!({"hold_ms": ms}))
}

/// An assist the vehicle has: on or off. The game may send one active without enabled.
fn has(a: Assist) -> Option<bool> {
    (a.enabled || a.active).then_some(a.active)
}

/// Only for somebody in a vehicle; the game lists them on foot too.
fn of_a_vehicle(action: &str) -> bool {
    action != "v_starmap"
        && (action.starts_with("v_") || action.starts_with("tractor_beam_vehicle"))
}

/// The tile that sends this action.
pub fn item(action: &str) -> Option<Item> {
    let emotes = EMOTES.iter().flat_map(|(_, l)| l.iter());
    CHARACTER
        .iter()
        .chain(emotes)
        .chain(MORE.iter().flat_map(|(_, l)| l.iter()))
        .find(|(_, a, _)| *a == action)
        .copied()
}

/// Emote tiles per row.
const PER_ROW: usize = 9;

impl CoPilot {
    /// Whether the game takes `action` now (ScMon writable, the catalog lists it).
    pub(crate) fn can(&self, action: &str) -> bool {
        self.writable()
            && self
                .game_actions
                .as_ref()
                .is_some_and(|l| l.iter().any(|a| a.name == action))
    }

    /// Whether what this action switches is on; `None` where the game does not say.
    fn lit(&self, action: &str) -> Option<bool> {
        let out = |d: Option<Deployment>| d.and_then(Deployment::is_out);
        let gear = || self.fresh::<LandingGear>("vehicle/landing-gear");
        let mode = |m: OperatorMode| {
            let p = self.fresh::<Player>("player")?;
            Some(p.operator_mode? == m)
        };
        let assist = |of: fn(&Assists) -> Option<Assist>| {
            let a = self.fresh::<Assists>("vehicle/flight/assists")?;
            of(&a).and_then(has)
        };
        match action {
            "v_set_flight_mode" => mode(OperatorMode::Flight),
            "v_set_guns_mode" => mode(OperatorMode::Combat),
            "v_set_scan_mode" => mode(OperatorMode::Scanning),
            "v_set_quantum_mode" => mode(OperatorMode::QuantumNavigation),
            "v_set_mining_mode" => mode(OperatorMode::Mining),
            "v_set_salvage_mode" => mode(OperatorMode::Salvage),
            "v_set_refuel_mode" => mode(OperatorMode::Refuel),
            "v_light_amplification_toggle" => Some(self.fresh::<Hud>("vehicle/hud")?.night_vision),
            "v_flight_advanced_hud_toggle" => {
                let hud = self.fresh::<Hud>("vehicle/hud")?;
                let m = self.fresh::<MasterMode>("vehicle/master-mode")?;
                Some(match m.mode {
                    MasterModeKind::Nav => hud.advanced_nav,
                    _ => hud.advanced_scm,
                })
            }
            "v_vtol_toggle" => out(gear()?.vtol),
            "v_transform_cycle" => out(gear()?.transformation),
            "v_ifcs_vector_decoupling_toggle" => assist(|a| a.coupled).map(|on| !on),
            "v_ifcs_toggle_gforce_safety" => assist(|a| a.g_safe),
            "v_ifcs_toggle_esp" => assist(|a| a.esp),
            "v_ifcs_stability_toggle" => assist(|a| a.stability),
            "v_ifcs_gravity_compensation_toggle" => assist(|a| a.gravity_compensation),
            "v_ifcs_wind_compensation_toggle" => assist(|a| a.wind_compensation),
            "v_ifcs_proximity_assist_toggle" => assist(|a| a.proximity_assist),
            "v_ifcs_command_toggle" => assist(|a| a.command_behaviour),
            "v_ifcs_core_toggle" => assist(|a| a.core),
            "v_ifcs_speed_limiter_toggle" => assist(|a| a.speed_limiter),
            _ => None,
        }
    }

    /// One tile: the icon large, the caption under it; a tap sends the action.
    pub(crate) fn icon_tile(&self, ui: &mut egui::Ui, r: Rect, item: Item, todo: &mut Vec<Do>) {
        let (label, action, glyph) = item;
        let can = self.can(action) && (!of_a_vehicle(action) || self.aboard());
        let lit = can && self.lit(action) == Some(true);
        let sure = (action == "v_jettison_volatile_cargo").then(|| self.danger_of(label));
        if sure.is_some_and(|s| s != Danger::Safe) {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        let armed = sure.is_some_and(|s| s != Danger::Safe);
        let resp = ui.interact(
            r,
            ui.scope_id().with(("tile", action)),
            if can { Sense::click() } else { Sense::hover() },
        );
        let p = ui.painter();
        let down = resp.is_pointer_button_down_on();
        let hot = can && (resp.hovered() || down);
        p.skin_fill(
            r,
            6.0,
            if down {
                col::glow().gamma_multiply(0.22)
            } else if armed {
                col::bad().gamma_multiply(0.25)
            } else if hot || lit {
                col::glow().gamma_multiply(if lit { 0.16 } else { 0.1 })
            } else {
                col::panel_2()
            },
        );
        p.skin_frame(
            r,
            6.0,
            Stroke::new(
                if hot || lit { 2.0 } else { 1.0 },
                if sure.is_some() && can {
                    col::bad()
                } else if hot || lit {
                    col::glow()
                } else if can {
                    col::line_strong()
                } else {
                    col::line()
                },
            ),
            StrokeKind::Inside,
        );
        let size = (r.height() * 0.36).min(r.width() * 0.4);
        let dim = |c: egui::Color32| if can { c } else { c.gamma_multiply(0.35) };
        p.text(
            pos2(r.center().x, r.top() + r.height() * 0.42),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(size),
            dim(if sure.is_some() {
                col::bad()
            } else if hot || lit {
                col::glow()
            } else {
                col::text()
            }),
        );
        p.text(
            pos2(r.center().x, r.bottom() - r.height() * 0.17),
            Align2::CENTER_CENTER,
            if armed { "TAP AGAIN" } else { label },
            FontId::proportional(
                (r.height() * 0.12)
                    .min(r.width() / (label.chars().count() as f32 * 0.72))
                    .clamp(7.0, 14.0),
            ),
            dim(if hot || lit {
                col::text()
            } else {
                col::muted()
            }),
        );
        let tip = if can {
            action.to_string()
        } else if !self.writable() {
            self.readonly_tip()
        } else {
            self.tr("not-available")
        };
        if resp.on_hover_text(tip).clicked() && can {
            match sure {
                Some(Danger::Safe) => todo.push(Do::Arm(label)),
                Some(Danger::Settling) => {}
                _ => todo.push(Do::Post(
                    label,
                    format!("player/actions/{action}"),
                    body(action),
                )),
            }
        }
    }

    /// CHARACTER: the player's own actions in one row.
    pub fn character_actions(&self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        cell_card(ui, "CHARACTER", col::accent(), |ui| {
            let r = ui.available_rect_before_wrap();
            ui.allocate_rect(r, Sense::hover());
            let gap = 12.0;
            let n = CHARACTER.len() as f32;
            let w = (r.width() - gap * (n - 1.0)) / n;
            for (i, item) in CHARACTER.into_iter().enumerate() {
                let b = Rect::from_min_size(
                    pos2(r.left() + i as f32 * (w + gap), r.top()),
                    vec2(w, r.height()),
                );
                self.icon_tile(ui, b, item, todo);
            }
        });
    }

    /// EMOTES: in their groups, nine to a row.
    pub fn emotes(&self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        cell_card(ui, "EMOTES", col::accent(), |ui| {
            let r = ui.available_rect_before_wrap();
            ui.allocate_rect(r, Sense::hover());
            let gap = 10.0;
            let cap_h = 22.0;
            let rows: usize = EMOTES.iter().map(|(_, l)| l.len().div_ceil(PER_ROW)).sum();
            let groups = EMOTES.len() as f32;
            let w = (r.width() - gap * (PER_ROW as f32 - 1.0)) / PER_ROW as f32;
            let h = ((r.height() - groups * cap_h - (rows as f32 - 1.0) * gap - groups * 6.0)
                / rows as f32)
                .clamp(30.0, w * 0.9);
            let mut y = r.top();
            for (title, items) in EMOTES {
                let p = ui.painter();
                let g = p.layout_no_wrap(
                    sc_ui::spaced(title),
                    FontId::proportional(10.0),
                    col::muted(),
                );
                let mid = y + cap_h / 2.0 - 3.0;
                p.line_segment(
                    [
                        pos2(r.left() + g.size().x + 10.0, mid),
                        pos2(r.right(), mid),
                    ],
                    Stroke::new(1.0, col::line()),
                );
                p.galley(pos2(r.left(), mid - g.size().y / 2.0), g, col::muted());
                y += cap_h;
                for (i, item) in items.iter().enumerate() {
                    let b = Rect::from_min_size(
                        pos2(
                            r.left() + (i % PER_ROW) as f32 * (w + gap),
                            y + (i / PER_ROW) as f32 * (h + gap),
                        ),
                        vec2(w, h),
                    );
                    self.icon_tile(ui, b, *item, todo);
                }
                y += items.len().div_ceil(PER_ROW) as f32 * (h + gap) + 6.0;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What ScMon's list of the game's actions (5.0.205) has beside on and off of one switch, the
    /// ship's own buttons, the weapon settings and the emergency actions, is on a tile.
    #[test]
    fn every_other_action_once() {
        let mut all: Vec<&str> = MORE
            .iter()
            .flat_map(|(_, l)| l.iter().map(|i| i.1))
            .collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!((n, all.len()), (67, 67));
        assert!(all.iter().all(|a| item(a).is_some_and(|i| i.1 == *a)));
        assert!(HELD.iter().all(|(a, _)| all.contains(a)));
        assert!(
            !all.iter()
                .any(|a| a.contains("eject") || a.contains("destruct"))
        );
        assert!(of_a_vehicle("v_vtol_toggle") && !of_a_vehicle("v_starmap"));
        assert!(!of_a_vehicle("hmd_toggle") && !of_a_vehicle("visor_wipe"));
    }

    #[test]
    fn what_a_tap_sends() {
        assert_eq!(body("v_toggle_all_portlocks"), json!({"confirm": true}));
        assert_eq!(body("foip_viewownplayer"), json!({"hold_ms": 3000}));
        assert_eq!(body("v_vtol_toggle"), json!({}));
    }

    #[test]
    fn an_assist_the_vehicle_has_not_is_neither_on_nor_off() {
        let is = |enabled, active| has(Assist { enabled, active });
        assert_eq!(is(false, false), None);
        assert_eq!(
            (is(true, false), is(false, true)),
            (Some(false), Some(true))
        );
    }

    #[test]
    fn every_emote_once() {
        let mut names: Vec<&str> = EMOTES
            .iter()
            .flat_map(|(_, l)| l.iter().map(|i| i.1))
            .collect();
        assert_eq!(names.len(), 34);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 34);
        assert!(names.iter().all(|n| n.starts_with("emote_")));
    }
}
