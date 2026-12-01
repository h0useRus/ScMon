//! SESSION: player, location, contract, shard, performance, network, the game client.

use egui::RichText;
use sc_ui::{ACCENT, BAD, GLOW, MUTED, OK, TEXT, WARN, icon};
use scmon_model::*;

use crate::app::{CoPilot, cell_card, columns, rows};
use crate::widgets as w;

fn kv(ui: &mut egui::Ui, k: &str, v: String, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(k).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(v).color(color).strong());
        });
    });
}

fn dash() -> String {
    "—".into()
}

impl CoPilot {
    pub fn session_page(&mut self, ui: &mut egui::Ui) {
        let player = self.live.data::<Player>("player");
        let loc = self.live.data::<Location>("player/location");
        let contract = self.live.data::<Contract>("contracts/tracked");
        let session = self.live.data::<Session>("session");
        let perf = self.live.data::<Performance>("session/performance");
        let net = self.live.data::<Network>("session/network");
        let client = self.live.data::<ClientInfo>("system/client");
        let status = self.live.data::<SystemStatus>("system/status");
        rows(ui, &[1.0, 1.0], 8.0, |r, ui| match r {
            0 => columns(ui, &[1.0, 1.2, 1.2], 8.0, |c, ui| match c {
                0 => cell_card(ui, &self.tr("player"), ACCENT, |ui| {
                    let name = player
                        .as_ref()
                        .and_then(|p| p.name.clone())
                        .unwrap_or_else(dash);
                    ui.label(RichText::new(name).size(20.0).color(TEXT).strong());
                    ui.add_space(6.0);
                    let cs = player.as_ref().map(|p| p.crime_stat);
                    kv(
                        ui,
                        "CrimeStat",
                        cs.map_or(dash(), |c| c.to_string()),
                        if cs.unwrap_or(0) > 0 { BAD } else { OK },
                    );
                    let mode = player
                        .as_ref()
                        .and_then(|p| p.operator_mode)
                        .map(|m| format!("{m:?}").to_uppercase());
                    kv(
                        ui,
                        &self.tr("operator-mode"),
                        mode.unwrap_or_else(dash),
                        GLOW,
                    );
                    let loco = player
                        .as_ref()
                        .map(|p| format!("{:?}", p.locomotion).to_uppercase());
                    kv(ui, &self.tr("locomotion"), loco.unwrap_or_else(dash), TEXT);
                }),
                1 => cell_card(ui, &self.tr("location"), ACCENT, |ui| match &loc {
                    Some(l) => {
                        for (i, place) in l.hierarchy.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add_space(i as f32 * 12.0);
                                ui.label(
                                    RichText::new(if i == 0 {
                                        icon::PLANET
                                    } else {
                                        icon::CARET_RIGHT
                                    })
                                    .color(GLOW),
                                );
                                ui.label(RichText::new(&place.name).color(TEXT));
                            });
                        }
                        ui.add_space(6.0);
                        if let Some(j) = &l.jurisdiction {
                            kv(ui, &self.tr("jurisdiction"), j.name.clone(), TEXT);
                        }
                        kv(
                            ui,
                            &self.tr("armistice"),
                            if l.armistice_zone {
                                self.tr("yes")
                            } else {
                                self.tr("no")
                            },
                            if l.armistice_zone { OK } else { WARN },
                        );
                    }
                    None => {
                        ui.label(RichText::new(self.tr("no-data-5x")).color(MUTED));
                    }
                }),
                _ => cell_card(ui, &self.tr("contract"), ACCENT, |ui| match &contract {
                    Some(c) => {
                        ui.label(RichText::new(&c.title).size(17.0).color(TEXT).strong());
                        ui.label(RichText::new(&c.giver).color(MUTED));
                        ui.add_space(6.0);
                        if let Some(o) = &c.objective {
                            ui.label(
                                RichText::new(format!("{}  {o}", icon::CROSSHAIR)).color(GLOW),
                            );
                        }
                        w::bar(
                            ui,
                            &format!("{}/{}", c.objectives_completed, c.objectives_total),
                            c.progress_ratio,
                            OK,
                        );
                    }
                    None => {
                        ui.label(RichText::new(self.tr("no-contract")).color(MUTED));
                    }
                }),
            }),
            _ => columns(ui, &[1.0, 1.0, 1.0], 8.0, |c, ui| match c {
                0 => cell_card(ui, &self.tr("session"), ACCENT, |ui| {
                    kv(
                        ui,
                        &self.tr("state"),
                        session
                            .as_ref()
                            .map_or(dash(), |s| format!("{:?}", s.state).to_uppercase()),
                        TEXT,
                    );
                    kv(
                        ui,
                        &self.tr("game-mode"),
                        session
                            .as_ref()
                            .and_then(|s| s.game_mode.clone())
                            .unwrap_or_else(dash),
                        TEXT,
                    );
                    kv(
                        ui,
                        &self.tr("shard"),
                        session
                            .as_ref()
                            .and_then(|s| s.shard_name.clone())
                            .unwrap_or_else(dash),
                        TEXT,
                    );
                    kv(
                        ui,
                        "FPS",
                        perf.as_ref().map_or(dash(), |p| format!("{:.0}", p.fps)),
                        GLOW,
                    );
                    kv(
                        ui,
                        "GPU",
                        perf.as_ref()
                            .and_then(|p| p.gpu_ms)
                            .map_or(dash(), |g| format!("{g:.1} ms")),
                        TEXT,
                    );
                    kv(
                        ui,
                        "VRAM",
                        perf.as_ref()
                            .and_then(|p| p.vram_used_mb.zip(p.vram_budget_mb))
                            .map_or(dash(), |(u, b)| format!("{u} / {b} MB")),
                        TEXT,
                    );
                }),
                1 => cell_card(ui, &self.tr("network"), ACCENT, |ui| {
                    let n = net.clone().unwrap_or_default();
                    kv(
                        ui,
                        "Ping",
                        n.ping_ms.map_or(dash(), |p| format!("{p:.0} ms")),
                        GLOW,
                    );
                    kv(
                        ui,
                        &self.tr("loss"),
                        n.packet_loss_ratio
                            .map_or(dash(), |l| format!("{:.1} %", l * 100.0)),
                        TEXT,
                    );
                    kv(
                        ui,
                        "In",
                        n.bits_per_second_in
                            .map_or(dash(), |b| format!("{:.0} kbit/s", b as f32 / 1000.0)),
                        TEXT,
                    );
                    kv(
                        ui,
                        "Out",
                        n.bits_per_second_out
                            .map_or(dash(), |b| format!("{:.0} kbit/s", b as f32 / 1000.0)),
                        TEXT,
                    );
                    kv(
                        ui,
                        &self.tr("server-fps"),
                        n.server_fps.map_or(dash(), |f| format!("{f:.0}")),
                        TEXT,
                    );
                }),
                _ => cell_card(ui, "ScMon", ACCENT, |ui| {
                    let c = client.clone().unwrap_or_default();
                    kv(
                        ui,
                        &self.tr("channel"),
                        c.channel.unwrap_or_else(dash),
                        TEXT,
                    );
                    kv(
                        ui,
                        &self.tr("version"),
                        c.version.unwrap_or_else(dash),
                        TEXT,
                    );
                    kv(ui, "Build", c.build.unwrap_or_else(dash), TEXT);
                    kv(
                        ui,
                        "gRPC",
                        c.grpc_port.map_or(dash(), |p| p.to_string()),
                        TEXT,
                    );
                    let caps = match c.capabilities.actions {
                        Some(true) => self.tr("caps-control"),
                        Some(false) => self.tr("caps-read"),
                        None => dash(),
                    };
                    kv(ui, &self.tr("capabilities"), caps, GLOW);
                    if let Some(s) = &status {
                        kv(
                            ui,
                            &self.tr("frame-rate"),
                            format!("{:.1} Hz", s.frame_rate_hz),
                            TEXT,
                        );
                    }
                    ui.add_space(6.0);
                    if ui
                        .button(format!("{}  {}", icon::BRACKETS_CURLY, self.tr("open-api")))
                        .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                            "{}/docs",
                            self.client.base()
                        )));
                    }
                }),
            }),
        });
    }
}
