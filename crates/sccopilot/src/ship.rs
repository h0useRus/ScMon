//! SHIP blocks: POWER (switches, status), FUEL, the MFDs (the display, the arrows under it or a
//! right click on it turn its page: NAVIGATION, STATUS, POWER, WEAPONS), ANNUNCIATORS (caution/warning, advisory, countermeasures),
//! LANDING/DOCKING and EMERGENCY.

use std::time::{Duration, Instant};

use egui::{Align2, FontId, Rect, RichText, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{ACCENT, BAD, BG_DEEP, GLOW, LINE, MUTED, OK, TEXT, WARN, level_color};
use scmon_model::*;
use serde_json::json;

use crate::actions::Action;
use crate::app::{CoPilot, MfdPage, cell_card};
use crate::widgets::{self as w, Lamp};

/// What a click asked for, handled after drawing.
pub(crate) enum Do {
    Patch(&'static str, &'static str, serde_json::Value),
    Post(&'static str, String, serde_json::Value),
    /// An action ([crate::actions]): an MFD's page.
    Action(Action),
}

/// The ship's systems for the SHIP page, most important first: lit green while on, amber or red
/// while the game's annunciator for it is (flashing with it), dark when off. The quantum drive
/// has no power switch: its annunciator alone (on while the ship has one).
fn ship_status(
    power: Option<&Power>,
    ann: Option<&Warnings>,
    has_qd: bool,
) -> [(&'static str, Lamp, bool); 10] {
    let pw = |f: fn(&Power) -> bool| power.map(f);
    let an = |f: fn(&Warnings) -> WarningLevel| ann.map(f);
    let qd_on = match an(|a| a.qdrv) {
        Some(WarningLevel::Off) => Some(false),
        Some(WarningLevel::Unknown) | None => has_qd.then_some(true),
        Some(_) => Some(true),
    };
    [
        ("PWR PLANT", pw(|p| p.powerplants), an(|a| a.pwr)),
        ("ENGINES", pw(|p| p.engines), an(|a| a.thr)),
        ("SHLD GEN", pw(|p| p.shield_generators), an(|a| a.shld)),
        ("SHLD EMIT", pw(|p| p.shield_emitters), an(|a| a.shld)),
        ("WEAPONS", pw(|p| p.weapons), an(|a| a.wpn)),
        ("QT DRIVE", qd_on, an(|a| a.qdrv)),
        ("COOLERS", pw(|p| p.coolers), an(|a| a.cool)),
        ("SENSORS", pw(|p| p.sensors), an(|a| a.radr)),
        ("LIFE SUP", pw(|p| p.life_support), None),
        ("GRAV GEN", pw(|p| p.gravity_generators), None),
    ]
    .map(|(label, on, warn)| match warn.map(lamp_of) {
        Some((l @ (Lamp::Caution | Lamp::Warning), flashing)) => (label, l, flashing),
        _ if on == Some(true) => (label, Lamp::Advisory, false),
        _ => (label, Lamp::Off, false),
    })
}

fn lamp_of(l: WarningLevel) -> (Lamp, bool) {
    if l.is_major() {
        (Lamp::Warning, l.is_flashing())
    } else if l.is_minor() {
        (Lamp::Caution, l.is_flashing())
    } else {
        (Lamp::Off, false)
    }
}

const HOLD: Duration = Duration::from_millis(1500);

impl CoPilot {
    /// Runs what the clicks asked for, after drawing.
    pub(crate) fn apply(&mut self, todo: Vec<Do>) {
        for d in todo {
            match d {
                Do::Patch(label, res, body) => self.cmd.patch(label, res, body),
                Do::Post(label, path, body) => self.cmd.post(label, path, body),
                Do::Action(a) => self.run_action(a),
            }
        }
    }

    pub(crate) fn readonly_tip(&self) -> String {
        if self.writable() {
            String::new()
        } else {
            self.tr("readonly-tip")
        }
    }

    pub(crate) fn power_panel(&self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let power = self.live.data::<Power>("vehicle/power");
        let vehicle = self.live.data::<Vehicle>("vehicle");
        let writable = self.writable();
        cell_card(ui, "POWER", ACCENT, |ui| {
            // Status plate.
            let (text, color) = match (&vehicle, &power) {
                (None, _) => (self.tr("no-vehicle"), sc_ui::GRAY),
                (Some(_), Some(p)) if p.powerplants && p.engines => {
                    ("FLIGHT READY".to_string(), ACCENT)
                }
                (Some(_), Some(p)) if p.powerplants => ("POWER ON".to_string(), WARN),
                (Some(_), _) => ("POWER OFF".to_string(), BAD),
            };
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 46.0), egui::Sense::hover());
            let k = 10.0;
            let pts = vec![
                rect.left_top() + vec2(k, 0.0),
                rect.right_top(),
                rect.right_bottom() - vec2(k, 0.0),
                rect.left_bottom(),
            ];
            ui.painter().add(egui::Shape::convex_polygon(
                pts.clone(),
                color.gamma_multiply(0.22),
                Stroke::NONE,
            ));
            ui.painter()
                .add(egui::Shape::closed_line(pts, Stroke::new(1.5, color)));
            ui.painter().text(
                rect.center() - vec2(0.0, 5.0),
                Align2::CENTER_CENTER,
                &text,
                FontId::proportional(17.0),
                TEXT,
            );
            ui.painter().text(
                rect.center() + vec2(0.0, 12.0),
                Align2::CENTER_CENTER,
                vehicle.as_ref().map(|v| v.name.as_str()).unwrap_or(""),
                FontId::proportional(10.0),
                MUTED,
            );
            ui.add_space(8.0);

            let h = (ui.available_height() - 130.0).max(120.0);
            let switches: [(&str, Option<bool>, &str); 4] = [
                ("PWR PLANT", power.map(|p| p.powerplants), "powerplants"),
                ("ENGINES", power.map(|p| p.engines), "engines"),
                (
                    "SHLD GEN",
                    power.map(|p| p.shield_generators),
                    "shield_generators",
                ),
                ("WEAPONS", power.map(|p| p.weapons), "weapons"),
            ];
            let cell_w = (ui.available_width() - 8.0) / 2.0;
            for pair in switches.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (label, on, field) in pair {
                        let (rect, _) = ui
                            .allocate_exact_size(vec2(cell_w, h / 2.0 - 4.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, sc_ui::PANEL_2);
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            Stroke::new(1.0, LINE),
                            StrokeKind::Inside,
                        );
                        let sw = Rect::from_center_size(
                            rect.center() - vec2(0.0, 10.0),
                            vec2(64.0, 26.0),
                        );
                        let resp = ui
                            .scope_builder(egui::UiBuilder::new().max_rect(sw), |ui| {
                                w::power_switch(ui, *on, writable && on.is_some())
                            })
                            .inner;
                        ui.painter().text(
                            rect.center() + vec2(0.0, 24.0),
                            Align2::CENTER_CENTER,
                            *label,
                            FontId::proportional(11.5),
                            TEXT,
                        );
                        if resp.on_hover_text(self.readonly_tip()).clicked()
                            && let Some(cur) = on
                        {
                            let mut body = json!({ *field: !cur });
                            if *field == "powerplants" && *cur {
                                body["confirm"] = json!(true);
                            }
                            todo.push(Do::Patch(label, "vehicle/power", body));
                        }
                    }
                });
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(sc_ui::spaced("status"))
                    .size(10.0)
                    .color(MUTED),
            );
            let t = ui.input(|i| i.time);
            let tiles = [
                ("SHLD EMIT", power.map(|p| p.shield_emitters)),
                ("COOLERS", power.map(|p| p.coolers)),
                ("LIFE SUP", power.map(|p| p.life_support)),
                ("GRAV GEN", power.map(|p| p.gravity_generators)),
                ("SENSORS", power.map(|p| p.sensors)),
            ];
            let tw = (ui.available_width() - 12.0) / 3.0;
            for chunk in tiles.chunks(3) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (label, on) in chunk {
                        let lamp = if *on == Some(true) {
                            Lamp::Advisory
                        } else {
                            Lamp::Off
                        };
                        w::annunciator(ui, vec2(tw, 30.0), label, "", lamp, false, false, t);
                    }
                });
            }
        });
    }

    pub(crate) fn fuel_panel(&self, ui: &mut egui::Ui) {
        let fuel = self.live.data::<Fuel>("vehicle/fuel");
        cell_card(ui, "FUEL", ACCENT, |ui| {
            let h2 = fuel.map(|f| f.hydrogen_ratio);
            let qt = fuel.and_then(|f| f.quantum_ratio);
            w::bar(ui, "H₂", h2, h2.map_or(MUTED, level_color));
            w::bar(ui, "QT", qt, qt.map_or(MUTED, level_color));
        });
    }

    /// An MFD (one of [crate::actions::MFDS]): the square display, its page's name between two
    /// arrows under it.
    pub(crate) fn mfd(&mut self, ui: &mut egui::Ui, todo: &mut Vec<Do>, id: &'static str) {
        let page = self.mfd_page(id);
        // The NAVIGATION page has the operator mode and the warnings; the others are displays
        // of their own.
        let nav = page == MfdPage::Navigation;
        let shields = self.live.data::<Shields>("vehicle/shields");
        // The display's warning area (red border, messages in its top half): missile lock and proximity.
        let warnings: Vec<(&str, bool)> = self
            .live
            .data::<Warnings>("vehicle/warnings")
            .map(|w| {
                [(w.misl, "MISSILE"), (w.prox, "PROXIMITY")]
                    .into_iter()
                    .filter(|(l, _)| l.is_major() || l.is_minor())
                    .map(|(l, text)| (text, l.is_flashing()))
                    .collect()
            })
            .unwrap_or_default();
        // Linked: ScMon answers, it has the game's telemetry, and the frames carry the player
        // with a name (in the menus and while the game loads they come without one).
        let actor = self.live.get::<Player>("player");
        let linked = self.live.connected
            && self
                .live
                .data::<SystemStatus>("system/status")
                .is_some_and(|s| s.telemetry_connected)
            && !actor.meta.stale
            && actor
                .data
                .as_ref()
                .and_then(|p| p.name.as_deref())
                .is_some_and(|n| !n.trim().is_empty());
        let player = self.live.data::<Player>("player");
        let op_mode = player
            .as_ref()
            .and_then(|p| p.operator_mode)
            .and_then(mode_label);
        // On foot or in EVA the FLT page shows the biometrics display instead (BIO).
        let on_foot = player
            .as_ref()
            .is_some_and(|p| matches!(p.locomotion, Locomotion::OnFoot | Locomotion::Eva));
        let label = if nav && on_foot {
            "BIOMETRICS"
        } else {
            page.label()
        };
        // Getting into a seat or out of it: CONNECTING for a moment, like a suit or cockpit
        // display handing over.
        let connecting = linked
            && seat_change(
                ui.ctx(),
                id,
                player.as_ref().map(|_| on_foot),
                ui.input(|i| i.time),
            );
        let bare = self.bare;
        let title = format!("{} · {label}", self.block_name(id));
        let mut body = |ui: &mut egui::Ui| {
            let area = ui.available_rect_before_wrap();
            ui.allocate_rect(area, egui::Sense::hover());
            // Always square: the largest square that fits the block with the bar under it,
            // centred; it scales only as a square (1.0 at 640 px).
            let side = area.width().min(area.height() / (1.0 + MFD_BAR));
            let all = Rect::from_center_size(area.center(), vec2(side, side * (1.0 + MFD_BAR)));
            let rect = Rect::from_min_size(all.min, vec2(side, side));
            let p = ui.painter().clone();
            let k = (side / 640.0).clamp(0.35, 1.8);
            if rect.width() < 150.0 || rect.height() < 150.0 {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    format!("{}  {}", sc_ui::icon::ARROWS_OUT, self.tr("mfd-too-small")),
                    FontId::proportional(13.0),
                    MUTED,
                );
                return;
            }
            // The display, square corners like a cockpit MFD: a right click turns to the next
            // page. Under it the page's name between the arrows.
            p.rect_filled(rect, 0.0, BG_DEEP);
            p.rect_stroke(rect, 0.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
            let resp = ui.interact(
                rect,
                egui::Id::unique(("mfd-next-page", id)),
                egui::Sense::click(),
            );
            if resp.secondary_clicked() {
                todo.push(Do::Action(Action::MfdNext(id)));
            }
            let bar = Rect::from_min_max(pos2(all.left(), rect.bottom() + 4.0 * k), all.max);
            page_bar(ui, bar, id, label, k, todo);

            // The content inside.
            let display = rect;
            let inner = display.shrink(6.0 * k);
            // No telemetry (ScMon unreachable, not linked to the game, no named player yet):
            // every page gives way to NO CONNECTION.
            let t = ui.input(|i| i.time);
            if !linked {
                no_connection(&p, display, k);
            } else if connecting {
                connecting_screen(&p, display, t);
            }
            match page {
                _ if !linked || connecting => {}
                MfdPage::Status => {
                    let veh = self.live.data::<Vehicle>("vehicle");
                    let power = self.live.data::<Power>("vehicle/power");
                    let ann = self.live.data::<Warnings>("vehicle/warnings");
                    let quantum = self.live.data::<Quantum>("vehicle/quantum");
                    let status = ship_status(power.as_ref(), ann.as_ref(), quantum.is_some());
                    let data = crate::shipview::ShipData {
                        name: veh.as_ref().map_or("", |v| v.name.as_str()),
                        maker: veh.as_ref().map_or("", |v| v.manufacturer.as_str()),
                        image: veh
                            .as_ref()
                            .and_then(|v| crate::shipview::find(&v.class_name, &v.name)),
                        hull: veh.as_ref().and_then(|v| v.health_ratio),
                        faces: shields.as_ref().map(|s| s.faces.as_slice()),
                        shield: shields.as_ref().map(|s| s.level_ratio),
                        status: &status,
                    };
                    crate::shipview::ship_page(ui, inner, &data, (13.0 * k).max(8.0), t);
                }
                MfdPage::Navigation if on_foot => self.mfd_bio(ui, inner),
                MfdPage::Navigation => self.mfd_flight(ui, inner, op_mode),
                MfdPage::Power => self.power_pips(ui, inner.shrink(6.0 * k), k, todo),
                MfdPage::Weapons => self.mfd_weapons(ui, inner),
            }
            if nav && linked && !connecting {
                crate::pfd::warning_area(&p, display, inner, &warnings, (13.0 * k).max(8.0), t);
            }
        };
        // In its own window the MFD is the whole window: no card around it.
        if bare {
            body(ui);
        } else {
            cell_card(ui, &title, ACCENT, body);
        }
    }

    /// FLT page: the primary flight display (or the drive display of a ground vehicle).
    fn mfd_flight(&self, ui: &mut egui::Ui, r: Rect, op_mode: Option<&'static str>) {
        let f = self.live.data::<Flight>("vehicle/flight");
        let assists = self.live.data::<Assists>("vehicle/flight/assists");
        let veh = self.live.data::<Vehicle>("vehicle");
        let quantum = self.live.data::<Quantum>("vehicle/quantum");
        let fuel = self.live.data::<Fuel>("vehicle/fuel");
        let marker = self.live.data::<HeadingMarker>("navigation/heading-marker");
        let boost = self.live.data::<Boost>("vehicle/flight/boost");
        let shields = self.live.data::<Shields>("vehicle/shields");
        let power = self.live.data::<Power>("vehicle/power");
        let player = self.live.data::<Player>("player");
        let qt_mode =
            player.as_ref().and_then(|p| p.operator_mode) == Some(OperatorMode::QuantumNavigation);
        let data = crate::pfd::PfdData {
            flight: f.as_ref(),
            assists: assists.as_ref(),
            landed: veh.as_ref().and_then(|v| v.is_landed),
            kind: veh.as_ref().map_or(VehicleKind::Unknown, |v| v.kind),
            quantum: quantum.as_ref(),
            quantum_fuel: fuel.as_ref().and_then(|f| f.quantum_ratio),
            hydrogen_fuel: fuel.map(|f| f.hydrogen_ratio),
            qt_mode,
            marker: marker.as_ref(),
            gpws: self.gpws.active(),
            op_mode,
            boost: boost.as_ref(),
            shields: shields.as_ref(),
            engines: power.map(|p| p.powerplants && p.engines),
            seat: crate::pfd::Seat {
                vehicle: veh.as_ref().map(|v| v.name.as_str()),
                role: player.as_ref().map_or(CrewRole::None, |p| p.crew_role),
                name: player.as_ref().and_then(|p| p.seat.as_deref()),
            },
        };
        let t = ui.input(|i| i.time);
        crate::pfd::pfd(ui, r, &data, t);
    }

    /// FLT page on foot or in EVA: the biometrics display.
    fn mfd_bio(&self, ui: &mut egui::Ui, r: Rect) {
        let vitals = self.live.data::<Vitals>("player/vitals");
        let env = self.live.data::<Environment>("player/environment");
        let locomotion = self
            .live
            .data::<Player>("player")
            .map_or(Locomotion::OnFoot, |p| p.locomotion);
        let data = crate::bio::BioData {
            vitals: vitals.as_ref(),
            environment: env.as_ref(),
            locomotion,
        };
        let t = ui.input(|i| i.time);
        let (resp, part) = crate::bio::bio(ui, r, &data, t);
        if let Some(part) = part {
            let state = match vitals.as_ref().and_then(|v| v.injuries.as_ref()) {
                Some(i) => self.injury_name(i.get(part)),
                None => self.tr("injury-unknown"),
            };
            resp.on_hover_text(format!("{} — {state}", self.part_name(part)));
        }
    }

    fn mfd_weapons(&self, ui: &mut egui::Ui, r: Rect) {
        let wp = self.live.data::<Weapons>("vehicle/weapons");
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            let Some(wp) = wp else {
                ui.label(RichText::new(self.tr("no-data")).color(MUTED));
                return;
            };
            ui.label(
                RichText::new(format!("PRESET {} · {}", wp.preset_index, wp.preset_name))
                    .color(GLOW)
                    .size(15.0),
            );
            ui.label(
                RichText::new(if wp.settings.gimbals_locked {
                    "GIMBALS LOCKED"
                } else {
                    "GIMBALS FREE"
                })
                .color(MUTED)
                .size(12.0),
            );
            ui.add_space(6.0);
            for weapon in &wp.weapons {
                ui.horizontal(|ui| {
                    let (c, s) = if weapon.ready {
                        (OK, "READY")
                    } else if weapon.powered {
                        (WARN, "PWR")
                    } else {
                        (MUTED, "OFF")
                    };
                    ui.label(RichText::new(s).color(c).monospace().size(12.0));
                    ui.label(
                        RichText::new(&weapon.name)
                            .color(if weapon.in_preset { TEXT } else { MUTED })
                            .size(13.0),
                    );
                });
            }
        });
    }

    pub(crate) fn annunciators(&self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let warn = self.live.data::<Warnings>("vehicle/warnings");
        let fuel = self.live.data::<Fuel>("vehicle/fuel");
        let boost = self.live.data::<Boost>("vehicle/flight/boost");
        let mm = self.live.data::<MasterMode>("vehicle/master-mode");
        let veh = self.live.data::<Vehicle>("vehicle");
        let gear = self.live.data::<LandingGear>("vehicle/landing-gear");
        let assists = self.live.data::<Assists>("vehicle/flight/assists");
        let weapons = self.live.data::<Weapons>("vehicle/weapons");
        let doors = self.live.data::<Doors>("vehicle/doors");
        let lights = self.live.data::<Lights>("vehicle/lights");
        let cm = self.live.data::<Countermeasures>("vehicle/countermeasures");
        let writable = self.writable();
        let t = ui.input(|i| i.time);
        cell_card(ui, "ANNUNCIATORS", ACCENT, |ui| {
            let tw = (ui.available_width() - 12.0) / 3.0;
            // 10 rows of tiles and 3 section captions in the space there is.
            let th = ((ui.available_height() - 3.0 * 18.0 - 10.0 * 6.0) / 10.0).clamp(18.0, 34.0);
            let section = |ui: &mut egui::Ui, title: &str| {
                ui.add_space(2.0);
                ui.label(RichText::new(sc_ui::spaced(title)).size(9.5).color(MUTED));
            };
            section(ui, "caution · warning");
            let wl = |f: fn(&Warnings) -> WarningLevel| {
                warn.map(|w| lamp_of(f(&w))).unwrap_or((Lamp::Off, false))
            };
            let low_fuel = fuel.is_some_and(|f| f.hydrogen_ratio < 0.15);
            let crit = boost.is_some_and(|b| b.critical);
            let cw: [(&str, &str, (Lamp, bool)); 12] = [
                ("MISL", "", wl(|w| w.misl)),
                ("HIT", "", wl(|w| w.hit)),
                ("PROX", "", wl(|w| w.prox)),
                ("PWR", "", wl(|w| w.pwr)),
                ("THR", "", wl(|w| w.thr)),
                ("SHLD", "", wl(|w| w.shld)),
                ("WPN", "", wl(|w| w.wpn)),
                ("COOL", "", wl(|w| w.cool)),
                ("RADR", "", wl(|w| w.radr)),
                ("QDRV", "", wl(|w| w.qdrv)),
                (
                    "FUEL",
                    "LOW H₂",
                    (if low_fuel { Lamp::Caution } else { Lamp::Off }, false),
                ),
                (
                    "BOOST",
                    "CRIT",
                    (if crit { Lamp::Caution } else { Lamp::Off }, true),
                ),
            ];
            for chunk in cw.chunks(3) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (a, b, (lamp, fl)) in chunk {
                        w::annunciator(ui, vec2(tw, th), a, b, *lamp, *fl, false, t);
                    }
                });
            }
            section(ui, "advisory");
            let active = |a: Option<Assist>| a.is_some_and(|a| a.active);
            let has = |a: Option<Assist>| a.is_some_and(|a| a.enabled);
            let a = assists.clone().unwrap_or_default();
            let gear_out = gear.and_then(|g| g.gear).and_then(|d| d.is_out());
            let vtol_out = gear.and_then(|g| g.vtol).and_then(|d| d.is_out());
            let scm = mm.is_some_and(|m| m.mode == MasterModeKind::Scm);
            let nav = mm.is_some_and(|m| m.mode == MasterModeKind::Nav);
            let adv: Vec<(&'static str, &'static str, bool, Option<Do>)> = vec![
                (
                    "SCM",
                    "",
                    scm,
                    mm.map(|_| Do::Patch("SCM", "vehicle/master-mode", json!({"mode": "scm"}))),
                ),
                (
                    "NAV",
                    "",
                    nav,
                    mm.map(|_| Do::Patch("NAV", "vehicle/master-mode", json!({"mode": "nav"}))),
                ),
                (
                    "LANDED",
                    "",
                    veh.as_ref().and_then(|v| v.is_landed) == Some(true),
                    None,
                ),
                (
                    "GEAR",
                    "DOWN",
                    gear_out == Some(true),
                    gear_out
                        .map(|c| Do::Patch("GEAR", "vehicle/landing-gear", json!({"gear": !c}))),
                ),
                (
                    "VTOL",
                    "",
                    vtol_out == Some(true),
                    vtol_out
                        .map(|c| Do::Patch("VTOL", "vehicle/landing-gear", json!({"vtol": !c}))),
                ),
                (
                    "DECPL",
                    "",
                    has(a.coupled) && !active(a.coupled),
                    a.coupled.map(|c| {
                        Do::Patch(
                            "DECPL",
                            "vehicle/flight/assists",
                            json!({"coupled": !c.active}),
                        )
                    }),
                ),
                ("CRUISE", "", active(a.cruise), None),
                (
                    "ESP",
                    "",
                    active(a.esp),
                    a.esp.map(|c| {
                        Do::Patch("ESP", "vehicle/flight/assists", json!({"esp": !c.active}))
                    }),
                ),
                (
                    "G-SAFE",
                    "",
                    active(a.g_safe),
                    a.g_safe.map(|c| {
                        Do::Patch(
                            "G-SAFE",
                            "vehicle/flight/assists",
                            json!({"g_safe": !c.active}),
                        )
                    }),
                ),
                ("SPD LIM", "", active(a.speed_limiter), None),
                ("BOOST", "ON", boost.is_some_and(|b| b.engaged), None),
                (
                    "GMBL",
                    "LOCK",
                    weapons.as_ref().is_some_and(|w| w.settings.gimbals_locked),
                    None,
                ),
                (
                    "DOORS",
                    "OPEN",
                    doors.and_then(|d| d.open) == Some(true),
                    None,
                ),
                (
                    "DOORS",
                    "LOCKED",
                    doors.and_then(|d| d.locked) == Some(true),
                    None,
                ),
                (
                    "HDLT",
                    "",
                    lights.is_some_and(|l| l.on),
                    lights.map(|l| Do::Patch("HDLT", "vehicle/lights", json!({"on": !l.on}))),
                ),
            ];
            let mut adv = adv.into_iter();
            loop {
                let chunk: Vec<_> = adv.by_ref().take(3).collect();
                if chunk.is_empty() {
                    break;
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (a, b, on, act) in chunk {
                        let clickable = act.is_some() && writable;
                        let lamp = if on { Lamp::Advisory } else { Lamp::Off };
                        let resp =
                            w::annunciator(ui, vec2(tw, th), a, b, lamp, false, clickable, t);
                        if resp.clicked()
                            && let Some(d) = act
                        {
                            todo.push(d);
                        }
                    }
                });
            }
            section(ui, "countermeasures");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let d = cm.and_then(|c| c.decoy);
                let n = cm.and_then(|c| c.noise);
                let low = d.is_some_and(|x| x < 5) || n.is_some_and(|x| x < 2);
                w::annunciator(
                    ui,
                    vec2(tw, th),
                    "DECOY",
                    &d.map_or("—".into(), |x| x.to_string()),
                    if d.is_some_and(|x| x > 0) {
                        Lamp::Advisory
                    } else {
                        Lamp::Off
                    },
                    false,
                    false,
                    t,
                );
                w::annunciator(
                    ui,
                    vec2(tw, th),
                    "NOISE",
                    &n.map_or("—".into(), |x| x.to_string()),
                    if n.is_some_and(|x| x > 0) {
                        Lamp::Advisory
                    } else {
                        Lamp::Off
                    },
                    false,
                    false,
                    t,
                );
                w::annunciator(
                    ui,
                    vec2(tw, th),
                    "CM",
                    "LOW",
                    if low { Lamp::Caution } else { Lamp::Off },
                    false,
                    false,
                    t,
                );
            });
        });
    }

    pub(crate) fn landing(&self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let writable = self.writable();
        let actions: Vec<GameAction> = self
            .ship_actions
            .as_ref()
            .map(|list| {
                list.iter()
                    .filter(|a| {
                        a.category.contains("docking")
                            || a.category.contains("hailing")
                            || a.name.contains("landing_request")
                            || a.name.contains("atc")
                            || a.name.contains("dock")
                    })
                    .take(4)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        cell_card(ui, "LANDING / DOCKING", ACCENT, |ui| {
            let bw = (ui.available_width() - 8.0) / 2.0;
            let bh = ((ui.available_height() - 8.0) / 2.0).clamp(34.0, 52.0);
            if actions.is_empty() {
                ui.horizontal(|ui| {
                    w::slant_button(
                        ui,
                        vec2(bw, bh),
                        "REQUEST LANDING",
                        &self.tr("not-available"),
                        ACCENT,
                        false,
                        0.0,
                    )
                    .on_hover_text(self.readonly_tip());
                    w::slant_button(
                        ui,
                        vec2(bw, bh),
                        "REQUEST DOCKING",
                        &self.tr("not-available"),
                        ACCENT,
                        false,
                        0.0,
                    );
                });
                return;
            }
            for chunk in actions.chunks(2) {
                ui.horizontal(|ui| {
                    for a in chunk {
                        let title = a
                            .name
                            .trim_start_matches("v_")
                            .replace('_', " ")
                            .to_uppercase();
                        let resp = w::slant_button(
                            ui,
                            vec2(bw, bh),
                            &title,
                            &a.category,
                            ACCENT,
                            writable,
                            0.0,
                        );
                        if resp.clicked() {
                            todo.push(Do::Post(
                                "ACTION",
                                format!("vehicle/actions/{}", a.name),
                                json!({}),
                            ));
                        }
                    }
                });
            }
        });
    }

    /// CONTROLS: the ship's switches and one-shot commands (those the MFD bezel had); a lit
    /// tile is on. Commands only on a click, never from telemetry.
    pub(crate) fn controls(&self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let lights = self.live.data::<Lights>("vehicle/lights");
        let hud = self.live.data::<Hud>("vehicle/hud");
        let doors = self.live.data::<Doors>("vehicle/doors");
        let writable = self.writable();
        let t = ui.input(|i| i.time);
        let open = doors.and_then(|d| d.open);
        let locked = doors.and_then(|d| d.locked);
        let post = |label: &'static str, path: &str| Some(Do::Post(label, path.into(), json!({})));
        let tiles: [(&'static str, &'static str, bool, Option<Do>); 7] = [
            ("QT", "ENGAGE", false, post("QT", "vehicle/quantum/engage")),
            ("PING", "RADAR", false, post("PING", "vehicle/radar/ping")),
            (
                "HDLT",
                "",
                lights.is_some_and(|l| l.on),
                lights.map(|l| Do::Patch("HDLT", "vehicle/lights", json!({"on": !l.on}))),
            ),
            (
                "LT AMP",
                "",
                hud.is_some_and(|h| h.night_vision),
                hud.map(|h| {
                    Do::Patch(
                        "LT AMP",
                        "vehicle/hud",
                        json!({"night_vision": !h.night_vision}),
                    )
                }),
            ),
            (
                "DOORS",
                if open == Some(true) { "OPEN" } else { "" },
                open == Some(true),
                open.map(|c| {
                    let mut b = json!({"open": !c});
                    if !c {
                        b["confirm"] = json!(true);
                    }
                    Do::Patch("DOORS", "vehicle/doors", b)
                }),
            ),
            (
                "DR LK",
                if locked == Some(true) { "LOCKED" } else { "" },
                locked == Some(true),
                locked.map(|c| {
                    let mut b = json!({"locked": !c});
                    if c {
                        b["confirm"] = json!(true);
                    }
                    Do::Patch("DR LK", "vehicle/doors", b)
                }),
            ),
            (
                "FLASH LT",
                "",
                false,
                post("FLASH LT", "player/flashlight/toggle"),
            ),
        ];
        cell_card(ui, "CONTROLS", ACCENT, |ui| {
            let tw = (ui.available_width() - 3.0 * 6.0) / 4.0;
            let th = ((ui.available_height() - 6.0) / 2.0).clamp(24.0, 52.0);
            let mut tiles = tiles.into_iter();
            for _ in 0..2 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (a, b, on, act) in tiles.by_ref().take(4) {
                        let clickable = act.is_some() && writable;
                        let lamp = if on { Lamp::Advisory } else { Lamp::Off };
                        let resp =
                            w::annunciator(ui, vec2(tw, th), a, b, lamp, false, clickable, t)
                                .on_hover_text(self.readonly_tip());
                        if resp.clicked()
                            && clickable
                            && let Some(d) = act
                        {
                            todo.push(d);
                        }
                    }
                });
            }
        });
    }

    pub(crate) fn emergency(&mut self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let writable = self.writable();
        let mut fire: Option<&'static str> = None;
        let mut down_ids: Vec<&'static str> = Vec::new();
        let progress = |id: &str, holds: &std::collections::HashMap<&'static str, Instant>| {
            holds
                .get(id)
                .map_or(0.0, |t| t.elapsed().as_secs_f32() / HOLD.as_secs_f32())
        };
        let holds = self.holds.clone();
        cell_card(ui, "EMERGENCY", BAD, |ui| {
            let bw = (ui.available_width() - 8.0) / 2.0;
            let bh = (ui.available_height() - 4.0).clamp(34.0, 50.0);
            ui.horizontal(|ui| {
                for (id, title, sub) in [
                    ("exit", "EXIT", "HOLD 1.5 s"),
                    ("eject", "EJECT", "HOLD 1.5 s"),
                ] {
                    let resp = w::slant_button(
                        ui,
                        vec2(bw, bh),
                        title,
                        sub,
                        BAD,
                        writable,
                        progress(id, &holds).min(1.0),
                    );
                    if resp.is_pointer_button_down_on() {
                        down_ids.push(id);
                        if progress(id, &holds) >= 1.0 {
                            fire = Some(id);
                        }
                    }
                }
            });
        });
        // Holding starts the timer; releasing resets it; a full hold fires once.
        self.holds
            .retain(|id, _| down_ids.contains(id) || id.ends_with("-done"));
        for id in down_ids {
            if !self.holds.contains_key(id) && !self.holds.contains_key(done(id)) {
                self.holds.insert(id, Instant::now());
            }
        }
        if !self.holds.contains_key("exit") {
            self.holds.remove("exit-done");
        }
        if !self.holds.contains_key("eject") {
            self.holds.remove("eject-done");
        }
        if let Some(id) = fire
            && !self.holds.contains_key(done(id))
        {
            self.holds.insert(done(id), Instant::now());
            let path = if id == "eject" {
                "vehicle/emergency/eject"
            } else {
                "vehicle/emergency/exit"
            };
            todo.push(Do::Post(
                if id == "eject" { "EJECT" } else { "EXIT" },
                path.into(),
                json!({"confirm": true}),
            ));
        }
    }
}

