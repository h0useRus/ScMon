//! FLIGHT: instruments, boost, fuel, gear, master mode, quantum travel.

use egui::RichText;
use sc_ui::{ACCENT, BAD, GLOW, MUTED, OK, TEXT, WARN, icon, level_color};
use scmon_model::*;

use crate::app::{CoPilot, cell_card, columns, rows};
use crate::widgets as w;

fn dash() -> String {
    "—".into()
}

impl CoPilot {
    pub fn flight_page(&mut self, ui: &mut egui::Ui) {
        let f = self.live.data::<Flight>("vehicle/flight");
        let veh = self.live.data::<Vehicle>("vehicle");
        let boost = self.live.data::<Boost>("vehicle/flight/boost");
        let fuel = self.live.data::<Fuel>("vehicle/fuel");
        let gear = self.live.data::<LandingGear>("vehicle/landing-gear");
        let mm = self.live.data::<MasterMode>("vehicle/master-mode");
        let q = self.live.data::<Quantum>("vehicle/quantum");
        let shields = self.live.data::<Shields>("vehicle/shields");
        rows(ui, &[0.18, 0.47, 0.35], 8.0, |r, ui| match r {
            0 => columns(ui, &[0.4, 0.6], 8.0, |c, ui| match c {
                0 => cell_card(ui, &self.tr("vehicle"), ACCENT, |ui| match &veh {
                    Some(v) => {
                        ui.label(RichText::new(&v.name).size(22.0).color(TEXT).strong());
                        ui.label(
                            RichText::new(format!("{} · {:?}", v.manufacturer, v.kind))
                                .color(MUTED),
                        );
                        let hull = v.health_ratio;
                        w::bar(ui, &self.tr("hull"), hull, hull.map_or(MUTED, level_color));
                    }
                    None => {
                        ui.label(RichText::new(self.tr("no-vehicle")).size(18.0).color(MUTED));
                    }
                }),
                _ => cell_card(ui, &self.tr("heading"), ACCENT, |ui| {
                    w::compass(
                        ui,
                        (ui.available_height() - 4.0).max(30.0),
                        f.as_ref().map(|f| f.heading_deg),
                    );
                }),
            }),
            1 => columns(ui, &[1.0, 1.0, 1.0, 1.0], 8.0, |c, ui| match c {
                0 => cell_card(ui, &self.tr("speed"), ACCENT, |ui| {
                    let s = f.as_ref().map(|f| f.speed_mps);
                    let size = (ui.available_height() - 36.0).max(40.0);
                    w::radial(ui, size, s.map(|s| (s / 1300.0).min(1.0)), GLOW);
                    w::value(ui, &s.map_or(dash(), |s| format!("{s:.0}")), "m/s", TEXT);
                }),
                1 => cell_card(ui, &self.tr("altitude"), ACCENT, |ui| {
                    let size = (ui.available_height() - 60.0).max(30.0);
                    w::icon_tile(
                        ui,
                        size,
                        icon::MOUNTAINS,
                        if f.is_some() { GLOW } else { MUTED },
                    );
                    let alt = f.as_ref().and_then(|f| f.altitude_m);
                    let ralt = f.as_ref().and_then(|f| f.radar_altitude_m);
                    w::value(ui, &alt.map_or(dash(), fmt_dist), "", TEXT);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                self.tr("radar-alt"),
                                ralt.map_or(dash(), fmt_dist)
                            ))
                            .color(MUTED)
                            .size(11.0),
                        );
                    });
                }),
                2 => cell_card(ui, &self.tr("vertical-speed"), ACCENT, |ui| {
                    let v = f.as_ref().map(|f| f.vertical_speed_mps);
                    let size = (ui.available_height() - 36.0).max(40.0);
                    let glyph = match v {
                        Some(v) if v > 0.5 => icon::ARROW_FAT_UP,
                        Some(v) if v < -0.5 => icon::ARROW_FAT_DOWN,
                        _ => icon::MINUS,
                    };
                    w::icon_tile(ui, size, glyph, if v.is_some() { GLOW } else { MUTED });
                    w::value(ui, &v.map_or(dash(), |v| format!("{v:+.1}")), "m/s", TEXT);
                }),
                _ => cell_card(ui, "G", ACCENT, |ui| {
                    let g = f.as_ref().and_then(|f| f.g_load);
                    let max = f
                        .as_ref()
                        .and_then(|f| f.g_load_max)
                        .filter(|m| *m > 0.0)
                        .unwrap_or(9.0);
                    let size = (ui.available_height() - 36.0).max(40.0);
                    let color = g.map_or(MUTED, |g| {
                        if g > max * 0.8 {
                            BAD
                        } else if g > max * 0.5 {
                            WARN
                        } else {
                            GLOW
                        }
                    });
                    w::radial(ui, size, g.map(|g| (g / max).min(1.0)), color);
                    w::value(ui, &g.map_or(dash(), |g| format!("{g:.1}")), "G", TEXT);
                }),
            }),
            _ => columns(ui, &[1.0, 1.0, 1.0, 1.4], 8.0, |c, ui| match c {
                0 => cell_card(ui, &self.tr("boost-fuel"), ACCENT, |ui| {
                    let reserves = boost.map(|b| b.reserves_ratio);
                    w::bar(
                        ui,
                        "BOOST",
                        reserves,
                        if boost.is_some_and(|b| b.critical) {
                            BAD
                        } else {
                            GLOW
                        },
                    );
                    let h2 = fuel.map(|f| f.hydrogen_ratio);
                    let qt = fuel.and_then(|f| f.quantum_ratio);
                    w::bar(ui, "H₂", h2, h2.map_or(MUTED, level_color));
                    w::bar(ui, "QT", qt, qt.map_or(MUTED, level_color));
                    if boost.is_some_and(|b| b.engaged) {
                        ui.label(RichText::new("BOOST ENGAGED").color(GLOW).strong());
                    }
                }),
                1 => cell_card(ui, &self.tr("gear-mode"), ACCENT, |ui| {
                    let line = |ui: &mut egui::Ui, k: &str, v: String, c| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(k).color(MUTED));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(RichText::new(v).color(c).strong());
                                },
                            );
                        });
                    };
                    let dep = |d: Option<Deployment>| match d {
                        Some(Deployment::Deployed) => ("DEPLOYED".to_string(), OK),
                        Some(Deployment::Deploying) => ("DEPLOYING".to_string(), WARN),
                        Some(Deployment::Retracting) => ("RETRACTING".to_string(), WARN),
                        Some(Deployment::Retracted) => ("RETRACTED".to_string(), MUTED),
                        _ => (dash(), MUTED),
                    };
                    let (g, gc) = dep(gear.and_then(|g| g.gear));
                    line(ui, "GEAR", g, gc);
                    let (v, vc) = dep(gear.and_then(|g| g.vtol));
                    line(ui, "VTOL", v, vc);
                    let mode = mm.map_or(dash(), |m| format!("{:?}", m.mode).to_uppercase());
                    line(ui, "MASTER MODE", mode, GLOW);
                    let landed = veh.as_ref().and_then(|v| v.is_landed);
                    line(
                        ui,
                        "LANDED",
                        landed.map_or(dash(), |l| if l { "YES".into() } else { "NO".into() }),
                        TEXT,
                    );
                }),
                2 => cell_card(ui, &self.tr("shields"), ACCENT, |ui| {
                    let lvl = shields.as_ref().map(|s| s.level_ratio);
                    let size = (ui.available_height() - 36.0).max(40.0);
                    w::arc_gauge(ui, size, lvl, lvl.map_or(MUTED, level_color), icon::SHIELD);
                    w::value(
                        ui,
                        &lvl.map_or(dash(), |l| format!("{:.0}", l * 100.0)),
                        "%",
                        TEXT,
                    );
                }),
                _ => cell_card(ui, &self.tr("quantum"), ACCENT, |ui| match &q {
                    Some(q) => {
                        let state = format!("{:?}", q.state).to_uppercase();
                        let color = if q.state == QuantumState::Traveling {
                            GLOW
                        } else {
                            TEXT
                        };
                        ui.label(RichText::new(state).size(20.0).color(color).strong());
                        if let Some(d) = &q.destination {
                            ui.label(
                                RichText::new(format!("{} {}", icon::MAP_PIN, d.name)).color(TEXT),
                            );
                        }
                        w::bar(ui, "SPOOL", Some(q.spool_ratio), GLOW);
                        w::bar(ui, "CAL", Some(q.calibration_ratio), GLOW);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "ETA {}",
                                    q.eta_s.map_or(dash(), |s| format!("{s:.0} s"))
                                ))
                                .color(MUTED),
                            );
                            ui.label(
                                RichText::new(q.distance_m.map_or(dash(), |d| fmt_dist(d as f32)))
                                    .color(MUTED),
                            );
                        });
                    }
                    None => {
                        ui.label(RichText::new(self.tr("no-data")).color(MUTED));
                    }
                }),
            }),
        });
    }
}

/// `850 m`, `12.4 km`, `3.2 Gm`.
pub fn fmt_dist(m: f32) -> String {
    let a = m.abs();
    if a >= 1.0e9 {
        format!("{:.1} Gm", m / 1.0e9)
    } else if a >= 1.0e6 {
        format!("{:.1} Mm", m / 1.0e6)
    } else if a >= 10_000.0 {
        format!("{:.1} km", m / 1000.0)
    } else {
        format!("{m:.0} m")
    }
}
