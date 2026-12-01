//! FLIGHT blocks: vehicle, gear and master mode, boost and fuel, shields, quantum travel.

use egui::RichText;
use sc_ui::{ACCENT, BAD, GLOW, MUTED, OK, TEXT, WARN, icon, level_color};
use scmon_model::*;

use crate::app::{CoPilot, cell_card};
use crate::widgets as w;

fn dash() -> String {
    "—".into()
}

impl CoPilot {
    /// FLIGHT blocks: vehicle, gear and mode, boost and fuel, shields, quantum drive (the MFD is
    /// `mfd`).
    pub fn vehicle_block(&mut self, ui: &mut egui::Ui) {
        let veh = self.live.data::<Vehicle>("vehicle");
        cell_card(ui, &self.tr("vehicle"), ACCENT, |ui| match &veh {
            Some(v) => {
                ui.label(RichText::new(&v.name).size(22.0).color(TEXT).strong());
                ui.label(RichText::new(format!("{} · {:?}", v.manufacturer, v.kind)).color(MUTED));
                let hull = v.health_ratio;
                w::bar(ui, &self.tr("hull"), hull, hull.map_or(MUTED, level_color));
            }
            None => {
                ui.label(RichText::new(self.tr("no-vehicle")).size(18.0).color(MUTED));
            }
        });
    }

    pub fn gear_mode_block(&mut self, ui: &mut egui::Ui) {
        let veh = self.live.data::<Vehicle>("vehicle");
        let gear = self.live.data::<LandingGear>("vehicle/landing-gear");
        let mm = self.live.data::<MasterMode>("vehicle/master-mode");
        self.gear_mode(ui, gear, mm, veh.as_ref());
    }

    pub fn boost_fuel_block(&mut self, ui: &mut egui::Ui) {
        let boost = self.live.data::<Boost>("vehicle/flight/boost");
        let fuel = self.live.data::<Fuel>("vehicle/fuel");
        cell_card(ui, &self.tr("boost-fuel"), ACCENT, |ui| {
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
        });
    }

    pub fn shields_block(&mut self, ui: &mut egui::Ui) {
        let shields = self.live.data::<Shields>("vehicle/shields");
        cell_card(ui, &self.tr("shields"), ACCENT, |ui| {
            let lvl = shields.as_ref().map(|s| s.level_ratio);
            let size = (ui.available_height() - 36.0).max(40.0);
            w::arc_gauge(ui, size, lvl, lvl.map_or(MUTED, level_color), icon::SHIELD);
            w::value(
                ui,
                &lvl.map_or(dash(), |l| format!("{:.0}", l * 100.0)),
                "%",
                TEXT,
            );
        });
    }

    pub fn quantum_block(&mut self, ui: &mut egui::Ui) {
        let q = self.live.data::<Quantum>("vehicle/quantum");
        cell_card(ui, &self.tr("quantum"), ACCENT, |ui| match &q {
            Some(q) => {
                let state = format!("{:?}", q.state).to_uppercase();
                let color = if q.state == QuantumState::Traveling {
                    GLOW
                } else {
                    TEXT
                };
                ui.label(RichText::new(state).size(20.0).color(color).strong());
                if let Some(d) = &q.destination {
                    ui.label(RichText::new(format!("{} {}", icon::MAP_PIN, d.name)).color(TEXT));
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
        });
    }

    fn gear_mode(
        &self,
        ui: &mut egui::Ui,
        gear: Option<LandingGear>,
        mm: Option<MasterMode>,
        veh: Option<&Vehicle>,
    ) {
        cell_card(ui, &self.tr("gear-mode"), ACCENT, |ui| {
            let line = |ui: &mut egui::Ui, k: &str, v: String, c| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(k).color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(v).color(c).strong());
                    });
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
            let landed = veh.and_then(|v| v.is_landed);
            line(
                ui,
                "LANDED",
                landed.map_or(dash(), |l| if l { "YES".into() } else { "NO".into() }),
                TEXT,
            );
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