fn done(id: &str) -> &'static str {
    if id == "eject" {
        "eject-done"
    } else {
        "exit-done"
    }
}

/// The operator mode as an MFD shows it: NAV has QT, FLT, SCN; SCM has GUN, MSL, SCN.
/// How long CONNECTING shows after getting into a seat or out of it.
const CONNECTING_S: f64 = 2.0;

/// Whether an MFD (`flight` or the ship one) shows CONNECTING: for [`CONNECTING_S`] after the
/// player went from on foot to a seat or back (`on_foot` None while the game does not say).
/// Asks for repaints while it shows.
fn seat_change(ctx: &egui::Context, mfd: &str, on_foot: Option<bool>, t: f64) -> bool {
    let id = egui::Id::unique(("sccopilot-mfd-seat", mfd));
    // (last known on foot, time of the last change)
    let (last, since) = ctx
        .data(|d| d.get_temp::<(Option<bool>, f64)>(id))
        .unwrap_or((on_foot, f64::NEG_INFINITY));
    let since = match (last, on_foot) {
        (Some(a), Some(b)) if a != b => t,
        _ => since,
    };
    ctx.data_mut(|d| d.insert_temp(id, (on_foot.or(last), since)));
    let on = t - since < CONNECTING_S;
    if on {
        ctx.request_repaint();
    }
    on
}

