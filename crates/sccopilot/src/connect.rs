//! Choosing the ScMon to connect to on a phone or tablet: the computers found on the local
//! network, one tap each, or an address typed on the app's own keypad (Android's keyboard is
//! unreliable in a native activity).

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use egui::{RichText, vec2};
use sc_ui::{col, icon};
use scmon_client::Found;

use crate::app::CoPilot;

/// How long one search listens for answers.
const LISTEN: Duration = Duration::from_millis(1500);
/// The pause between two searches while the page is shown.
const PAUSE: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Finder {
    rx: Option<Receiver<Vec<Found>>>,
    found: Vec<Found>,
    last: Option<Instant>,
    /// The address typed so far; `None`: the list is shown.
    typed: Option<String>,
    /// Asked for from the settings: shown although a ScMon answers.
    pub open: bool,
}

impl Finder {
    /// One step back: from the keypad to the list, from the list to the dashboard.
    pub fn back(&mut self) {
        if self.typed.take().is_none() {
            self.open = false;
        }
    }

    /// Searches again and again while the page is shown.
    fn step(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(found) => {
                    self.found = found;
                    self.rx = None;
                    self.last = Some(Instant::now());
                }
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            return;
        }
        if self.last.is_some_and(|t| t.elapsed() < PAUSE) {
            return;
        }
        self.last = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(scmon_client::discover(LISTEN).unwrap_or_default());
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }
}

/// The address for what was typed: `192.168.1.20` or `192.168.1.20:9000`.
fn url_of(typed: &str) -> Option<String> {
    let (host, port) = typed.split_once(':').unwrap_or((typed, "8740"));
    let ip: std::net::Ipv4Addr = host.parse().ok()?;
    let port: u16 = port.parse().ok().filter(|p| *p != 0)?;
    Some(format!("http://{ip}:{port}"))
}

/// What a tap on the page asks for.
enum Pick {
    Use(String, Option<String>),
    Type,
    List,
    Close,
}

