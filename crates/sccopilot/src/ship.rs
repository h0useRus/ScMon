//! SHIP blocks: POWER (switches, status), FUEL, the MFDs (the display, the arrows under it or a
//! right click on it turn its page: NAVIGATION, STATUS, WEAPONS, SHIP), ANNUNCIATORS (caution/warning, advisory, countermeasures),
//! LANDING/DOCKING and EMERGENCY.

use std::time::Duration;

use egui::{Align2, FontId, Rect, Stroke, StrokeKind, pos2, vec2};
use sc_ui::{Skinned as _, col};
use scmon_model::*;
use serde_json::json;

use crate::actions::Action;
use crate::app::{CoPilot, MfdPage, cell_card};
use crate::character::JournalType;
use crate::emergency;
use crate::widgets::{self as w, Lamp};

/// What a click asked for, handled after drawing.
#[derive(Clone)]
pub(crate) enum Do {
    Patch(&'static str, &'static str, serde_json::Value),
    Post(&'static str, String, serde_json::Value),
    /// The first tap on a dangerous button: the second one sends it.
    Arm(&'static str),
    /// An emergency action ScMon does not take from here yet: the player is asked to allow it.
    AskEmergency,
    /// An action ([crate::actions]): an MFD's page.
    Action(Action),
    /// Journal entries closed (seq, time).
    Dismiss(Vec<(u64, i64)>),
    /// The journal's CLEAR: everything so far but what the filter hides.
    ClearJournal,
    /// A type of journal entries shown or not (the journal's filter).
    ShowJournal(JournalType, bool),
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
        _ if on.is_none() => (label, Lamp::Unknown, false),
        _ => (label, Lamp::Off, false),
    })
}

/// A spaceship nobody has started yet (just spawned, cold and dark): the game sends its power
/// plant as on already, but none of what a start brings up.
fn not_started(p: &Power, kind: VehicleKind) -> bool {
    kind == VehicleKind::Spaceship && p.powerplants && !p.engines && !p.weapons && !p.sensors
}

/// The hydrogen fuel, if the game says: with the engines off it sends 0, whatever is in the tank.
fn hydrogen(fuel: Option<&Fuel>, power: Option<&Power>) -> Option<f32> {
    let f = fuel?.hydrogen_ratio;
    (f > 0.0 || power.is_none_or(|p| p.engines)).then_some(f)
}

/// The caution / warning lamps (ANNUNCIATORS, WARNINGS): caption, second line, lamp and
/// flashing.
fn caution_lamps(
    warn: Option<&Warnings>,
    hydrogen: Option<f32>,
    boost: Option<&Boost>,
) -> [(&'static str, &'static str, (Lamp, bool)); 12] {
    let wl =
        |f: fn(&Warnings) -> WarningLevel| warn.map_or((Lamp::Unknown, false), |w| lamp_of(f(w)));
    let caution = |on: Option<bool>| match on {
        Some(true) => Lamp::Caution,
        Some(false) => Lamp::Off,
        None => Lamp::Unknown,
    };
    let low_fuel = caution(hydrogen.map(|f| f < 0.15));
    let crit = caution(boost.map(|b| b.critical));
    [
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
        ("FUEL", "LOW H₂", (low_fuel, false)),
        ("BOOST", "CRIT", (crit, true)),
    ]
}

/// One tile of a strip: caption, second line, lamp, flashing, what a click does.
pub(crate) type Tile = (&'static str, &'static str, Lamp, bool, Option<Do>);

/// One of the ship's main systems: what it is, and what a click does.
pub(crate) type System = (w::System, Option<Do>);

/// Tiles in the grid that suits the block (a strip, or a column when it is narrow and tall);
/// a click on a tile with an action (and ScMon writable) pushes it.
fn tile_strip(
    ui: &mut egui::Ui,
    tiles: Vec<Tile>,
    writable: bool,
    tip: &str,
    t: f64,
    todo: &mut Vec<Do>,
) {
    let cells = grid(tiles.len().max(1), ui.available_size(), TILE_GAP);
    tile_grid(ui, tiles, cells, writable, tip, t, todo);
}

const TILE_GAP: f32 = 6.0;

/// Tiles in `(columns, rows)`.
fn tile_grid(
    ui: &mut egui::Ui,
    tiles: Vec<Tile>,
    (per_row, rows): (usize, usize),
    writable: bool,
    tip: &str,
    t: f64,
    todo: &mut Vec<Do>,
) {
    let gap = TILE_GAP;
    let tw = (ui.available_width() - gap * (per_row as f32 - 1.0)) / per_row as f32;
    // On a tablet the tiles fill the space under the MFDs.
    // A block taller than wide is filled as well; a strip's tiles stay low.
    let tallest = if crate::MOBILE {
        170.0
    } else if ui.available_height() > ui.available_width() {
        110.0
    } else {
        64.0
    };
    let th =
        ((ui.available_height() - gap * (rows as f32 - 1.0)) / rows as f32).clamp(24.0, tallest);
    // Wide tiles have both texts side by side.
    let two_lines: Vec<bool> = tiles
        .chunks(per_row)
        .map(|row| tw < 110.0 && row.iter().any(|(_, sub, ..)| !sub.is_empty()))
        .collect();
    let mut tiles = tiles.into_iter();
    // Rows exactly as high as their tiles: the theme's minimum is higher than the lowest ones.
    let min_row = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 0.0);
    for th in row_heights(th, &two_lines) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (a, b, lamp, flashing, act) in tiles.by_ref().take(per_row) {
                let clickable = act.is_some() && writable;
                let tile = (a, b, lamp, flashing, act);
                let mut resp = tile_button(ui, vec2(tw, th), &tile, clickable, t);
                let act = tile.4;
                if act.is_some() {
                    resp = resp.on_hover_text(tip);
                }
                if resp.clicked()
                    && clickable
                    && let Some(d) = act
                {
                    todo.push(d);
                }
            }
        });
    }
    ui.spacing_mut().interact_size.y = min_row;
}