/// The bar under an MFD as a share of its side.
pub const MFD_BAR: f32 = 0.08;

/// Under an MFD: the page's name between the arrows that turn the pages (a click or a touch).
fn page_bar(ui: &egui::Ui, bar: Rect, mfd: &'static str, label: &str, k: f32, todo: &mut Vec<Do>) {
    let p = ui.painter();
    p.rect_filled(bar, 0.0, BG_DEEP);
    p.rect_stroke(bar, 0.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let fs = (bar.height() * 0.45).max(9.0);
    p.text(
        bar.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(fs),
        ACCENT,
    );
    let key_w = (bar.height() * 2.2).min(bar.width() * 0.3);
    for (left, action, glyph) in [
        (true, Action::MfdPrev(mfd), sc_ui::icon::CARET_LEFT),
        (false, Action::MfdNext(mfd), sc_ui::icon::CARET_RIGHT),
    ] {
        let r = if left {
            Rect::from_min_size(bar.min, vec2(key_w, bar.height()))
        } else {
            Rect::from_min_size(
                pos2(bar.right() - key_w, bar.top()),
                vec2(key_w, bar.height()),
            )
        }
        .shrink(3.0 * k);
        let resp = ui.interact(
            r,
            egui::Id::unique(("mfd-page-key", mfd, left)),
            egui::Sense::click(),
        );
        let lit = resp.is_pointer_button_down_on();
        let c = if lit || resp.hovered() { GLOW } else { MUTED };
        if lit {
            p.rect_filled(r, 2.0, GLOW.gamma_multiply(0.18));
        }
        p.rect_stroke(
            r,
            2.0,
            Stroke::new(1.0, c.gamma_multiply(0.6)),
            StrokeKind::Inside,
        );
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(fs * 1.2),
            c,
        );
        if resp.clicked() {
            todo.push(Do::Action(action));
        }
    }
}