impl CoPilot {
    /// Shown on a phone or tablet while its ScMon does not answer.
    pub fn connect_page(&mut self, ui: &mut egui::Ui) {
        self.finder.step(ui.ctx());
        let mut pick = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.ctx().content_rect().height() * 0.08).min(60.0));
                if self.finder.typed.is_some() {
                    self.keypad(ui, &mut pick);
                } else {
                    self.found_list(ui, &mut pick);
                }
            });
        });
        match pick {
            Some(Pick::Use(url, host)) => self.use_scmon(ui.ctx(), url, host),
            Some(Pick::Type) => {
                let last = self.settings.url.trim_start_matches("http://");
                let known = self.settings.connected_once();
                self.finder.typed = Some(if known { last.into() } else { String::new() });
            }
            Some(Pick::List) => self.finder.typed = None,
            Some(Pick::Close) => self.finder.open = false,
            None => {}
        }
    }

    fn found_list(&self, ui: &mut egui::Ui, pick: &mut Option<Pick>) {
        ui.label(RichText::new(icon::WIFI_HIGH).size(52.0).color(col::glow()));
        ui.add_space(6.0);
        let title = if self.finder.found.is_empty() {
            "connect-searching"
        } else {
            "connect-choose"
        };
        ui.label(RichText::new(self.tr(title)).size(24.0).color(col::text()));
        if self.live.unproven {
            ui.scope(|ui| {
                ui.set_max_width(620.0);
                let text = format!("{} · {}", self.settings.url, self.tr("connect-unproven"));
                ui.label(RichText::new(text).size(15.0).color(sc_ui::col::warn()));
            });
        } else if self.settings.connected_once() {
            let text = format!("{} · {}", self.settings.url, self.tr("no-scmon"));
            ui.label(RichText::new(text).size(14.0).color(col::muted()));
        }
        ui.add_space(14.0);
        for f in &self.finder.found {
            let text = format!(
                "{}  {}   {}",
                icon::DESKTOP,
                f.name,
                f.url.trim_start_matches("http://")
            );
            if big(ui, &text, 520.0).clicked() {
                *pick = Some(Pick::Use(f.url.clone(), Some(f.name.clone())));
            }
            ui.add_space(6.0);
        }
        if self.finder.found.is_empty() {
            ui.spinner();
            ui.add_space(10.0);
        }
        ui.scope(|ui| {
            ui.set_max_width(620.0);
            ui.label(
                RichText::new(self.tr("connect-help"))
                    .size(15.0)
                    .color(col::muted()),
            );
        });
        ui.add_space(12.0);
        let text = format!("{}  {}", icon::KEYBOARD, self.tr("connect-type"));
        if big(ui, &text, 320.0).clicked() {
            *pick = Some(Pick::Type);
        }
        if self.finder.open {
            ui.add_space(6.0);
            if big(ui, &self.tr("cancel"), 320.0).clicked() {
                *pick = Some(Pick::Close);
            }
        }
    }

    fn keypad(&mut self, ui: &mut egui::Ui, pick: &mut Option<Pick>) {
        let (title, connect, back) = (
            self.tr("connect-address"),
            self.tr("connect-go"),
            self.tr("cancel"),
        );
        let Some(typed) = &mut self.finder.typed else {
            return;
        };
        ui.label(RichText::new(title).size(18.0).color(col::muted()));
        let shown = if typed.is_empty() {
            RichText::new("192.168.").color(col::muted())
        } else {
            RichText::new(typed.as_str()).color(col::text())
        };
        ui.label(shown.size(34.0).monospace());
        ui.add_space(8.0);
        const KEYS: [[&str; 3]; 4] = [
            ["1", "2", "3"],
            ["4", "5", "6"],
            ["7", "8", "9"],
            [".", "0", ":"],
        ];
        const KEY: egui::Vec2 = vec2(96.0, 54.0);
        let gap = 8.0;
        ui.allocate_ui(vec2(KEY.x * 3.0 + gap * 2.0, 0.0), |ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for row in KEYS {
                ui.horizontal(|ui| {
                    for k in row {
                        let b = egui::Button::new(RichText::new(k).size(24.0)).min_size(KEY);
                        // 255.255.255.255:65535
                        if ui.add(b).clicked() && typed.len() < 21 {
                            typed.push_str(k);
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                let b = egui::Button::new(RichText::new(icon::BACKSPACE).size(24.0)).min_size(KEY);
                if ui.add(b).clicked() {
                    typed.pop();
                }
                let b = egui::Button::new(RichText::new(back).size(17.0)).min_size(KEY);
                if ui.add(b).clicked() {
                    *pick = Some(Pick::List);
                }
                let url = url_of(typed);
                let b = egui::Button::new(RichText::new(connect).size(17.0)).min_size(KEY);
                if ui.add_enabled(url.is_some(), b).clicked()
                    && let Some(url) = url
                {
                    *pick = Some(Pick::Use(url, None));
                }
            });
        });
    }

    /// Connects to this ScMon and keeps it, with the token it gave before, if any.
    fn use_scmon(&mut self, ctx: &egui::Context, url: String, host: Option<String>) {
        // Chosen although it is not the ScMon that gave the token (or that one forgot it): ask
        // for access anew.
        if self.live.unproven && url == self.settings.url {
            self.settings.token.clear();
            self.settings.identity_key.clear();
        }
        self.settings.use_scmon(url, host);
        self.finder.typed = None;
        self.finder.open = false;
        self.settings_replaced(ctx);
    }
}

/// A button for a finger.
pub fn big(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
    let width = width.min(ui.available_width());
    ui.add(egui::Button::new(RichText::new(text).size(18.0)).min_size(vec2(width, 50.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses() {
        let url = |t| url_of(t);
        assert_eq!(
            url("192.168.1.20").as_deref(),
            Some("http://192.168.1.20:8740")
        );
        assert_eq!(
            url("10.0.0.2:9000").as_deref(),
            Some("http://10.0.0.2:9000")
        );
        for bad in ["", "192.168.1", "192.168.1.300", "10.0.0.2:", "10.0.0.2:0"] {
            assert_eq!(url(bad), None, "{bad}");
        }
    }
}
