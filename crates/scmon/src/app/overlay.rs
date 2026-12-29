//! The Overlay page: on or off, its key combination, the layout editor, and what each element
//! looks like. The windows themselves are in [`crate::overlay`].

use eframe::egui::{self, RichText};
use sc_ui::icon;
use sc_ui::switcher::Seat;
use scmon_model::{
    ActiveMessage, Hotkey, HotkeyKey, Locomotion, Message, Messages, OVERLAY_OPACITY,
    OVERLAY_SCALE, OverlaySettings, Player,
};

use super::{BAD, MUTED, Page, ScMonApp};
use crate::hub::Hub;
use crate::overlay::{self, Content, Element};
use crate::platform::{self, Screen};
use crate::resources::View;
use crate::scan::{Reading, Target};

fn name_key(e: Element) -> &'static str {
    match e {
        Element::Warnings => "overlay-warnings",
        Element::Scan => "overlay-scan",
        Element::Panel => "overlay-panel",
    }
}

impl ScMonApp {
    pub(super) fn overlay_page(&mut self, ui: &mut egui::Ui) {
        self.section(ui, icon::STACK, "overlay-title");
        // Click-through windows and hot keys are written only for Windows so far.
        if !cfg!(windows) {
            self.help(ui, "overlay-windows-only");
            return;
        }
        let label = self.tr("overlay-enabled");
        ui.add(sc_ui::switch(&mut self.draft.overlay.enabled, label));
        self.help(ui, "overlay-enabled-help");
        ui.add_space(6.0);
        self.hotkey_field(ui);
        ui.horizontal(|ui| {
            ui.label(self.tr("overlay-skin"));
            let (auto, default) = (self.tr("skin-auto"), self.tr("skin-default"));
            sc_ui::switcher::choice(ui, &mut self.draft.overlay.skin, &auto, &default);
        });
        self.help(ui, "overlay-skin-help");

        self.section(ui, icon::ARROWS_OUT_CARDINAL, "overlay-layout");
        ui.horizontal(|ui| {
            let (glyph, key) = if self.overlay.editing {
                (icon::CHECK, "overlay-done")
            } else {
                (icon::ARROWS_OUT_CARDINAL, "overlay-edit")
            };
            if ui.button(format!("{glyph}  {}", self.tr(key))).clicked() {
                self.edit_overlay(!self.overlay.editing);
            }
            if self.overlay.editing && ui.button(self.tr("overlay-reset")).clicked() {
                let d = OverlaySettings::default();
                for e in Element::ALL {
                    *e.settings_mut(&mut self.draft.overlay) = *e.settings(&d);
                }
                self.draft.overlay.scan_area = d.scan_area;
            }
        });
        let editing = self.overlay.editing;
        self.help(
            ui,
            if editing {
                "overlay-edit-on"
            } else {
                "overlay-edit-help"
            },
        );
        ui.add_space(8.0);
        egui::Grid::new("overlay-elements")
            .num_columns(4)
            .spacing([18.0, 8.0])
            .show(ui, |ui| {
                for key in [
                    "overlay-element",
                    "overlay-show",
                    "overlay-size",
                    "overlay-opacity",
                ] {
                    ui.label(RichText::new(self.tr(key)).small().color(MUTED));
                }
                ui.end_row();
                for e in Element::ALL {
                    ui.label(self.tr(name_key(e)));
                    let look = e.settings_mut(&mut self.draft.overlay);
                    ui.add(sc_ui::switch(&mut look.show, ""));
                    percent(ui, &mut look.scale, OVERLAY_SCALE);
                    percent(ui, &mut look.opacity, OVERLAY_OPACITY);
                    ui.end_row();
                }
            });
        ui.add_space(4.0);
        self.help(ui, "overlay-scan-help");
    }

