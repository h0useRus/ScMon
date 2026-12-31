//! The journal (on the PLAYER page) and the character's names and numbers as text.

use egui::{Color32, RichText};
use sc_ui::{col, icon};
use scmon_model::*;

use crate::app::CoPilot;
use crate::ship::Do;

/// What the journal's filter shows or hides together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JournalType {
    Life,
    Vehicle,
    Quantum,
    Contract,
    Mode,
    Link,
}

impl JournalType {
    pub const ALL: [JournalType; 6] = [
        JournalType::Life,
        JournalType::Vehicle,
        JournalType::Quantum,
        JournalType::Contract,
        JournalType::Mode,
        JournalType::Link,
    ];

    /// Its name in the settings and (with `journal-type-`) of its caption.
    pub fn id(self) -> &'static str {
        match self {
            JournalType::Life => "life",
            JournalType::Vehicle => "vehicle",
            JournalType::Quantum => "quantum",
            JournalType::Contract => "contract",
            JournalType::Mode => "mode",
            JournalType::Link => "link",
        }
    }

    /// Whether the filter (the ids of the types not shown) hides it.
    pub fn hidden(self, filter: &std::collections::BTreeSet<String>) -> bool {
        filter.contains(self.id())
    }

    pub fn of(k: EventKind) -> Self {
        use EventKind::*;
        match k {
            ActorSpawn | ActorRespawn | ActorDowned | ActorDead | Death => JournalType::Life,
            ActorEnterSeat | ActorLeaveSeat | VehicleChanged | VehicleLeft | OnFoot | ShipPilot
            | ShipGunner | VehicleDriver | VehicleGunner | ShipCrew | VehicleCrew => {
                JournalType::Vehicle
            }
            QuantumStarted | QuantumArrived | QuantumInterrupted => JournalType::Quantum,
            ContractChanged | ObjectiveChanged => JournalType::Contract,
            MasterModeChanged => JournalType::Mode,
            TelemetryConnected | TelemetryLost => JournalType::Link,
        }
    }
}

impl CoPilot {
    /// The text of a place or a group of them; one that this version does not know is named as sent.
    pub(crate) fn place_name(&self, name: &str) -> String {
        let key = format!("place-{}", name.replace('_', "-"));
        let text = self.tr(&key);
        if text != key {
            return text;
        }
        let text = name.replace('_', " ");
        let mut rest = text.chars();
        let first = rest.next().map(|c| c.to_uppercase().to_string());
        first.unwrap_or_default() + rest.as_str()
    }

    pub(crate) fn part_name(&self, part: BodyPart) -> String {
        self.tr(&format!("part-{}", part.key().replace('_', "-")))
    }

    pub(crate) fn injury_name(&self, injury: Injury) -> String {
        self.tr(match injury {
            Injury::None => "injury-none",
            Injury::Minor => "injury-minor",
            Injury::Moderate => "injury-moderate",
            Injury::Severe => "injury-severe",
        })
    }

