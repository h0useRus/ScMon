//! INTERACTION panel: CHARACTER (mobiGlas, inventory, helmet, visor, flashlight, starmap) and
//! EMOTES, each a tile with its own preview icon that sends the game's action on a tap. A tile
//! works only when the game's action catalog lists its action; the game reports no state for
//! any of them (a helmet on or off), so none is lit. Actions only on a deliberate tap.

use egui::{Align2, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col, icon};
use serde_json::json;

use crate::app::{CoPilot, cell_card};
use crate::ship::Do;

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

/// The tile that sends this action.
pub fn item(action: &str) -> Option<Item> {
    let emotes = EMOTES.iter().flat_map(|(_, l)| l.iter());
    CHARACTER
        .iter()
        .chain(emotes)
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

    /// One tile: the icon large, the caption under it; a tap sends the action.
    pub(crate) fn icon_tile(&self, ui: &mut egui::Ui, r: Rect, item: Item, todo: &mut Vec<Do>) {
        let (label, action, glyph) = item;
        let can = self.can(action);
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
            } else if hot {
                col::glow().gamma_multiply(0.1)
            } else {
                col::panel_2()
            },
        );
        p.skin_frame(
            r,
            6.0,
            Stroke::new(
                if hot { 2.0 } else { 1.0 },
                if hot {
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
            dim(if hot { col::glow() } else { col::text() }),
        );
        p.text(
            pos2(r.center().x, r.bottom() - r.height() * 0.17),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional((r.height() * 0.12).clamp(9.0, 14.0)),
            dim(if hot { col::text() } else { col::muted() }),
        );
        let tip = if can {
            action.to_string()
        } else if !self.writable() {
            self.readonly_tip()
        } else {
            self.tr("not-available")
        };
        if resp.on_hover_text(tip).clicked() && can {
            todo.push(Do::Post(
                label,
                format!("player/actions/{action}"),
                json!({}),
            ));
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
