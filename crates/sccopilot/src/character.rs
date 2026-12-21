//! CHARACTER: conditions, journal, vitals, biometrics, environment, post and wallet.

use egui::{Color32, RichText, vec2};
use sc_ui::{ACCENT, BAD, GLOW, LINE, MUTED, OK, TEXT, WARN, icon, level_color};
use scmon_model::*;

use crate::app::{CoPilot, cell_card};
use crate::widgets as w;

fn pct(r: Option<f32>) -> String {
    r.map_or("—".into(), |r| format!("{:.0}", r * 100.0))
}

impl CoPilot {
    /// CHARACTER blocks: conditions, journal, health, pulse, body temperature, biometrics and the
    /// small cards (`small_card`).
    pub fn conditions_block(&mut self, ui: &mut egui::Ui) {
        let vit = self.live.data::<Vitals>("player/vitals");
        let env = self.live.data::<Environment>("player/environment");
        self.conditions(ui, vit.as_ref(), env.as_ref());
    }

    pub fn health_block(&mut self, ui: &mut egui::Ui) {
        let vit = self.live.data::<Vitals>("player/vitals");
        let h = vit.as_ref().and_then(|v| v.health).and_then(|g| g.ratio);
        cell_card(ui, &self.tr("health"), BAD, |ui| {
            let size = (ui.available_height() - 30.0).max(40.0);
            w::arc_gauge(ui, size, h, h.map_or(MUTED, level_color), icon::PLUS);
            w::value(ui, &pct(h), "%", TEXT);
        });
    }

    pub fn pulse_block(&mut self, ui: &mut egui::Ui) {
        let vit = self.live.data::<Vitals>("player/vitals");
        let t = ui.input(|i| i.time);
        let bpm = vit.as_ref().map(|v| v.heart_rate_bpm);
        cell_card(ui, &self.tr("pulse"), ACCENT, |ui| {
            let size = (ui.available_height() - 30.0).max(30.0);
            match bpm {
                Some(b) => w::ecg(ui, size, &[], b, t),
                None => w::icon_tile(ui, size, icon::HEARTBEAT, MUTED),
            }
            w::value(
                ui,
                &bpm.map_or("—".into(), |b| format!("{b:.0}")),
                "bpm",
                TEXT,
            );
        });
    }

    pub fn body_temp_block(&mut self, ui: &mut egui::Ui) {
        let vit = self.live.data::<Vitals>("player/vitals");
        let temp = vit.as_ref().and_then(|v| v.body_temperature_c);
        cell_card(ui, &self.tr("body-temp"), ACCENT, |ui| {
            let size = (ui.available_height() - 36.0).max(30.0);
            // 30..42 °C scale.
            let r = temp.map(|g| ((g.current - 30.0) / 12.0).clamp(0.0, 1.0));
            let c = temp.map_or(MUTED, |g| {
                if !(35.0..=38.5).contains(&g.current) {
                    WARN
                } else {
                    GLOW
                }
            });
            w::thermometer(ui, size, r, c);
            w::value(
                ui,
                &temp.map_or("—".into(), |g| format!("{:.0}", g.current)),
                "°C",
                TEXT,
            );
        });
    }