/// The display while it connects: CONNECTING in green, pulsing.
fn connecting_screen(p: &egui::Painter, display: Rect, t: f64) {
    p.rect_filled(display, 4.0, BG_DEEP);
    let pulse = 0.35 + 0.65 * (0.5 + 0.5 * (t * std::f64::consts::TAU * 1.2).cos() as f32);
    p.text(
        display.center(),
        Align2::CENTER_CENTER,
        "CONNECTING",
        FontId::proportional((display.width() / 11.0).max(12.0)),
        OK.gamma_multiply(pulse),
    );
}

/// The display without telemetry: red diagonal hatching, a red border and NO CONNECTION in two
/// lines.
fn no_connection(p: &egui::Painter, display: Rect, k: f32) {
    p.rect_filled(display, 4.0, BG_DEEP);
    let clip = p.with_clip_rect(display);
    let step = (18.0 * k).max(8.0);
    let stroke = Stroke::new((5.0 * k).max(2.0), BAD.gamma_multiply(0.12));
    let mut x = display.left() - display.height();
    while x < display.right() {
        clip.line_segment(
            [
                pos2(x, display.bottom()),
                pos2(x + display.height(), display.top()),
            ],
            stroke,
        );
        x += step;
    }
    p.rect_stroke(display, 4.0, Stroke::new(3.0, BAD), StrokeKind::Inside);
    let size = (display.width() / 11.0).max(12.0);
    for (text, dy) in [("NO", -0.6), ("CONNECTION", 0.6)] {
        p.text(
            display.center() + vec2(0.0, dy * size),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(size),
            BAD,
        );
    }
}