/// One tile: an emergency action's in its hazard frame, else an annunciator.
fn tile_button(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    (a, b, lamp, flashing, act): &Tile,
    clickable: bool,
    t: f64,
) -> egui::Response {
    if emergency::glyph(a).is_none() {
        return w::annunciator(ui, size, a, b, *lamp, *flashing, clickable, t);
    }
    let state = match act {
        _ if *flashing => emergency::State::Armed,
        Some(Do::AskEmergency) if clickable => emergency::State::Locked,
        Some(_) if clickable => emergency::State::Ready,
        _ => emergency::State::Off,
    };
    emergency::button(ui, size, a, state, clickable, t)
}

/// The heights of rows that are `even` high on average: when that is too low for two lines of
/// text, the rows with two get more from the others.
fn row_heights(even: f32, two_lines: &[bool]) -> Vec<f32> {
    const TWO: f32 = 34.0;
    const ONE: f32 = 24.0;
    let tall = two_lines.iter().filter(|t| **t).count() as f32;
    let low = two_lines.len() as f32 - tall;
    if even >= TWO || tall == 0.0 || low == 0.0 {
        return vec![even; two_lines.len()];
    }
    let spare = (even - ONE).max(0.0) * low;
    let more = (TWO - even).min(spare / tall);
    let less = more * tall / low;
    two_lines
        .iter()
        .map(|t| if *t { even + more } else { even - less })
        .collect()
}