    /// The key combination: a click, then the keys; Backspace takes it away, Escape keeps it.
    fn hotkey_field(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(self.tr("overlay-hotkey"));
            let text = if self.overlay_key_wait {
                self.tr("overlay-hotkey-press")
            } else if self.draft.overlay.hotkey.is_empty() {
                self.tr("overlay-hotkey-none")
            } else {
                self.draft.overlay.hotkey.clone()
            };
            let button = ui
                .button(format!("{}  {text}", icon::KEYBOARD))
                .on_hover_text(self.tr("overlay-hotkey-tip"));
            if button.clicked() {
                self.overlay_key_wait = !self.overlay_key_wait;
            } else if button.clicked_elsewhere() {
                self.overlay_key_wait = false;
            }
        });
        if self.overlay.hotkey_refused() {
            ui.label(
                RichText::new(self.tr("overlay-hotkey-taken"))
                    .small()
                    .color(BAD),
            );
        }
        if !self.overlay_key_wait {
            return;
        }
        let pressed = ui.input_mut(|i| {
            let at = i
                .events
                .iter()
                .position(|e| matches!(e, egui::Event::Key { pressed: true, .. }))?;
            match i.events.remove(at) {
                egui::Event::Key { key, modifiers, .. } => Some((key, modifiers)),
                _ => None,
            }
        });
        match pressed {
            Some((egui::Key::Escape, _)) => self.overlay_key_wait = false,
            Some((egui::Key::Backspace, _)) => {
                self.draft.overlay.hotkey.clear();
                self.overlay_key_wait = false;
            }
            Some((key, m)) => {
                if let Some(k) = combination(key, m) {
                    self.draft.overlay.hotkey = k.to_string();
                    self.overlay_key_wait = false;
                }
            }
            None => {}
        }
    }

    /// Starts or ends placing the elements; the layout is kept when it ends.
    fn edit_overlay(&mut self, on: bool) {
        self.overlay.editing = on;
        if !on {
            let layout = self.draft.overlay.clone();
            self.save_now(|s| {
                s.overlay.skin.clone_from(&layout.skin);
                s.overlay.scan_area = layout.scan_area;
                for e in Element::ALL {
                    *e.settings_mut(&mut s.overlay) = *e.settings(&layout);
                }
            });
        }
    }

    /// The overlay's windows; every frame, in the tray too. Returns whether it has to look
    /// again soon.
    pub(super) fn overlay_tick(&mut self, ctx: &egui::Context) -> bool {
        // Another page, the tray or back in the game: the layout is done, and its examples go.
        let in_tray = self.window.is_some_and(platform::in_tray);
        if self.page != Page::Overlay || in_tray || (self.overlay.editing && self.game_in_front()) {
            self.overlay_key_wait = false;
            if self.overlay.editing {
                self.edit_overlay(false);
            }
        }
        let saved = self.hub.settings();
        let key = Hotkey::parse(&saved.overlay.hotkey)
            .filter(|_| saved.overlay.enabled && !self.overlay_key_wait);
        self.overlay.set_hotkey(ctx, key);
        if key.is_none() && !self.overlay_key_wait {
            self.overlay.unhide();
        }

        let editing = self.overlay.editing;
        // A message tried out is shown even without the game, to see what it looks like.
        let messages = self.hub.messages.now();
        let testing = messages.test.is_some();
        // Left on without the developer's switch the simulation does not count (detect.rs).
        let simulated = saved.game.assume_running && saved.general.developer;
        let screen = if editing || testing || (saved.overlay.enabled && !self.overlay.hidden()) {
            self.overlay_screen(editing || testing, simulated)
        } else {
            None
        };
        if screen.is_some() {
            self.overlay_skin(ctx, editing);
        }
        let samples = editing || demo();
        // The screen is read only while there is a place to show what is found.
        let look = &saved.overlay;
        let scanning = !samples && !testing && (look.scan.show || look.panel.show);
        let target = screen.map(|picture| Target {
            picture,
            zone: overlay::scan_zone(&look.scan, look.scan_area, picture),
        });
        self.hub.scan.look_at(target.filter(|_| scanning));
        let i18n = &self.i18n;
        let content = |e: Element| {
            if samples {
                return Some(sample(e, editing, |key| i18n.tr(key)));
            }
            match e {
                Element::Warnings => warnings(&messages),
                // Only the message is tried out.
                _ if testing => None,
                Element::Scan => self.hub.scan.now().map(|r| scan(&r, |key| i18n.tr(key))),
                Element::Panel => results(&self.hub.scan.recent(), |key| i18n.tr(key)),
            }
        };
        if editing {
            self.overlay
                .update(ctx, &mut self.draft.overlay, screen, content);
        } else {
            self.overlay
                .update(ctx, &mut saved.overlay.clone(), screen, content);
        }
        editing || testing || saved.overlay.enabled
    }

    fn game_pid(&self) -> Option<u32> {
        self.hub
            .client
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .pid
    }

    fn game_in_front(&self) -> bool {
        let front = platform::front_window().map(|(pid, ..)| pid);
        front.is_some() && front == self.game_pid()
    }

    /// The skin of the vehicle the player sits in, or the chosen one; while editing the one just
    /// picked.
    fn overlay_skin(&mut self, ctx: &egui::Context, editing: bool) {
        let choice = if editing {
            self.draft.overlay.skin.clone()
        } else {
            self.hub.settings.borrow().overlay.skin.clone()
        };
        let seat = seat(&self.hub);
        // Not egui's time: that stands still while the window is minimized.
        let now = self.hub.started.elapsed().as_secs_f64();
        if self.overlay_look.step(&choice, seat, now).is_some() {
            // Fading.
            ctx.request_repaint();
        }
        self.overlay.skin = self.overlay_look.shown(now);
    }

    /// Where to draw: the game's picture, all of its screen when it is borderless, while it is in
    /// front. While editing that too if the game runs, else the screen with this window, as with
    /// the simulated game.
    fn overlay_screen(&self, editing: bool, simulated: bool) -> Option<Screen> {
        let here = || self.window.and_then(platform::window_screen);
        if simulated {
            return here();
        }
        let pid = self.game_pid();
        if editing {
            return pid.and_then(platform::process_picture).or_else(here);
        }
        platform::front_window()
            .filter(|(front, _)| Some(*front) == pid)
            .map(|(_, picture)| picture)
    }
}