    pub fn biometrics_block(&mut self, ui: &mut egui::Ui) {
        let vit = self.live.data::<Vitals>("player/vitals");
        let t = ui.input(|i| i.time);
        let health = vit.as_ref().and_then(|v| v.health).and_then(|g| g.ratio);
        let bpm = vit.as_ref().map_or(70.0, |v| v.heart_rate_bpm);
        cell_card(ui, &self.tr("biometrics"), ACCENT, |ui| {
            let size = (ui.available_height() - 50.0).max(120.0);
            let injuries = vit.as_ref().and_then(|v| v.injuries.as_ref());
            let (resp, part) = w::body_figure(ui, size, health, injuries, bpm, t);
            if let Some(part) = part {
                let state = match injuries {
                    Some(i) => self.injury_name(i.get(part)),
                    None => self.tr("injury-unknown"),
                };
                resp.on_hover_text(format!("{} — {state}", self.part_name(part)));
            }
            ui.columns(3, |c| {
                let temp = vit
                    .as_ref()
                    .and_then(|v| v.body_temperature_c)
                    .map(|g| g.current);
                for (i, (k, v)) in [
                    (self.tr("health"), format!("{} %", pct(health))),
                    (
                        self.tr("pulse"),
                        vit.as_ref()
                            .map_or("—".into(), |v| format!("{:.0} bpm", v.heart_rate_bpm)),
                    ),
                    (
                        self.tr("temp"),
                        temp.map_or("—".into(), |t| format!("{t:.0} °C")),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    c[i].vertical_centered(|ui| {
                        ui.label(RichText::new(k.to_uppercase()).size(9.5).color(MUTED));
                        ui.label(RichText::new(v).size(12.0).color(TEXT).strong());
                    });
                }
            });
        });
    }

    /// One of the twelve small cards (hydration .. balance), by index.
    pub fn small_block(&mut self, ui: &mut egui::Ui, i: usize) {
        let vit = self.live.data::<Vitals>("player/vitals");
        let env = self.live.data::<Environment>("player/environment");
        let player = self.live.data::<Player>("player");
        self.small_card(ui, i, vit.as_ref(), env.as_ref(), player.as_ref());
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

    fn conditions(&self, ui: &mut egui::Ui, vit: Option<&Vitals>, env: Option<&Environment>) {
        cell_card(ui, &self.tr("conditions"), ACCENT, |ui| {
            let mut items: Vec<(&str, String, String, Color32)> = Vec::new();
            if let Some(v) = vit {
                let low = |g: Option<Gauge>| g.and_then(|g| g.ratio).filter(|r| *r < 0.4);
                if let Some(r) = low(v.thirst) {
                    items.push((
                        icon::DROP,
                        self.tr("cond-thirst"),
                        format!("{:.0} %", r * 100.0),
                        WARN,
                    ));
                }
                if let Some(r) = low(v.hunger) {
                    items.push((
                        icon::FORK_KNIFE,
                        self.tr("cond-hunger"),
                        format!("{:.0} %", r * 100.0),
                        WARN,
                    ));
                }
                if let Some(r) = low(v.oxygen) {
                    items.push((
                        icon::WIND,
                        self.tr("cond-oxygen"),
                        format!("{:.0} %", r * 100.0),
                        BAD,
                    ));
                }
                if let Some(r) = v.health.and_then(|g| g.ratio).filter(|r| *r < 0.5) {
                    items.push((
                        icon::FIRST_AID,
                        self.tr("cond-injured"),
                        format!("{:.0} %", r * 100.0),
                        if r < 0.25 { BAD } else { WARN },
                    ));
                }
                if let Some(parts) = &v.injuries {
                    for part in BodyPart::ALL {
                        let injury = parts.get(part);
                        if let Some(c) = w::injury_color(injury) {
                            items.push((
                                icon::BANDAIDS,
                                self.part_name(part),
                                self.injury_name(injury),
                                c,
                            ));
                        }
                    }
                }
                if v.intoxication_level > 0 {
                    items.push((
                        icon::PILL,
                        self.tr("cond-intox"),
                        v.intoxication_level.to_string(),
                        WARN,
                    ));
                }
                if let Some(t) = v.body_temperature_c.map(|g| g.current) {
                    if t > 38.5 {
                        items.push((
                            icon::THERMOMETER_HOT,
                            self.tr("cond-hot"),
                            format!("{t:.1} °C"),
                            WARN,
                        ));
                    } else if t > 0.0 && t < 35.0 {
                        items.push((
                            icon::THERMOMETER_COLD,
                            self.tr("cond-cold"),
                            format!("{t:.1} °C"),
                            WARN,
                        ));
                    }
                }
            }
            if let Some(e) = env {
                if e.radiation_rate > 0.05 {
                    items.push((
                        icon::RADIOACTIVE,
                        self.tr("cond-radiation"),
                        format!("{:.2} R/s", e.radiation_rate),
                        WARN,
                    ));
                }
                if !e.breathable {
                    items.push((icon::MASK_SAD, self.tr("cond-no-air"), String::new(), MUTED));
                }
            }
            if items.is_empty() {
                ui.label(RichText::new(self.tr("cond-none")).color(MUTED));
            }
            for (glyph, name, value, color) in items {
                egui::Frame::new()
                    .fill(color.gamma_multiply(0.06))
                    .stroke(egui::Stroke::new(1.0, LINE))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(vec2(2.0, 18.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 0.0, color);
                            ui.label(RichText::new(glyph).color(color).size(15.0));
                            ui.label(RichText::new(name).color(TEXT).strong());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(RichText::new(value).color(color).strong());
                                },
                            );
                        });
                    });
                ui.add_space(4.0);
            }
        });
    }

    pub fn journal(&mut self, ui: &mut egui::Ui) {
        let title = self.tr("journal");
        let clear = self.tr("clear");
        let mut remove = None;
        let mut clear_all = false;
        let shown: Vec<GameEvent> = self
            .live
            .events
            .iter()
            .filter(|e| {
                e.at_unix_ms > self.cleared_at_ms
                    && !self.dismissed.contains(&(e.seq, e.at_unix_ms))
            })
            .cloned()
            .collect();
        let events = collapse(&shown);
        cell_card(ui, &title, ACCENT, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new(clear.to_uppercase()).size(11.0))
                        .clicked()
                    {
                        clear_all = true;
                    }
                });
            });
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if events.is_empty() {
                        ui.label(RichText::new(self.tr("journal-empty")).color(MUTED));
                    }
                    for (e, same) in &events {
                        let (glyph, color) = event_look(e.kind);
                        egui::Frame::new()
                            .fill(sc_ui::PANEL_2)
                            .stroke(egui::Stroke::new(1.0, LINE))
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(glyph).color(color).size(16.0));
                                    ui.vertical(|ui| {
                                        let kind = self.tr(&format!("ev-{}", kind_key(e.kind)));
                                        let mut text = match &e.detail {
                                            Some(d) => format!("{kind} : {d}"),
                                            None => kind,
                                        };
                                        if same.len() > 1 {
                                            text = format!("{text}  ×{}", same.len());
                                        }
                                        ui.label(
                                            RichText::new(text).color(TEXT).strong().size(12.5),
                                        );
                                        ui.label(
                                            RichText::new(clock(e.at_unix_ms))
                                                .color(MUTED)
                                                .size(10.5),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.button(icon::X).clicked() {
                                                remove = Some(same.clone());
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(3.0);
                    }
                });
        });
        if let Some(s) = remove {
            self.dismissed.extend(s);
        }
        if clear_all {
            self.cleared_at_ms = self.live.events.front().map_or(0, |e| e.at_unix_ms);
        }
    }

    fn small_card(
        &self,
        ui: &mut egui::Ui,
        i: usize,
        vit: Option<&Vitals>,
        env: Option<&Environment>,
        player: Option<&Player>,
    ) {
        let size = |ui: &egui::Ui| (ui.available_height() - 32.0).max(36.0);
        let ratio = |g: Option<Gauge>| g.and_then(|g| g.ratio);
        match i {
            0 => {
                let r = ratio(vit.and_then(|v| v.thirst));
                cell_card(ui, &self.tr("hydration"), WARN, |ui| {
                    w::arc_gauge(ui, size(ui), r, r.map_or(MUTED, level_color), icon::DROP);
                    w::value(ui, &pct(r), "%", r.map_or(TEXT, level_color));
                });
            }
            1 => {
                let r = ratio(vit.and_then(|v| v.oxygen));
                cell_card(ui, &self.tr("oxygen"), ACCENT, |ui| {
                    w::text_icon(
                        ui,
                        size(ui),
                        "O₂",
                        r,
                        r.map_or(MUTED, |r| if r < 0.25 { BAD } else { GLOW }),
                    );
                    w::value(ui, &pct(r), "%", TEXT);
                });
            }
            2 => {
                let loco = player.map(|p| p.locomotion);
                let (glyph, key) = match loco {
                    Some(Locomotion::Seated) => (icon::ARMCHAIR, "loco-seated"),
                    Some(Locomotion::Eva) => (icon::PERSON_SIMPLE_SWIM, "loco-eva"),
                    Some(Locomotion::OnFoot) => (icon::PERSON_SIMPLE_WALK, "loco-on-foot"),
                    _ => (icon::QUESTION, "unknown"),
                };
                cell_card(ui, &self.tr("locomotion"), ACCENT, |ui| {
                    w::icon_tile(
                        ui,
                        size(ui),
                        glyph,
                        if loco.is_some() { GLOW } else { MUTED },
                    );
                    w::value(ui, &self.tr(key), "", TEXT);
                });
            }
            3 => {
                let g = vit.map(|v| v.gravity_g);
                cell_card(ui, &self.tr("gravity"), ACCENT, |ui| {
                    w::icon_tile(
                        ui,
                        size(ui),
                        icon::ARROW_LINE_DOWN,
                        if g.is_some() { GLOW } else { MUTED },
                    );
                    w::value(ui, &g.map_or("—".into(), |g| format!("{g:.2}")), "G", TEXT);
                });
            }
            4 => {
                let r = ratio(vit.and_then(|v| v.hunger));
                cell_card(ui, &self.tr("nutrition"), ACCENT, |ui| {
                    w::arc_gauge(
                        ui,
                        size(ui),
                        r,
                        r.map_or(MUTED, level_color),
                        icon::FORK_KNIFE,
                    );
                    w::value(ui, &pct(r), "%", TEXT);
                });
            }
            5 => {
                let b = env.map(|e| e.breathable);
                cell_card(ui, &self.tr("atmosphere"), ACCENT, |ui| {
                    let c = match b {
                        Some(true) => OK,
                        Some(false) => BAD,
                        None => MUTED,
                    };
                    w::icon_tile(ui, size(ui), icon::WIND, c);
                    let text = match b {
                        Some(true) => self.tr("breathable"),
                        Some(false) => self.tr("not-breathable"),
                        None => "—".into(),
                    };
                    w::value(ui, &text, "", c);
                });
            }
            6 => {
                let pr = vit.map(|v| v.pressure);
                cell_card(ui, &self.tr("pressure"), ACCENT, |ui| {
                    // 0..2000 hPa, 1013 in the middle.
                    let t = pr.map(|p| (p / 2026.0).clamp(0.0, 1.0));
                    w::dial(ui, size(ui), t, &[WARN, OK, OK, WARN], icon::ARROWS_IN);
                    w::value(
                        ui,
                        &pr.map_or("—".into(), |p| format!("{p:.0}")),
                        "hPa",
                        TEXT,
                    );
                });
            }
            7 => {
                let tc = env.map(|e| e.external_temperature_c);
                cell_card(ui, &self.tr("ext-temp"), ACCENT, |ui| {
                    // -100..100 °C.
                    let t = tc.map(|c| ((c + 100.0) / 200.0).clamp(0.0, 1.0));
                    w::dial(ui, size(ui), t, &[GLOW, OK, WARN, BAD], icon::THERMOMETER);
                    w::value(
                        ui,
                        &tc.map_or("—".into(), |c| format!("{c:.0}")),
                        "°C",
                        TEXT,
                    );
                });
            }
            8 => {
                let lvl = vit.map(|v| v.intoxication_level);
                cell_card(ui, &self.tr("intoxication"), ACCENT, |ui| {
                    let r = lvl.map(|l| (l as f32 / 100.0).clamp(0.0, 1.0));
                    w::arc_gauge(ui, size(ui), r, WARN, icon::PILL);
                    w::value(ui, &lvl.map_or("—".into(), |l| l.to_string()), "%", TEXT);
                });
            }
            9 => {
                let rad = env.map(|e| e.radiation_rate);
                cell_card(ui, &self.tr("radiation"), WARN, |ui| {
                    let t = rad.map(|r| (r / 1.0).clamp(0.0, 1.0));
                    w::dial(ui, size(ui), t, &[OK, WARN, BAD], icon::RADIOACTIVE);
                    w::value(
                        ui,
                        &rad.map_or("—".into(), |r| format!("{r:.2}")),
                        "R/s",
                        rad.map_or(TEXT, |r| if r > 0.05 { WARN } else { TEXT }),
                    );
                });
            }
            10 => {
                let veh = self.live.data::<Vehicle>("vehicle");
                cell_card(ui, &self.tr("post"), ACCENT, |ui| {
                    ui.add_space((ui.available_height() - 70.0).max(0.0) / 2.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(icon::SHIELD_CHECK).size(30.0).color(GLOW));
                        let role_key = match player.map(|p| p.crew_role) {
                            Some(CrewRole::Pilot) => "role-pilot",
                            Some(CrewRole::Gunner) => "role-gunner",
                            Some(CrewRole::Crew) => "role-crew",
                            _ => "role-none",
                        };
                        ui.label(
                            RichText::new(self.tr(role_key))
                                .size(18.0)
                                .color(TEXT)
                                .strong(),
                        );
                        let seat = player.and_then(|p| p.seat.clone()).unwrap_or_default();
                        let ship = veh.map(|v| v.name).unwrap_or_default();
                        ui.label(
                            RichText::new(format!("{seat} · {ship}"))
                                .size(10.5)
                                .color(MUTED),
                        );
                    });
                });
            }
            11 => {
                let wallet = self.live.data::<Wallet>("wallet");
                cell_card(ui, &self.tr("balance"), ACCENT, |ui| {
                    ui.add_space((ui.available_height() - 70.0).max(0.0) / 2.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(icon::CURRENCY_CIRCLE_DOLLAR)
                                .size(30.0)
                                .color(GLOW),
                        );
                        let b = wallet.map_or("—".into(), |w| self.num(w.balance_auec));
                        ui.label(RichText::new(b).size(18.0).color(TEXT).strong());
                        ui.label(RichText::new("aUEC").size(10.5).color(MUTED));
                    });
                });
            }
            _ => {}
        }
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

pub fn clock(ms: i64) -> String {
    // Local offset from the local wall clock vs UTC now.
    let (h, m, s) = crate::platform::local_time();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let local_secs = (h as i64) * 3600 + (m as i64) * 60 + s as i64;
    let offset = (local_secs - now.rem_euclid(86_400)).rem_euclid(86_400);
    let t = (ms / 1000 + offset).rem_euclid(86_400);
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
        ActorDead | Death | ActorDowned => (icon::SKULL, BAD),
        ActorSpawn | ActorRespawn => (icon::USER_PLUS, OK),
        ActorEnterSeat | VehicleChanged => (icon::AIRPLANE_TILT, GLOW),
        ActorLeaveSeat | VehicleLeft => (icon::SIGN_OUT, MUTED),
        QuantumStarted | QuantumArrived => (icon::LIGHTNING, GLOW),
        QuantumInterrupted => (icon::LIGHTNING, BAD),
        ContractChanged | ObjectiveChanged => (icon::CHECK, OK),
        MasterModeChanged => (icon::SWAP, ACCENT),
        TelemetryConnected => (icon::PLUGS_CONNECTED, OK),
        TelemetryLost => (icon::PLUGS, WARN),
    }
}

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