/// Columns and rows for `n` tiles in `size`: the largest tiles, a tile counted by the smaller
/// of its height and a third of its width (they read best about three times as wide as high).
fn grid(n: usize, size: egui::Vec2, gap: f32) -> (usize, usize) {
    // Full rows only: no half-empty last row.
    (1..=n)
        .filter(|cols| n.is_multiple_of(*cols))
        .map(|cols| {
            let rows = n.div_ceil(cols);
            let tw = (size.x - gap * (cols as f32 - 1.0)) / cols as f32;
            let th = (size.y - gap * (rows as f32 - 1.0)) / rows as f32;
            (cols, rows, (tw / 3.0).min(th))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map_or((n, 1), |(c, r, _)| (c, r))
}

/// Columns and rows for `n` warning lamps in `size`: two columns in a tall block, two lines in a
/// wide one; a block too small for that, or about square, gets what suits it ([grid]).
fn lamp_grid(n: usize, size: egui::Vec2, gap: f32) -> (usize, usize) {
    const LEAST: egui::Vec2 = egui::vec2(70.0, 34.0);
    let half = n.div_ceil(2).max(1);
    let cells = if size.y >= size.x * 1.6 {
        (2, half)
    } else if size.x >= size.y * 1.6 {
        (half, 2)
    } else {
        return grid(n, size, gap);
    };
    let tile = |space: f32, count: usize| (space - gap * (count as f32 - 1.0)) / count as f32;
    if tile(size.x, cells.0) >= LEAST.x && tile(size.y, cells.1) >= LEAST.y {
        cells
    } else {
        grid(n, size, gap)
    }
}

fn lamp_of(l: WarningLevel) -> (Lamp, bool) {
    if l.is_major() {
        (Lamp::Warning, l.is_flashing())
    } else if l.is_minor() {
        (Lamp::Caution, l.is_flashing())
    } else if l == WarningLevel::Unknown {
        (Lamp::Unknown, false)
    } else {
        (Lamp::Off, false)
    }
}

impl CoPilot {
    /// Runs what the clicks asked for, after drawing.
    pub(crate) fn apply(&mut self, todo: Vec<Do>) {
        for d in todo {
            match d {
                Do::Patch(label, res, body) => self.cmd.patch(label, res, body),
                Do::Post(label, path, body) => {
                    self.armed = None;
                    self.cmd.post(label, path, body);
                }
                Do::Arm(label) => self.armed = Some((label, std::time::Instant::now())),
                Do::AskEmergency => self.ask_emergency(),
                Do::Action(a) => self.run_action(a),
                Do::Dismiss(entries) => self.dismissed.extend(entries),
                Do::ShowJournal(t, show) => {
                    if show {
                        self.settings.journal_hidden.remove(t.id());
                    } else {
                        self.settings.journal_hidden.insert(t.id().into());
                    }
                    crate::settings::save(&self.settings);
                }
                Do::ClearJournal => {
                    let hidden = &self.settings.journal_hidden;
                    let (kept, shown): (Vec<_>, Vec<_>) = self
                        .live
                        .events
                        .iter()
                        .partition(|e| JournalType::of(e.kind).hidden(hidden));
                    if kept.is_empty() {
                        self.cleared_at_ms = shown.first().map_or(0, |e| e.at_unix_ms);
                    } else {
                        self.dismissed
                            .extend(shown.iter().map(|e| (e.seq, e.at_unix_ms)));
                    }
                }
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

    /// An MFD: the square display, its page's name between two
    /// arrows under it.
    pub(crate) fn mfd(&mut self, ui: &mut egui::Ui, todo: &mut Vec<Do>, id: &'static str) {
        let page = self.mfd_page(id);
        // The NAVIGATION page has the operator mode and the warnings; the others are displays
        // of their own.
        // On foot the biometrics have the warnings instead.
        let on_foot = self.left_seat;
        let nav = page == MfdPage::Navigation || on_foot && page == MfdPage::Biometrics;
        let shields = self.live.data::<Shields>("vehicle/shields");
        // The display's warning area (border, messages in its top half).
        let mut warnings = self.messages.shown();
        warnings.retain(|w| !w.ground);
        let test = self.messages.test();
        let loading = self.telemetry() && self.game_loading();
        let linked = self.player_there();
        let player = self.live.data::<Player>("player");
        let op_mode = player
            .as_ref()
            .and_then(|p| p.operator_mode)
            .and_then(mode_label);
        let label = page.label();
        // Getting into a seat or out of it: CONNECTING for a moment, like a suit or cockpit
        // display handing over.
        let connecting = linked
            && seat_change(
                ui.ctx(),
                id,
                player.as_ref().map(|_| on_foot),
                ui.input(|i| i.time),
            );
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
                col::muted(),
            );
            return;
        }
        // The display, square corners like a cockpit MFD: a right click turns to the next
        // page. Under it the page's name between the arrows.
        p.rect_filled(rect, 0.0, col::deep());
        p.skin_backdrop(rect);
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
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
        // every page gives way to NO CONNECTION, or LOADING while the game loads.
        let t = ui.input(|i| i.time);
        if !linked && loading {
            waiting_screen(&p, display, "LOADING", t);
        } else if !linked {
            no_connection(&p, display, k);
        } else if connecting {
            waiting_screen(&p, display, "CONNECTING", t);
        }
        match page {
            _ if !linked || connecting => {}
            MfdPage::Player => self.mfd_player(ui, inner, (13.0 * k).max(8.0), todo),
            MfdPage::Status => {
                let veh = self.live.data::<Vehicle>("vehicle");
                let power = self.live.data::<Power>("vehicle/power");
                let ann = self.live.data::<Warnings>("vehicle/warnings");
                let quantum = self.live.data::<Quantum>("vehicle/quantum");
                let status = ship_status(power.as_ref(), ann.as_ref(), quantum.is_some());
                let look = self.ships.look(&self.client, ui.ctx(), veh.as_ref(), false);
                let data = crate::shipview::ShipData {
                    name: veh.as_ref().map_or("", |v| v.name.as_str()),
                    maker: veh.as_ref().map_or("", |v| v.manufacturer.as_str()),
                    look: &look,
                    hull: veh.as_ref().and_then(|v| v.health_ratio),
                    faces: shields.as_ref().map(|s| s.faces.as_slice()),
                    shield: shields.as_ref().map(|s| s.level_ratio),
                    status: &status,
                };
                let fs = (13.0 * k).max(8.0);
                crate::shipview::ship_page(ui, inner, &data, fs, t);
                // The pilot's CrimeStat and the zones, top left as on the visor.
                let player = self.live.data::<Player>("player");
                let loc = self.live.data::<Location>("player/location");
                let bh = fs * 2.4;
                let at = inner.left_top() + vec2(fs * 0.6, fs * 0.6);
                let br = Rect::from_min_size(at, vec2(bh * 0.85, bh));
                crate::playerview::crime_badge(&p, br, player.map(|p| p.crime_stat));
                if let Some(l) = loc {
                    let zones = crate::playerview::Zones::of(&l);
                    let at = pos2(br.right() + fs * 0.6, br.center().y);
                    zones.marks(&p, at, bh * 0.42, fs * 0.4);
                    if let Some(j) = &l.jurisdiction {
                        let w = inner.width() * 0.3;
                        let g =
                            crate::playerview::line(&p, &j.name, fs * 0.9, sc_ui::col::muted(), w);
                        p.galley(
                            br.left_bottom() + vec2(0.0, fs * 0.3),
                            g,
                            sc_ui::col::muted(),
                        );
                    }
                }
            }
            MfdPage::Biometrics => self.mfd_bio(ui, inner),
            MfdPage::Server => self.mfd_server(ui, inner, (13.0 * k).max(8.0)),
            MfdPage::Navigation => self.mfd_flight(ui, inner, op_mode),
            MfdPage::Weapons => self.mfd_weapons(ui, inner, (13.0 * k).max(8.0), todo),
            MfdPage::Ship => {
                let veh = self.live.data::<Vehicle>("vehicle");
                let look = self.ships.look(&self.client, ui.ctx(), veh.as_ref(), true);
                let fs = (13.0 * k).max(8.0);
                crate::shipview::ship_card(ui, inner, veh.as_ref(), &look, fs);
            }
        }
        if !linked || connecting {
            warnings.clear();
        }
        // One being tried out shows on any of them, over the real ones.
        if let Some(test) = test {
            warnings.retain(|w| w.id != test.id);
            warnings.insert(0, test);
        }
        if nav {
            crate::pfd::warning_area(&p, display, inner, &warnings, (13.0 * k).max(8.0), t);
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
        let messages = self.messages.shown();
        let data = crate::pfd::PfdData {
            flight: f.as_ref(),
            assists: assists.as_ref(),
            landed: veh.as_ref().and_then(|v| v.is_landed),
            kind: veh.as_ref().map_or(VehicleKind::Unknown, |v| v.kind),
            quantum: quantum.as_ref(),
            quantum_fuel: fuel.as_ref().and_then(|f| f.quantum_ratio),
            hydrogen_fuel: hydrogen(fuel.as_ref(), power.as_ref()),
            qt_mode,
            marker: marker.as_ref(),
            terrain: messages.iter().find(|m| m.ground),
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

    /// BIOMETRICS page.
    fn mfd_bio(&self, ui: &mut egui::Ui, r: Rect) {
        let data = self.bio_data();
        let t = ui.input(|i| i.time);
        let (resp, part) = crate::bio::bio(ui, r, &data, t);
        if let Some(part) = part {
            self.tell_part(resp, &data, part);
        }
    }

    /// ScMon answers, it has the game's telemetry, and the frames carry the player with a name
    /// (in the menus and while the game loads they come without one, and with empty values).
    fn player_there(&self) -> bool {
        let actor = self.live.get::<Player>("player");
        self.telemetry()
            && !actor.meta.stale
            && actor
                .data
                .and_then(|p| p.name)
                .is_some_and(|n| !n.trim().is_empty())
    }

    pub(crate) fn bio_data(&self) -> crate::bio::BioData {
        if !self.player_there() {
            return crate::bio::BioData {
                vitals: None,
                environment: None,
                locomotion: Locomotion::Unknown,
            };
        }
        let player = self.live.data::<Player>("player");
        crate::bio::BioData {
            vitals: self.live.data::<Vitals>("player/vitals"),
            environment: self.live.data::<Environment>("player/environment"),
            locomotion: player.map_or(Locomotion::Unknown, |p| p.locomotion),
        }
    }

    /// One part of the biometrics alone ([crate::canvas::BIO]).
    pub(crate) fn one_bio(&self, ui: &mut egui::Ui, r: Rect, data: &crate::bio::BioData, i: usize) {
        let t = ui.input(|i| i.time);
        if let Some((resp, part)) = crate::bio::part(ui, r, data, i, t) {
            self.tell_part(resp, data, part);
        }
    }

    /// The body part under the pointer and its injury.
    fn tell_part(&self, resp: egui::Response, data: &crate::bio::BioData, part: BodyPart) {
        let state = match data.vitals.as_ref().and_then(|v| v.injuries.as_ref()) {
            Some(i) => self.injury_name(i.get(part)),
            None => self.tr("injury-unknown"),
        };
        resp.on_hover_text(format!("{} — {state}", self.part_name(part)));
    }

    /// PLAYER page: the player and the tracked contract.
    fn mfd_player(&self, ui: &mut egui::Ui, r: Rect, fs: f32, todo: &mut Vec<Do>) {
        let room = self.with_player(ui.ctx(), |data| {
            crate::playerview::player_page(ui.painter(), r, data, fs)
        });
        // The journal in the room the page leaves for it.
        if room.height() > fs * 3.0 {
            self.journal_in(ui, room, fs, todo);
        }
    }

    /// One part of the PLAYER page alone ([crate::canvas::PLAYER]).
    pub(crate) fn one_player(&self, ui: &mut egui::Ui, r: Rect, i: usize, todo: &mut Vec<Do>) {
        let room = self.with_player(ui.ctx(), |data| {
            crate::playerview::part(ui.painter(), r, data, i)
        });
        if let Some((room, fs)) = room {
            self.journal_in(ui, room, fs, todo);
        }
    }

    fn journal_in(&self, ui: &mut egui::Ui, room: Rect, fs: f32, todo: &mut Vec<Do>) {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("mfd-journal")
                .max_rect(room)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(room.intersect(ui.clip_rect()));
        // The journal block's own sizes; larger only on a large MFD.
        self.journal_list(
            &mut child,
            Some(&self.tr("journal")),
            (fs / 13.0).max(1.0),
            todo,
        );
    }

    /// What the PLAYER page shows.
    fn with_player<R>(
        &self,
        ctx: &egui::Context,
        show: impl FnOnce(&crate::playerview::PlayerData) -> R,
    ) -> R {
        // Nothing of the empty values without a player: the balance would count up from 0.
        let there = self.player_there();
        let player = self.live.data::<Player>("player").filter(|_| there);
        let wallet = self.live.data::<Wallet>("wallet").filter(|_| there);
        // The balance counts to a new value instead of jumping.
        let counted = wallet.map(|w| {
            crate::widgets::counting(ctx, egui::Id::unique("wallet-count"), w.balance_auec)
        });
        let loc = self
            .live
            .data::<Location>("player/location")
            .filter(|_| there);
        let contract = self
            .live
            .data::<Contract>("contracts/tracked")
            .filter(|_| there);
        let session = self.live.data::<Session>("session");
        let perf = self.live.data::<Performance>("session/performance");
        let net = self.live.data::<Network>("session/network");
        let places: Vec<&str> = loc
            .as_ref()
            .map(|l| l.hierarchy.iter().map(|p| p.name.as_str()).collect())
            .unwrap_or_default();
        let shard = session.as_ref().and_then(|s| {
            let id = s.shard_id.as_deref();
            (id.is_some() || s.shard_name.is_some())
                .then(|| shard_title(id.unwrap_or("—"), s.shard_name.as_deref()))
        });
        let data = crate::playerview::PlayerData {
            name: player.as_ref().and_then(|p| p.name.as_deref()),
            crime_stat: player.as_ref().map(|p| p.crime_stat),
            balance: counted.map(|c| self.num(c.value)),
            balance_color: counted.map_or(sc_ui::col::glow(), |c| {
                let tint = if c.delta >= 0 {
                    sc_ui::col::ok()
                } else {
                    sc_ui::col::bad()
                };
                sc_ui::col::glow().lerp_to_gamma(tint, if c.progress < 1.0 { 0.6 } else { 0.0 })
            }),
            balance_change: counted.filter(|c| c.delta != 0).map(|c| {
                let sign = if c.delta > 0 { "+" } else { "−" };
                let color = if c.delta > 0 {
                    sc_ui::col::ok()
                } else {
                    sc_ui::col::bad()
                };
                (
                    format!("{sign}{}", self.num(c.delta.abs())),
                    color.gamma_multiply(c.delta_alpha),
                )
            }),
            places: &places,
            jurisdiction: loc
                .as_ref()
                .and_then(|l| l.jurisdiction.as_ref())
                .map(|j| j.name.as_str()),
            zones: loc
                .as_ref()
                .map(crate::playerview::Zones::of)
                .unwrap_or_default(),
            contract: contract.as_ref().map(|c| crate::playerview::ContractData {
                title: &c.title,
                giver: &c.giver,
                objective: c.objective.as_deref(),
                done: c.objectives_completed,
                total: c.objectives_total,
                progress: c.progress_ratio,
                left: c.seconds_left.map(time_left),
            }),
            shard: shard.as_deref(),
            fps: perf.map(|p| p.fps),
            ping_ms: net.as_ref().and_then(|n| n.ping_ms),
            server_fps: net.as_ref().and_then(|n| n.server_fps),
        };
        show(&data)
    }

    /// The caution / warning lamps, in the order of [crate::canvas::LAMPS].
    pub(crate) fn lamp_tiles(&self) -> Vec<Tile> {
        let warn = self.live.data::<Warnings>("vehicle/warnings");
        let fuel = self.live.data::<Fuel>("vehicle/fuel");
        let power = self.live.data::<Power>("vehicle/power");
        let hydrogen = hydrogen(fuel.as_ref(), power.as_ref());
        let boost = self.live.data::<Boost>("vehicle/flight/boost");
        caution_lamps(warn.as_ref(), hydrogen, boost.as_ref())
            .into_iter()
            .map(|(a, b, (lamp, fl))| (a, b, lamp, fl, None))
            .collect()
    }

    /// WARNINGS: the caution / warning lamps alone, in two columns or two lines by the block's
    /// shape.
    pub(crate) fn warning_lamps(&self, ui: &mut egui::Ui) {
        let t = ui.input(|i| i.time);
        let tiles = self.lamp_tiles();
        cell_card(ui, "WARNINGS", col::accent(), |ui| {
            let cells = lamp_grid(tiles.len(), ui.available_size(), TILE_GAP);
            tile_grid(ui, tiles, cells, false, "", t, &mut Vec::new());
        });
    }

    /// ACTIONS: the main ship commands in a strip (below the MFDs); a lit tile is on. Commands
    /// only on a click, never from telemetry.
    pub(crate) fn main_actions(&self, ui: &mut egui::Ui, todo: &mut Vec<Do>) {
        let (tiles, writable) = (self.main_tiles(), self.writable());
        let t = ui.input(|i| i.time);
        let tip = self.readonly_tip();
        cell_card(ui, "ACTIONS", col::accent(), |ui| {
            tile_strip(ui, tiles, writable, &tip, t, todo);
        });
    }

    /// The ship's switches as single buttons, in the order of [crate::canvas::SHIP].
    pub(crate) fn ship_tiles(&self, ctx: &egui::Context) -> Vec<Tile> {
        let mut tiles = self.main_tiles();
        tiles.extend(self.more_actions(ctx));
        tiles
    }

    /// One of them, filling `size`.
    pub(crate) fn ship_button(
        &self,
        ui: &mut egui::Ui,
        size: egui::Vec2,
        tile: &Tile,
        todo: &mut Vec<Do>,
    ) {
        let act = &tile.4;
        let clickable = act.is_some() && self.writable();
        let t = ui.input(|i| i.time);
        let mut resp = tile_button(ui, size, tile, clickable, t);
        if act.is_some() {
            resp = resp.on_hover_text(self.readonly_tip());
        }
        if resp.clicked()
            && clickable
            && let Some(d) = act
        {
            todo.push(d.clone());
        }
    }

    /// The main systems with their warning lamps, in the order of [crate::canvas::SYSTEMS].
    pub(crate) fn systems(&self) -> [System; 4] {
        let power = self.live.data::<Power>("vehicle/power");
        let (mut tiles, lamps) = (self.main_tiles(), self.lamp_tiles());
        let on: [fn(&Power) -> bool; 4] = [
            |p| p.powerplants,
            |p| p.engines,
            |p| p.shield_generators,
            |p| p.weapons,
        ];
        // FLIGHT READY is before the switches, MISL, HIT and PROX before their lamps.
        std::array::from_fn(|i| {
            let (tile, lamp) = (&mut tiles[1 + i], &lamps[3 + i]);
            let system = w::System {
                text: tile.0,
                lamp_text: lamp.0,
                on: power.as_ref().map(on[i]),
                lamp: lamp.2,
            };
            (system, tile.4.take())
        })
    }

    /// One of them, filling `size`; `own_lamp`: with its warning lamp on it.
    pub(crate) fn system_button(
        &self,
        ui: &mut egui::Ui,
        size: egui::Vec2,
        (system, act): &System,
        own_lamp: bool,
        todo: &mut Vec<Do>,
    ) {
        let clickable = act.is_some() && self.writable();
        let mut resp = w::system_button(ui, size, system, own_lamp, clickable);
        if act.is_some() {
            resp = resp.on_hover_text(self.readonly_tip());
        }
        if resp.clicked()
            && clickable
            && let Some(d) = act
        {
            todo.push(d.clone());
        }
    }

    /// On foot or in EVA. The game lists the requests, the quantum drive and the emergency
    /// actions there too, but they are only for someone in a vehicle.
    fn on_foot(&self) -> bool {
        self.left_seat
    }

    /// ScMon answers and has the game's telemetry.
    pub(crate) fn telemetry(&self) -> bool {
        self.live.connected
            && self
                .live
                .data::<SystemStatus>("system/status")
                .is_some_and(|s| s.telemetry_connected)
    }

    /// The game loads: its actions are listed already, but there is no player to act yet.
    fn game_loading(&self) -> bool {
        self.live
            .data::<Session>("session")
            .is_some_and(|s| s.state == GameState::Loading)
    }

    /// In a vehicle, as far as the game says: not on foot, and not while it loads.
    pub(crate) fn aboard(&self) -> bool {
        !self.on_foot() && !self.game_loading()
    }

    /// The main actions; the last two are the requests.
    fn main_tiles(&self) -> Vec<Tile> {
        let power = self.live.data::<Power>("vehicle/power");
        let gear = self.live.data::<LandingGear>("vehicle/landing-gear");
        // A game action from the catalog (5.x) by name, else by a part of its name.
        let action = |exact: &str, part: &str| {
            let list = self.game_actions.as_ref()?;
            list.iter()
                .find(|a| a.name == exact)
                .or_else(|| list.iter().find(|a| a.name.contains(part)))
                .map(|a| a.name.clone())
        };
        let post = |label: &'static str, name: Option<String>| {
            name.map(|n| Do::Post(label, format!("vehicle/actions/{n}"), json!({})))
        };
        let lit = |on: Option<bool>| {
            if on == Some(true) {
                Lamp::Advisory
            } else {
                Lamp::Off
            }
        };
        let on_off = |on: Option<bool>| match on {
            Some(true) => "ON",
            Some(false) => "OFF",
            None => "",
        };
        // A power switch: the other way from now (switching the plant off asks the game to
        // confirm nothing more: the click is the confirmation).
        let switch = |label: &'static str, field: &'static str, on: Option<bool>| {
            on.map(|cur| {
                let mut body = json!({ field: !cur });
                if field == "powerplants" && cur {
                    body["confirm"] = json!(true);
                }
                Do::Patch(label, "vehicle/power", body)
            })
        };
        let plant = power.map(|p| p.powerplants);
        let engines = power.map(|p| p.engines);
        let shields = power.map(|p| p.shield_generators);
        let weapons = power.map(|p| p.weapons);
        let ready = power.map(|p| p.powerplants && p.engines);
        let kind = self.live.data::<Vehicle>("vehicle").map(|v| v.kind);
        // Switching a plant off that does not run does nothing: POWER starts the ship.
        let start = power
            .zip(kind)
            .filter(|(p, k)| not_started(p, *k))
            .and_then(|_| post("FLIGHT READY", action("v_flightready", "flightready")));
        let gear_out = gear.and_then(|g| g.gear).and_then(|d| d.is_out());
        let aboard = self.aboard();
        let request = |label, name| post(label, name).filter(|_| aboard);
        vec![
            (
                "FLIGHT",
                "READY",
                lit(ready),
                false,
                match (ready, action("v_flightready", "flightready")) {
                    (Some(true), _) | (None, _) => None,
                    (Some(false), Some(n)) => post("FLIGHT READY", Some(n)),
                    (Some(false), None) => Some(Do::Patch(
                        "FLIGHT READY",
                        "vehicle/power",
                        json!({"powerplants": true, "engines": true}),
                    )),
                },
            ),
            (
                "POWER",
                on_off(plant),
                lit(plant),
                false,
                start.or_else(|| switch("POWER", "powerplants", plant)),
            ),
            (
                "ENGINES",
                on_off(engines),
                lit(engines),
                false,
                switch("ENGINES", "engines", engines),
            ),
            (
                "SHIELDS",
                on_off(shields),
                lit(shields),
                false,
                switch("SHIELDS", "shield_generators", shields),
            ),
            (
                "WEAPONS",
                on_off(weapons),
                lit(weapons),
                false,
                switch("WEAPONS", "weapons", weapons),
            ),
            (
                "GEAR",
                match gear_out {
                    Some(true) => "DOWN",
                    Some(false) => "UP",
                    None => "",
                },
                lit(gear_out),
                false,
                gear_out.map(|c| Do::Patch("GEAR", "vehicle/landing-gear", json!({"gear": !c}))),
            ),
            (
                "REQUEST",
                "LANDING",
                Lamp::Off,
                false,
                request("REQUEST LANDING", action("v_atc_request", "atc_request")),
            ),
            (
                "REQUEST",
                "DOCKING",
                Lamp::Off,
                false,
                request(
                    "REQUEST DOCKING",
                    action("v_toggle_docking_request", "docking_request"),
                ),
            ),
        ]
    }
}

/// A second tap this soon is a bounce of the first, not a confirmation.
const ARM_MIN: Duration = Duration::from_millis(400);
/// A dangerous button waits this long for its second tap.
const ARM_MAX: Duration = Duration::from_secs(4);

/// What a dangerous button does `since` its first tap (`None`: not tapped yet).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Danger {
    /// A tap arms it.
    Safe,
    /// Armed just now: a tap does nothing yet.
    Settling,
    /// A tap sends the action.
    Armed,
}

fn danger(since: Option<Duration>) -> Danger {
    match since {
        Some(d) if d < ARM_MIN => Danger::Settling,
        Some(d) if d < ARM_MAX => Danger::Armed,
        _ => Danger::Safe,
    }
}

impl CoPilot {
    /// How far the two taps of `label` are ([Do::Arm]).
    pub(crate) fn danger_of(&self, label: &str) -> Danger {
        let armed = self.armed.filter(|(l, _)| *l == label);
        danger(armed.map(|(_, at)| at.elapsed()))
    }

    /// Sends the game's action `name`, if the game takes it now.
    fn post_action(&self, label: &'static str, name: &str, confirm: bool) -> Option<Do> {
        self.can(name).then(|| {
            let body = if confirm {
                json!({"confirm": true})
            } else {
                json!({})
            };
            Do::Post(label, format!("vehicle/actions/{name}"), body)
        })
    }

    /// All doors: lit while open; a tap turns them the other way.
    fn doors_tile(&self) -> Tile {
        let loading = self.game_loading();
        let post =
            |label, name, confirm| self.post_action(label, name, confirm).filter(|_| !loading);
        let lit = |on: bool| if on { Lamp::Advisory } else { Lamp::Off };
        let doors = self.live.data::<Doors>("vehicle/doors").unwrap_or_default();
        (
            "DOORS",
            match doors.open {
                Some(true) => "OPEN",
                Some(false) => "CLOSED",
                None => "OPEN / CLOSE",
            },
            lit(doors.open == Some(true)),
            false,
            // ScMon wants opening and unlocking confirmed; the tap is the confirmation.
            match doors.open {
                Some(true) => post("CLOSE DOORS", "v_close_all_doors", false),
                Some(false) => post("OPEN DOORS", "v_open_all_doors", true),
                None => post("DOORS", "v_toggle_all_doors", true),
            },
        )
    }

    /// The tablet's further actions: lights and quantum drive first, a request, the doors, and the dangerous ones (red,
    /// sent only by a second tap). Each works only when the game lists its action.
    fn more_actions(&self, ctx: &egui::Context) -> Vec<Tile> {
        let post = |label, name, confirm| self.post_action(label, name, confirm);
        let in_vehicle = self.aboard();
        let aboard = |label, name, confirm| post(label, name, confirm).filter(|_| in_vehicle);
        let lit = |on: bool| if on { Lamp::Advisory } else { Lamp::Off };
        let lights = self.live.data::<Lights>("vehicle/lights").map(|l| l.on);
        let doors = self.live.data::<Doors>("vehicle/doors").unwrap_or_default();
        let mut tiles: Vec<Tile> = vec![
            (
                "LIGHTS",
                match lights {
                    Some(true) => "ON",
                    Some(false) => "OFF",
                    None => "",
                },
                lit(lights == Some(true)),
                false,
                lights.map(|on| Do::Patch("LIGHTS", "vehicle/lights", json!({"on": !on}))),
            ),
            (
                "QUANTUM",
                "ENGAGE",
                Lamp::Off,
                false,
                aboard("QUANTUM", "v_toggle_qdrive_engagement", false),
            ),
            (
                "REQUEST",
                "LOADING",
                Lamp::Off,
                false,
                aboard("REQUEST LOADING", "v_atc_loading_area_request", false),
            ),
            self.doors_tile(),
            (
                "DOORS",
                match doors.locked {
                    Some(true) => "LOCKED",
                    Some(false) => "UNLOCKED",
                    None => "LOCK / UNLOCK",
                },
                lit(doors.locked == Some(true)),
                false,
                match doors.locked {
                    Some(true) => post("UNLOCK DOORS", "v_unlock_all_doors", true),
                    Some(false) => post("LOCK DOORS", "v_lock_all_doors", false),
                    None => post("DOOR LOCKS", "v_toggle_all_doorlocks", true),
                },
            ),
        ];
        for (label, name) in [
            ("EMERGENCY EXIT", "v_emergency_exit"),
            ("EJECT", "v_eject"),
            ("SELF DESTRUCT", "v_self_destruct"),
        ] {
            let since = self
                .armed
                .filter(|(l, _)| *l == label)
                .map(|(_, at)| at.elapsed());
            tiles.push(match (aboard(label, name, true), danger(since)) {
                (None, _) => (label, "", Lamp::Off, false, None),
                (Some(_), _) if !self.may_emergency() => {
                    (label, "", Lamp::Warning, false, Some(Do::AskEmergency))
                }
                (Some(_), Danger::Safe) => (label, "", Lamp::Warning, false, Some(Do::Arm(label))),
                (send, state) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    let send = send.filter(|_| state == Danger::Armed);
                    (label, "TAP AGAIN", Lamp::Warning, true, send)
                }
            });
        }
        tiles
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
    p.rect_filled(bar, 0.0, col::deep());
    p.rect_stroke(bar, 0.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    let fs = (bar.height() * 0.45).max(9.0);
    p.text(
        bar.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(fs),
        col::accent(),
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
        let c = if lit || resp.hovered() {
            col::glow()
        } else {
            col::muted()
        };
        if lit {
            p.skin_fill(r, 2.0, col::glow().gamma_multiply(0.18));
        }
        p.skin_frame(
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

/// The display while it waits for data: CONNECTING or LOADING in green, pulsing.
fn waiting_screen(p: &egui::Painter, display: Rect, text: &str, t: f64) {
    p.skin_fill(display, 4.0, col::deep());
    let pulse = 0.35 + 0.65 * (0.5 + 0.5 * (t * std::f64::consts::TAU * 1.2).cos() as f32);
    p.text(
        display.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional((display.width() / 11.0).max(12.0)),
        col::ok().gamma_multiply(pulse),
    );
}

/// The display without telemetry: red diagonal hatching, a red border and NO CONNECTION in two
/// lines.
fn no_connection(p: &egui::Painter, display: Rect, k: f32) {
    p.skin_fill(display, 4.0, col::deep());
    let clip = p.with_clip_rect(display);
    let step = (18.0 * k).max(8.0);
    let stroke = Stroke::new((5.0 * k).max(2.0), col::bad().gamma_multiply(0.12));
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
    p.skin_frame(
        display,
        4.0,
        Stroke::new(3.0, col::bad()),
        StrokeKind::Inside,
    );
    let size = (display.width() / 11.0).max(12.0);
    for (text, dy) in [("NO", -0.6), ("CONNECTION", 0.6)] {
        p.text(
            display.center() + vec2(0.0, dy * size),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(size),
            col::bad(),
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

/// Seconds as `1:05:09` or `4:30`.
fn time_left(s: u64) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_counts_down() {
        assert_eq!(time_left(3_909), "1:05:09");
        assert_eq!(time_left(270), "4:30");
        assert_eq!(time_left(0), "0:00");
    }

    #[test]
    fn an_emergency_action_is_allowed_first() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = CoPilot::new(&cc, Default::default());
        let tiles = app.ship_tiles(&ctx);
        let names = crate::canvas::SHIP.map(|(_, n)| n);
        assert_eq!(tiles.len(), names.len());
        for (t, n) in tiles.iter().zip(names).skip(13) {
            assert_eq!(format!("{} {}", t.0, t.1).trim(), n);
        }
        // The claims `{"scp":["vehicle.status.read"]}` and `{"scp":["vehicle.emergency.write"]}`.
        app.settings.token = "h.eyJzY3AiOlsidmVoaWNsZS5zdGF0dXMucmVhZCJdfQ.s".into();
        assert!(!app.may_emergency());
        app.settings.token = "h.eyJzY3AiOlsidmVoaWNsZS5lbWVyZ2VuY3kud3JpdGUiXX0.s".into();
        assert!(app.may_emergency());
    }

    #[test]
    fn a_dangerous_button_needs_a_second_later_tap() {
        let ms = |n| danger(Some(Duration::from_millis(n)));
        assert_eq!(danger(None), Danger::Safe);
        assert_eq!(ms(150), Danger::Settling);
        assert_eq!(ms(900), Danger::Armed);
        assert_eq!(ms(4000), Danger::Safe);
    }

    #[test]
    fn a_ship_just_spawned_is_not_started() {
        // As recorded in 5.0.205: a C8 Pisces cold and dark.
        let cold = Power {
            powerplants: true,
            coolers: true,
            life_support: true,
            ..Power::default()
        };
        let ship = VehicleKind::Spaceship;
        assert!(not_started(&cold, ship));
        assert!(!not_started(&cold, VehicleKind::Ground));
        // Its power switched off, and on again: a tap is the power switch.
        assert!(!not_started(&Power::default(), ship));
        let on = Power {
            weapons: true,
            shield_generators: true,
            ..cold
        };
        assert!(!not_started(&on, ship));
    }

    #[test]
    fn no_fuel_alarm_with_the_engines_off() {
        let fuel = |f| Fuel {
            hydrogen_ratio: f,
            quantum_ratio: None,
        };
        let engines = |on| Power {
            engines: on,
            ..Power::default()
        };
        let lit = |f, on| {
            let h = hydrogen(Some(&fuel(f)), Some(&engines(on)));
            caution_lamps(None, h, None)[10].2.0 == Lamp::Caution
        };
        assert!(!lit(0.0, false));
        assert!(lit(0.0, true) && lit(0.1, true) && lit(0.1, false));
        assert!(!lit(0.9, true));
    }

    #[test]
    fn mode_labels() {
        assert_eq!(mode_label(OperatorMode::QuantumNavigation), Some("QT"));
        assert_eq!(mode_label(OperatorMode::Combat), Some("GUN"));
        assert_eq!(mode_label(OperatorMode::Missile), Some("MSL"));
        assert_eq!(mode_label(OperatorMode::Inactive), None);
    }

    #[test]
    fn rows_with_two_lines_get_the_room() {
        // A phone's lamps: five rows of one line, FUEL and BOOST with two.
        let lamps = [false, false, false, false, false, true];
        let h = row_heights(27.0, &lamps);
        assert!((h[5] - 34.0).abs() < 0.01 && h[0] >= 24.0, "{h:?}");
        assert!((h.iter().sum::<f32>() - 27.0 * 6.0).abs() < 0.01);
        // Never under the lowest row; nothing to share when all are alike or high enough.
        assert!(row_heights(24.5, &lamps)[..5].iter().all(|h| *h >= 24.0));
        assert_eq!(row_heights(27.0, &[true; 4]), [27.0; 4]);
        assert_eq!(row_heights(40.0, &lamps), [40.0; 6]);
    }

    #[test]
    fn tile_grids() {
        // A wide strip: one row; a narrow tall column: one column.
        assert_eq!(grid(12, egui::vec2(1600.0, 50.0), 6.0), (12, 1));
        assert_eq!(grid(12, egui::vec2(130.0, 500.0), 6.0), (1, 12));
        assert_eq!(grid(8, egui::vec2(520.0, 90.0), 6.0), (4, 2));
    }

    #[test]
    fn the_canvas_names_the_lamps_in_their_order() {
        let lamps = caution_lamps(None, None, None);
        assert!(
            lamps
                .iter()
                .map(|l| l.0)
                .eq(crate::canvas::LAMPS.map(|l| l.1))
        );
    }

    #[test]
    fn the_systems_have_their_own_lamps() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let app = CoPilot::new(&cc, Default::default());
        let systems = app.systems();
        let of = |f: fn(&w::System) -> &'static str| systems.each_ref().map(|s| f(&s.0));
        assert_eq!(of(|s| s.text), ["POWER", "ENGINES", "SHIELDS", "WEAPONS"]);
        assert_eq!(of(|s| s.lamp_text), ["PWR", "THR", "SHLD", "WPN"]);
        for (i, (_, name)) in crate::canvas::SYSTEMS.iter().enumerate() {
            assert!(name.starts_with(systems[i % 4].0.text), "{name}");
        }
    }

    #[test]
    fn lamps_follow_the_shape_of_their_block() {
        let cells = |w, h| lamp_grid(12, egui::vec2(w, h), 6.0);
        assert_eq!(cells(160.0, 640.0), (2, 6), "tall: two columns");
        assert_eq!(cells(1200.0, 100.0), (6, 2), "wide: two lines");
        // Too narrow or too low for two: one.
        assert_eq!(cells(120.0, 640.0), (1, 12));
        assert_eq!(cells(1600.0, 50.0), (12, 1));
        // About square: neither.
        assert_eq!(cells(400.0, 400.0), grid(12, egui::vec2(400.0, 400.0), 6.0));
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
                .all(|l| l.1 == Lamp::Unknown)
        );
    }
}