/// Where the player is, as far as the skin cares (as ScCoPilot's skin.rs).
fn seat(hub: &Hub) -> Seat {
    let view = View::new(hub);
    let player = view.player();
    if !hub.link().connected || player.meta.stale {
        return Seat::Unknown;
    }
    let walks = |p: &Player| matches!(p.locomotion, Locomotion::OnFoot | Locomotion::Eva);
    if player.data.as_ref().is_some_and(walks) {
        return Seat::OnFoot;
    }
    let vehicle = view.vehicle();
    match vehicle.data {
        Some(v) if !vehicle.meta.stale => {
            Seat::Vehicle(sc_ui::makers::of_vehicle(&v.manufacturer, &v.class_name))
        }
        _ => Seat::Unknown,
    }
}

/// How many messages at once.
const WARNINGS: usize = 3;

/// The messages in force, or the one tried out.
fn warnings(m: &Messages) -> Option<Content> {
    if let Some(t) = &m.test {
        return Some(Content::Warnings(vec![t.clone()]));
    }
    let list: Vec<_> = m.active.iter().take(WARNINGS).cloned().collect();
    (!list.is_empty()).then_some(Content::Warnings(list))
}

/// `10,200`, as the game writes it.
fn number(v: u32) -> String {
    match v / 1000 {
        0 => v.to_string(),
        k => format!("{k},{:03}", v % 1000),
    }
}

/// What a scan signature can be, each as `Lindinium x3`; `Unknown 2,142` for one that nothing
/// known has.
fn names(r: &Reading, tr: impl Fn(&str) -> String) -> Vec<String> {
    if r.found.is_empty() {
        return vec![format!("{} {}", tr("scan-unknown"), number(r.value))];
    }
    r.found
        .iter()
        .map(|(count, d)| format!("{} x{count}", tr(&format!("scan-{}", d.id()))))
        .collect()
}