    /// The journal's filter: a button that opens the types with a tick box each; it stays open
    /// while ticking. Lit while something is hidden.
    fn journal_filter(&self, ui: &mut egui::Ui, z: f32, todo: &mut Vec<Do>) {
        let hidden = &self.settings.journal_hidden;
        let filtering = JournalType::ALL.iter().any(|t| t.hidden(hidden));
        let color = if filtering {
            col::accent()
        } else {
            col::text()
        };
        let button = egui::Button::new(
            RichText::new(format!("{} {}", icon::FUNNEL, icon::CARET_DOWN))
                .size(11.0 * z)
                .color(color),
        );
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let (r, _) = egui::containers::menu::MenuButton::from_button(button)
            .config(config)
            .ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = if crate::MOBILE { 16.0 } else { 8.0 };
                for t in JournalType::ALL {
                    let mut on = !t.hidden(hidden);
                    let caption = self.tr(&format!("journal-type-{}", t.id()));
                    if sc_ui::tick(ui, &mut on, &caption, col::text()).changed() {
                        todo.push(Do::ShowJournal(t, on));
                    }
                }
            });
        r.on_hover_text(self.tr("journal-filter"));
    }

    /// The journal's entries (each with its X) under a row with the filter and CLEAR, and
    /// `caption` on the left of that row when given; text sizes scaled by `z`. Changes go
    /// through `todo`.
    pub fn journal_list(
        &self,
        ui: &mut egui::Ui,
        caption: Option<&str>,
        z: f32,
        todo: &mut Vec<Do>,
    ) {
        let left: Vec<&GameEvent> = self
            .live
            .events
            .iter()
            .filter(|e| {
                // Getting in and out is told by its own events.
                !e.kind.is_place()
                    && e.at_unix_ms > self.cleared_at_ms
                    && !self.dismissed.contains(&(e.seq, e.at_unix_ms))
            })
            .collect();
        let hidden = &self.settings.journal_hidden;
        let shown: Vec<GameEvent> = left
            .iter()
            .filter(|e| !JournalType::of(e.kind).hidden(hidden))
            .map(|e| (*e).clone())
            .collect();
        // The last five.
        let mut events = collapse(&shown);
        events.truncate(JOURNAL_SHOWN);
        ui.horizontal(|ui| {
            if let Some(c) = caption {
                ui.label(
                    RichText::new(sc_ui::spaced(c))
                        .size(11.0 * z)
                        .color(col::muted()),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(RichText::new(self.tr("clear").to_uppercase()).size(11.0 * z))
                    .clicked()
                {
                    todo.push(Do::ClearJournal);
                }
                self.journal_filter(ui, z, todo);
            });
        });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if events.is_empty() {
                    let why = if left.is_empty() {
                        "journal-empty"
                    } else {
                        "journal-all-hidden"
                    };
                    ui.label(
                        RichText::new(self.tr(why))
                            .size(13.0 * z)
                            .color(col::muted()),
                    );
                }
                for (e, same) in &events {
                    let (glyph, color) = event_look(e.kind);
                    egui::Frame::new()
                        .fill(sc_ui::col::panel_2())
                        .stroke(egui::Stroke::new(1.0, col::line()))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new(glyph).color(color).size(16.0 * z));
                                // The close button first, on the right: the text wraps in
                                // what is left and never runs under it.
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Min),
                                    |ui| {
                                        if ui.button(icon::X).clicked() {
                                            todo.push(Do::Dismiss(same.clone()));
                                        }
                                        ui.vertical(|ui| {
                                            let kind = self.tr(&format!("ev-{}", kind_key(e.kind)));
                                            let mut text = match &e.detail {
                                                Some(d) => format!("{kind} : {d}"),
                                                None => kind,
                                            };
                                            if same.len() > 1 {
                                                text = format!("{text}  ×{}", same.len());
                                            }
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(text)
                                                        .color(col::text())
                                                        .strong()
                                                        .size(12.5 * z),
                                                )
                                                .wrap(),
                                            );
                                            ui.label(
                                                RichText::new(clock(e.at_unix_ms))
                                                    .color(col::muted())
                                                    .size(10.5 * z),
                                            );
                                        });
                                    },
                                );
                            });
                        });
                    ui.add_space(3.0);
                }
            });
    }
}

/// Digits in groups of three with the language's separator: `10,916,625` (en),
/// `10 916 625` (ru and others, a no-break space).
pub fn group(n: i64, lang: &str) -> String {
    let sep = if lang.starts_with("en") {
        ','
    } else {
        '\u{a0}'
    };
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Unix ms now.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// A time (Unix ms) as seconds since 1970 of the local wall clock.
pub fn local_secs(ms: i64) -> i64 {
    crate::platform::local_secs(ms.div_euclid(1000))
}

pub fn clock(ms: i64) -> String {
    let t = local_secs(ms).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60)
}

fn kind_key(k: EventKind) -> String {
    serde_json::to_value(k)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.replace('_', "-")))
        .unwrap_or_default()
}