pub fn mode_label(m: OperatorMode) -> Option<&'static str> {
    Some(match m {
        OperatorMode::QuantumNavigation => "QT",
        OperatorMode::Flight => "FLT",
        OperatorMode::Scanning => "SCN",
        OperatorMode::Combat => "GUN",
        OperatorMode::Missile => "MSL",
        OperatorMode::Mining => "MIN",
        OperatorMode::Salvage => "SALV",
        OperatorMode::Refuel => "REF",
        OperatorMode::Turret => "TUR",
        OperatorMode::Inactive | OperatorMode::Unknown => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_labels() {
        assert_eq!(mode_label(OperatorMode::QuantumNavigation), Some("QT"));
        assert_eq!(mode_label(OperatorMode::Combat), Some("GUN"));
        assert_eq!(mode_label(OperatorMode::Missile), Some("MSL"));
        assert_eq!(mode_label(OperatorMode::Inactive), None);
    }

    #[test]
    fn ship_status_order_and_warnings() {
        let power = Power {
            powerplants: true,
            engines: true,
            shield_generators: true,
            ..Default::default()
        };
        let ann = Warnings {
            thr: WarningLevel::MajorFlashing,
            qdrv: WarningLevel::Nominal,
            ..Default::default()
        };
        let s = ship_status(Some(&power), Some(&ann), true);
        assert_eq!(s[0].0, "PWR PLANT");
        assert!(s[0].1 == Lamp::Advisory);
        // Engines on, but the game's THR warning flashes: red, flashing.
        assert!(s[1].1 == Lamp::Warning && s[1].2);
        assert!(s[4].1 == Lamp::Off, "weapons off");
        assert!(s[5].1 == Lamp::Advisory, "quantum drive nominal");
        // No telemetry: everything dark.
        assert!(
            ship_status(None, None, false)
                .iter()
                .all(|l| l.1 == Lamp::Off)
        );
    }
}