fn scan(r: &Reading, tr: impl Fn(&str) -> String) -> Content {
    Content::Scan {
        found: names(r, tr),
        hint: None,
    }
}

/// The side panel with the last results, once there is one.
fn results(recent: &[Reading], tr: impl Fn(&str) -> String) -> Option<Content> {
    (!recent.is_empty()).then(|| Content::Panel {
        tabs: vec![tr("overlay-tab-scans")],
        open: 0,
        rows: recent
            .iter()
            .map(|r| (names(r, &tr).join(" / "), number(r.value)))
            .collect(),
    })
}

/// Debug builds: the elements with sample content without editing, to see them over the game.
fn demo() -> bool {
    cfg!(debug_assertions) && std::env::var_os("SCMON_OVERLAY_DEMO").is_some()
}

/// What an element looks like while it is placed.
fn sample(e: Element, editing: bool, tr: impl Fn(&str) -> String) -> Content {
    match e {
        Element::Warnings => Content::Warnings(
            [
                Message::PullUp,
                Message::ShieldsLow,
                Message::QuantumArrived,
            ]
            .map(ActiveMessage::new)
            .into(),
        ),
        Element::Scan => Content::Scan {
            found: vec!["Lindinium x3".into()],
            hint: editing.then(|| tr("overlay-scan-hint")),
        },
        Element::Panel => Content::Panel {
            tabs: vec![tr("overlay-tab-scans")],
            open: 0,
            rows: vec![
                ("Lindinium x3".into(), "10,200".into()),
                ("Gold x2".into(), "7,170".into()),
                ("Quartz x4".into(), "16,840".into()),
            ],
        },
    }
}

fn percent(ui: &mut egui::Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    let whole = |v: f32| (v * 100.0).round() as u16;
    let mut p = whole(*value);
    if sc_ui::slider(
        ui,
        &mut p,
        whole(*range.start())..=whole(*range.end()),
        5.0,
        " %",
    )
    .changed()
    {
        *value = f32::from(p) / 100.0;
    }
}

/// The combination of a key press, if it can be one.
fn combination(key: egui::Key, m: egui::Modifiers) -> Option<Hotkey> {
    let key = key.name();
    let plain = Hotkey::parse(&format!("Ctrl+{key}"))?;
    let alone = matches!(plain.key, HotkeyKey::F(_));
    (m.ctrl || m.alt || alone).then_some(Hotkey {
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
        ..plain
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_results_in_words() {
        use crate::scan::Deposit::{Ore, Salvage};
        let tr = |key: &str| key.to_owned();
        assert_eq!([number(650), number(3_005)], ["650", "3,005"]);
        let found = Reading {
            value: 12_000,
            found: vec![(6, Salvage), (3, Ore("gold"))],
        };
        let words = ["scan-salvage x6", "scan-gold x3"];
        assert_eq!(names(&found, tr), words);
        let unknown = Reading {
            value: 2_142,
            found: Vec::new(),
        };
        assert_eq!(names(&unknown, tr), ["scan-unknown 2,142"]);
        assert!(results(&[], tr).is_none());
        let Some(Content::Panel { rows, .. }) = results(&[found], tr) else {
            panic!("no panel");
        };
        assert_eq!(rows, [(words.join(" / "), "12,000".to_owned())]);
    }

    #[test]
    fn pressed_keys() {
        let text = |k, m| combination(k, m).map(|k| k.to_string());
        let ctrl_alt = egui::Modifiers::CTRL | egui::Modifiers::ALT;
        assert_eq!(text(egui::Key::O, ctrl_alt).as_deref(), Some("Ctrl+Alt+O"));
        assert_eq!(
            text(egui::Key::Num1, ctrl_alt).as_deref(),
            Some("Ctrl+Alt+1")
        );
        assert_eq!(
            text(egui::Key::F9, egui::Modifiers::NONE).as_deref(),
            Some("F9")
        );
        assert_eq!(text(egui::Key::O, egui::Modifiers::SHIFT), None);
        assert_eq!(text(egui::Key::Space, ctrl_alt), None);
    }
}