fn event_look(k: EventKind) -> (&'static str, Color32) {
    use EventKind::*;
    match k {
        ActorDead | Death | ActorDowned => (icon::SKULL, col::bad()),
        ActorSpawn | ActorRespawn => (icon::USER_PLUS, col::ok()),
        ActorEnterSeat | VehicleChanged => (icon::AIRPLANE_TILT, col::glow()),
        ActorLeaveSeat | VehicleLeft => (icon::SIGN_OUT, col::muted()),
        QuantumStarted | QuantumArrived => (icon::LIGHTNING, col::glow()),
        QuantumInterrupted => (icon::LIGHTNING, col::bad()),
        ContractChanged | ObjectiveChanged => (icon::CHECK, col::ok()),
        MasterModeChanged => (icon::SWAP, col::accent()),
        TelemetryConnected => (icon::PLUGS_CONNECTED, col::ok()),
        TelemetryLost => (icon::PLUGS, col::warn()),
        OnFoot | ShipPilot | ShipGunner | VehicleDriver | VehicleGunner | ShipCrew
        | VehicleCrew => (icon::LIGHTNING, col::muted()),
    }
}

/// Journal entries shown, newest first.
pub const JOURNAL_SHOWN: usize = 5;

/// The journal without repeats: an event the same as the one before it (kind and detail) joins
/// it, shown once with a count. Newest first, the newest of a run shown; with every
/// (seq, time) of the run for closing it.
pub fn collapse(events: &[GameEvent]) -> Vec<(GameEvent, Vec<(u64, i64)>)> {
    let mut out: Vec<(GameEvent, Vec<(u64, i64)>)> = Vec::new();
    for e in events {
        match out.last_mut() {
            Some((last, same)) if last.kind == e.kind && last.detail == e.detail => {
                same.push((e.seq, e.at_unix_ms));
            }
            _ => out.push((e.clone(), vec![(e.seq, e.at_unix_ms)])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_wall_clock_is_the_systems() {
        let now = super::local_secs(super::now_ms()).rem_euclid(86_400);
        let (h, m, s) = crate::platform::local_time();
        let clock = i64::from(h) * 3600 + i64::from(m) * 60 + i64::from(s);
        assert!((clock - now).rem_euclid(86_400) <= 2, "{clock} {now}");
        // Whole quarters of an hour, in every season.
        for month in 0..12 {
            let at = 1_780_000_000 + month * 30 * 86_400;
            let ahead = crate::platform::local_secs(at) - at;
            assert!(ahead % 900 == 0 && ahead.abs() <= 14 * 3600, "{ahead}");
        }
    }

    #[test]
    fn journal_types_have_their_own_ids() {
        use super::JournalType;

        let ids: std::collections::BTreeSet<_> = JournalType::ALL.iter().map(|t| t.id()).collect();
        assert_eq!(ids.len(), JournalType::ALL.len());
    }

    #[test]
    fn journal_repeats_collapse() {
        use scmon_model::{EventKind, EventSource, GameEvent};
        let ev = |seq, kind, d: &str| GameEvent {
            seq,
            at_unix_ms: seq as i64 * 1000,
            kind,
            source: EventSource::Derived,
            detail: Some(d.into()),
        };
        // Newest first.
        let list = [
            ev(5, EventKind::VehicleChanged, "Corsair"),
            ev(4, EventKind::VehicleChanged, "Corsair"),
            ev(3, EventKind::VehicleLeft, ""),
            ev(2, EventKind::VehicleChanged, "Corsair"),
            ev(1, EventKind::VehicleChanged, "Cutlass"),
        ];
        let c = super::collapse(&list);
        assert_eq!(c.len(), 4);
        assert_eq!(c[0].0.seq, 5);
        assert_eq!(c[0].1, vec![(5, 5000), (4, 4000)]);
        assert_eq!(
            c[2].1.len(),
            1,
            "the same ship after leaving it is a new entry"
        );
    }
}
