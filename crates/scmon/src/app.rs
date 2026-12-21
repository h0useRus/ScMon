//! The settings window (egui + gob-ui, the RSI launcher's colors). Closing it hides it in
//! the tray; Quit is in the tray menu.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, RichText};
use gob_i18n::I18n;
use sc_ui::{DialogButton, Spin, icon};
use scmon_model::*;

use crate::hub::Hub;
use crate::platform::{self, Window};

use sc_ui::{BAD, MUTED, OK, WARN};

/// Donations, as in the Gobloon apps.
pub const DONATE_URL: &str = "https://www.paypal.com/paypalme/h0userus";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Status,
    Game,
    Api,
    Forwarding,
    Osc,
    General,
}

/// Shows the window from the tray thread.
struct Shower {
    window: Option<Window>,
    ctx: egui::Context,
}

impl crate::tray::WindowControl for Shower {
    fn show(&self) {
        match self.window {
            Some(w) => platform::show_window(w),
            None => self
                .ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(true)),
        }
        self.ctx.request_repaint();
    }
}

pub struct ScMonApp {
    hub: Arc<Hub>,
    i18n: I18n,
    window: Option<Window>,
    page: Page,
    draft: Settings,
    ports_text: String,
    headers_text: String,
    resources_text: String,
    show_passphrase: bool,
    message: Option<(String, Color32)>,
}

impl ScMonApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        hub: Arc<Hub>,
        instance: platform::InstanceEvent,
        minimized: bool,
    ) -> Self {
        sc_ui::install(&cc.egui_ctx);

        let settings = hub.settings();
        let mut i18n = I18n::new(crate::LANGUAGES, None);
        let lang = if settings.general.language.is_empty() {
            platform::system_language().to_string()
        } else {
            settings.general.language.clone()
        };
        i18n.set_language(&lang);

        let window = platform::main_window(cc);
        if minimized && let Some(w) = window {
            platform::hide_to_tray(w);
        }
        let captions = crate::tray::Captions {
            settings: i18n.tr("tray-settings"),
            dashboard: i18n.tr("tray-dashboard"),
            docs: i18n.tr("tray-docs"),
            copilot: i18n.tr("tray-copilot"),
            pause: i18n.tr("tray-pause"),
            quit: i18n.tr("tray-quit"),
            states: [
                i18n.tr("state-gray"),
                i18n.tr("state-blue"),
                i18n.tr("state-green"),
                i18n.tr("state-red"),
            ],
        };
        crate::tray::spawn(
            hub.clone(),
            captions,
            Shower {
                window,
                ctx: cc.egui_ctx.clone(),
            },
        );
        let shower = Shower {
            window,
            ctx: cc.egui_ctx.clone(),
        };
        platform::listen_instance(
            instance,
            Box::new(move || crate::tray::WindowControl::show(&shower)),
        );

        let mut app = Self {
            hub,
            i18n,
            window,
            page: Page::Status,
            draft: settings,
            ports_text: String::new(),
            headers_text: String::new(),
            resources_text: String::new(),
            show_passphrase: false,
            message: None,
        };
        app.reset_texts();
        app
    }

    fn reset_texts(&mut self) {
        self.ports_text = self
            .draft
            .game
            .ports
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        self.headers_text = self.draft.forwarding.headers.join("\n");
        self.resources_text = self.draft.forwarding.resources.join(", ");
    }

    fn tr(&self, key: &str) -> String {
        self.i18n.tr(key)
    }

    fn save(&mut self) {
        let mut next = self.draft.clone();
        next.game.ports = self
            .ports_text
            .split([',', ' ', ';'])
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        next.forwarding.headers = self
            .headers_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        next.forwarding.resources = self
            .resources_text
            .split([',', '\n'])
            .map(|r| r.trim().trim_matches('/').to_string())
            .filter(|r| !r.is_empty())
            .collect();
        if let Some(bad) = next.forwarding.resources.iter().find(|r| !is_resource(r)) {
            self.message = Some((format!("{}: {bad}", self.tr("msg-unknown-resource")), BAD));
            return;
        }
        let language_changed = next.general.language != self.hub.settings().general.language;
        match crate::apply_settings(&self.hub, next.clone()) {
            Ok(()) => {
                self.draft = next;
                self.reset_texts();
                if language_changed {
                    let lang = if self.draft.general.language.is_empty() {
                        platform::system_language().to_string()
                    } else {
                        self.draft.general.language.clone()
                    };
                    self.i18n.set_language(&lang);
                }
                self.message = Some((self.tr("msg-saved"), OK));
            }
            Err(e) => self.message = Some((e, BAD)),
        }
    }

    fn dirty(&self) -> bool {
        let saved = self.hub.settings();
        let ports: Vec<u16> = self
            .ports_text
            .split([',', ' ', ';'])
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        self.draft != saved
            || ports != saved.game.ports
            || self.headers_text != saved.forwarding.headers.join("\n")
            || self.resources_text != saved.forwarding.resources.join(", ")
    }

    // ---------------------------------------------------------------- pages

    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            for (page, glyph, key) in [
                (Page::Status, icon::PULSE, "nav-status"),
                (Page::Game, icon::GAME_CONTROLLER, "nav-game"),
                (Page::Api, icon::PLUGS_CONNECTED, "nav-api"),
                (Page::Forwarding, icon::CLOUD_ARROW_UP, "nav-forwarding"),
                (Page::Osc, icon::BROADCAST, "nav-osc"),
                (Page::General, icon::GEAR_SIX, "nav-general"),
            ] {
                let tip = self.tr(key);
                if sc_ui::nav_toggle(ui, self.page == page, glyph, &tip).clicked() {
                    self.page = page;
                }
                ui.add_space(4.0);
            }
        });
    }

    fn heading(&self, ui: &mut egui::Ui, key: &str) {
        ui.label(
            RichText::new(self.tr(key).to_uppercase())
                .size(13.0)
                .strong()
                .extra_letter_spacing(2.0)
                .color(MUTED),
        );
        ui.add_space(6.0);
    }

    fn status_page(&mut self, ui: &mut egui::Ui) {
        let status = self.hub.status.borrow().clone();
        let client = self.hub.client();
        let color = Color32::from_rgb(
            crate::tray::color(status.status)[0],
            crate::tray::color(status.status)[1],
            crate::tray::color(status.status)[2],
        );
        let state_key = match status.status {
            LinkStatus::Gray => "state-gray",
            LinkStatus::Blue => "state-blue",
            LinkStatus::Green => "state-green",
            LinkStatus::Red => "state-red",
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 8.0, color);
            ui.painter().circle_stroke(
                rect.center(),
                11.0,
                egui::Stroke::new(1.0, color.gamma_multiply(0.4)),
            );
            ui.label(RichText::new(self.tr(state_key)).size(20.0).strong());
        });
        if let Some(reason) = &status.reason
            && status.status == LinkStatus::Red
        {
            ui.label(RichText::new(reason).color(BAD));
        }
        ui.add_space(12.0);
        self.heading(ui, "status-client");
        egui::Grid::new("client")
            .num_columns(2)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                let dash = || "—".to_string();
                let rows = [
                    (
                        "status-channel",
                        client.channel.clone().unwrap_or_else(dash),
                    ),
                    (
                        "status-version",
                        match (&client.version, &client.build) {
                            (Some(v), Some(b)) => format!("{v} ({b})"),
                            (Some(v), None) => v.clone(),
                            _ => dash(),
                        },
                    ),
                    (
                        "status-port",
                        client.grpc_port.map_or_else(dash, |p| p.to_string()),
                    ),
                    (
                        "status-caps",
                        match client.capabilities.actions {
                            Some(true) => self.tr("caps-control"),
                            Some(false) => self.tr("caps-read"),
                            None => dash(),
                        },
                    ),
                    ("status-rate", format!("{:.2} Hz", status.frame_rate_hz)),
                    ("status-frames", status.frames_total.to_string()),
                ];
                for (k, v) in rows {
                    ui.label(RichText::new(self.tr(k)).color(MUTED));
                    ui.label(RichText::new(v).strong());
                    ui.end_row();
                }
            });

        if let Some(hint) = client.hint.clone() {
            ui.add_space(12.0);
            let text = self.tr(&format!("hint-{}", hint.replace('_', "-")));
            ui.label(RichText::new(format!("{}  {text}", icon::WARNING)).color(WARN));
            let channel_dir = client
                .exe_path
                .as_deref()
                .and_then(|p| crate::detect::channel_of(std::path::Path::new(p)))
                .map(|(_, d)| d);
            match hint.as_str() {
                "enter_passphrase" => {
                    if ui.button(self.tr("fix-passphrase")).clicked() {
                        self.page = Page::Game;
                    }
                }
                "enable_user_cfg" | "enable_actions" => {
                    if let Some(dir) = channel_dir
                        && ui.button(self.tr("fix-user-cfg")).clicked()
                    {
                        self.message = Some(match crate::detect::enable_user_cfg(&dir) {
                            Ok(()) => (self.tr("msg-cfg-set"), OK),
                            Err(e) => (e, BAD),
                        });
                    }
                }
                _ => {}
            }
        }

        ui.add_space(16.0);
        self.heading(ui, "status-open");
        let base = format!("http://127.0.0.1:{}", self.hub.settings().api.port);
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(format!("{}  {}", icon::GAUGE, self.tr("tray-dashboard")))
                .clicked()
            {
                platform::open(&format!("{base}/"));
            }
            if ui
                .button(format!(
                    "{}  {}",
                    icon::BRACKETS_CURLY,
                    self.tr("tray-docs")
                ))
                .clicked()
            {
                platform::open(&format!("{base}/docs"));
            }
            let copilot = crate::tray::copilot_exe().is_some();
            if ui
                .add_enabled(
                    copilot,
                    egui::Button::new(format!(
                        "{}  {}",
                        icon::AIRPLANE_TILT,
                        self.tr("tray-copilot")
                    )),
                )
                .clicked()
            {
                crate::tray::launch_copilot();
            }
        });
        ui.label(
            RichText::new(format!("{base}/api/v1"))
                .monospace()
                .color(MUTED),
        );
    }

    fn game_page(&mut self, ui: &mut egui::Ui) {
        self.heading(ui, "game-title");
        ui.horizontal(|ui| {
            ui.label(self.tr("game-channel"));
            let names = [
                (ChannelChoice::Auto, self.tr("channel-auto")),
                (ChannelChoice::Live, "LIVE".to_string()),
                (ChannelChoice::Ptu, "PTU".to_string()),
                (ChannelChoice::Eptu, "EPTU".to_string()),
                (ChannelChoice::TechPreview, "TECH-PREVIEW".to_string()),
            ];
            let current = names
                .iter()
                .find(|(c, _)| *c == self.draft.game.channel)
                .map(|(_, n)| n.clone())
                .unwrap_or_default();
            egui::ComboBox::from_id_salt("channel")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (c, n) in names {
                        ui.selectable_value(&mut self.draft.game.channel, c, n);
                    }
                });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(self.tr("game-passphrase"));
            ui.add(
                sc_ui::text_field(&mut self.draft.game.passphrase)
                    .password(!self.show_passphrase)
                    .char_limit(crate::game::PASSPHRASE_MAX)
                    .desired_width(260.0),
            );
            let (glyph, tip) = if self.show_passphrase {
                (icon::EYE_SLASH, "game-passphrase-hide")
            } else {
                (icon::EYE, "game-passphrase-show")
            };
            if sc_ui::icon_button(ui, true, glyph, &self.tr(tip)).clicked() {
                self.show_passphrase = !self.show_passphrase;
            }
        });
        ui.label(
            RichText::new(self.tr("game-passphrase-help"))
                .small()
                .color(MUTED),
        );
        ui.add_space(6.0);
        let label = self.tr("game-port-from-log");
        ui.add(sc_ui::switch(&mut self.draft.game.port_from_log, label));
        ui.horizontal(|ui| {
            ui.label(self.tr("game-ports"));
            ui.add(sc_ui::text_field(&mut self.ports_text).desired_width(200.0));
        });
        ui.label(
            RichText::new(self.tr("game-ports-help"))
                .small()
                .color(MUTED),
        );
        ui.add_space(10.0);
        let label = self.tr("game-assume");
        ui.add(sc_ui::switch(&mut self.draft.game.assume_running, label));
        ui.label(
            RichText::new(self.tr("game-assume-help"))
                .small()
                .color(MUTED),
        );
        ui.add_space(14.0);
        self.heading(ui, "game-enable");
        ui.label(RichText::new(self.tr("game-enable-help")).color(MUTED));
        let channel_dir = self
            .hub
            .client()
            .exe_path
            .and_then(|p| crate::detect::channel_of(std::path::Path::new(&p)))
            .map(|(_, d)| d);
        if let Some(dir) = channel_dir {
            ui.horizontal(|ui| {
                if ui.button(self.tr("fix-user-cfg")).clicked() {
                    self.message = Some(match crate::detect::enable_user_cfg(&dir) {
                        Ok(()) => (self.tr("msg-cfg-set"), OK),
                        Err(e) => (e, BAD),
                    });
                }
                let on = crate::detect::user_cfg_enabled(&dir);
                ui.label(
                    RichText::new(if on { icon::CHECK_CIRCLE } else { icon::CIRCLE })
                        .color(if on { OK } else { MUTED }),
                );
            });
        }
    }

    fn api_page(&mut self, ui: &mut egui::Ui) {
        self.heading(ui, "api-title");
        ui.horizontal(|ui| {
            ui.label(self.tr("api-port"));
            ui.add(
                Spin::new(&mut self.draft.api.port)
                    .range(1024..=65535)
                    .width(80.0),
            );
        });
        ui.add_space(6.0);
        let label = self.tr("api-lan");
        ui.add(sc_ui::switch(&mut self.draft.api.allow_lan, label));
        ui.label(RichText::new(self.tr("api-lan-help")).small().color(MUTED));
        ui.horizontal(|ui| {
            ui.label(self.tr("api-token"));
            ui.add(sc_ui::text_field(&mut self.draft.api.token).desired_width(300.0));
            if sc_ui::icon_button(ui, true, icon::ARROWS_CLOCKWISE, &self.tr("api-generate"))
                .clicked()
            {
                self.draft.api.token = random_token();
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(self.tr("api-rate"));
            ui.add(
                Spin::new(&mut self.draft.api.max_rate_hz)
                    .range(1.0..=60.0)
                    .step(1.0)
                    .suffix(" Hz")
                    .width(80.0),
            );
        });
    }

    fn forwarding_page(&mut self, ui: &mut egui::Ui) {
        self.heading(ui, "fwd-title");
        let label = self.tr("fwd-enabled");
        ui.add(sc_ui::switch(&mut self.draft.forwarding.enabled, label));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(self.tr("fwd-mode"));
            ui.selectable_value(
                &mut self.draft.forwarding.mode,
                ForwardMode::HttpPost,
                "HTTP POST",
            );
            ui.selectable_value(
                &mut self.draft.forwarding.mode,
                ForwardMode::WebSocket,
                "WebSocket",
            );
        });
        egui::Grid::new("fwd")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(self.tr("fwd-url"));
                ui.add(
                    sc_ui::text_field(&mut self.draft.forwarding.url)
                        .hint_text("https://example.com/telemetry  |  wss://…")
                        .desired_width(380.0),
                );
                ui.end_row();
                ui.label(self.tr("fwd-interval"));
                ui.add(
                    Spin::new(&mut self.draft.forwarding.interval_ms)
                        .range(50..=600_000)
                        .step(50)
                        .suffix(" ms")
                        .width(100.0),
                );
                ui.end_row();
                ui.label(self.tr("fwd-token"));
                ui.add(sc_ui::text_field(&mut self.draft.forwarding.token).desired_width(380.0));
                ui.end_row();
                ui.label(self.tr("fwd-headers"));
                ui.add(
                    sc_ui::text_area(&mut self.headers_text)
                        .hint_text("X-Pilot: name")
                        .desired_rows(2)
                        .desired_width(380.0),
                );
                ui.end_row();
                ui.label(self.tr("fwd-resources"));
                ui.add(
                    sc_ui::text_area(&mut self.resources_text)
                        .hint_text("player/vitals, vehicle/flight, wallet")
                        .desired_rows(2)
                        .desired_width(380.0),
                );
                ui.end_row();
            });
        let label = self.tr("fwd-only-connected");
        ui.add(sc_ui::switch(
            &mut self.draft.forwarding.only_when_connected,
            label,
        ));
        ui.add_space(10.0);
        let f = self
            .hub
            .forwarding
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        ui.label(
            RichText::new(format!(
                "{}: {}   {}: {}   {}",
                self.tr("fwd-sent"),
                f.sent,
                self.tr("fwd-failed"),
                f.failed,
                if f.connected {
                    self.tr("fwd-connected")
                } else {
                    String::new()
                }
            ))
            .color(MUTED),
        );
        if let Some(e) = f.last_error {
            ui.label(RichText::new(e).color(BAD).small());
        }
    }

    fn osc_page(&mut self, ui: &mut egui::Ui) {
        self.heading(ui, "osc-title");
        ui.label(RichText::new(self.tr("osc-help")).color(MUTED));
        ui.add_space(6.0);
        let label = self.tr("osc-enabled");
        ui.add(sc_ui::switch(&mut self.draft.osc.enabled, label));
        egui::Grid::new("osc")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(self.tr("osc-target"));
                ui.add(sc_ui::text_field(&mut self.draft.osc.target).desired_width(200.0));
                ui.end_row();
                ui.label(self.tr("osc-rate"));
                ui.add(
                    Spin::new(&mut self.draft.osc.rate_hz)
                        .range(0.5..=60.0)
                        .step(0.5)
                        .suffix(" Hz")
                        .width(80.0),
                );
                ui.end_row();
                ui.label(self.tr("osc-listen"));
                ui.add(
                    Spin::new(&mut self.draft.osc.listen_port)
                        .range(1024..=65535)
                        .width(80.0),
                );
                ui.end_row();
            });
        ui.add_space(8.0);
        self.heading(ui, "osc-mappings");
        let mut remove = None;
        egui::Grid::new("osc-map")
            .num_columns(5)
            .spacing([8.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(RichText::new(self.tr("osc-path")).color(MUTED));
                ui.label(RichText::new(self.tr("osc-address")).color(MUTED));
                ui.label(RichText::new("min").color(MUTED));
                ui.label(RichText::new("max").color(MUTED));
                ui.label("");
                ui.end_row();
                for (i, m) in self.draft.osc.mappings.iter_mut().enumerate() {
                    ui.add(sc_ui::text_field(&mut m.path).desired_width(220.0));
                    let hint = crate::osc::address(m);
                    ui.add(
                        sc_ui::text_field(&mut m.address)
                            .hint_text(hint)
                            .desired_width(200.0),
                    );
                    ui.add(Spin::new(&mut m.min).decimals(1).width(60.0));
                    ui.add(Spin::new(&mut m.max).decimals(1).width(60.0));
                    if sc_ui::icon_button(ui, true, icon::TRASH, "").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            self.draft.osc.mappings.remove(i);
        }
        if ui
            .button(format!("{}  {}", icon::PLUS, self.tr("osc-add")))
            .clicked()
        {
            self.draft.osc.mappings.push(OscMapping::default());
        }
        let f = self
            .hub
            .forwarding
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        ui.label(
            RichText::new(format!(
                "{}: {}   {}: {}",
                self.tr("fwd-sent"),
                f.osc_sent,
                self.tr("osc-received"),
                f.osc_received
            ))
            .color(MUTED),
        );
    }

    fn general_page(&mut self, ui: &mut egui::Ui) {
        self.heading(ui, "general-title");
        let label = self.tr("general-autostart");
        ui.add(sc_ui::switch(&mut self.draft.general.autostart, label));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(self.tr("general-language"));
            let mut options = vec![(String::new(), self.tr("language-system"))];
            options.extend(self.i18n.languages());
            let current = options
                .iter()
                .find(|(c, _)| *c == self.draft.general.language)
                .map(|(_, n)| n.clone())
                .unwrap_or_default();
            egui::ComboBox::from_id_salt("lang")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (code, name) in options {
                        ui.selectable_value(&mut self.draft.general.language, code, name);
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(self.tr("general-log"));
            let names = [
                (LogLevel::All, self.tr("log-all")),
                (LogLevel::Important, self.tr("log-important")),
                (LogLevel::Critical, self.tr("log-critical")),
            ];
            let current = names
                .iter()
                .find(|(l, _)| *l == self.draft.general.log_level)
                .map(|(_, n)| n.clone())
                .unwrap_or_default();
            egui::ComboBox::from_id_salt("log")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (l, n) in names {
                        ui.selectable_value(&mut self.draft.general.log_level, l, n);
                    }
                });
            if sc_ui::icon_button(ui, true, icon::FILE_TEXT, &self.tr("general-open-log")).clicked()
                && let Some(p) = crate::logfile::path()
            {
                platform::open(&p.display().to_string());
            }
        });
        ui.add_space(16.0);
        self.heading(ui, "about-title");
        ui.label(RichText::new(self.tr("about-text")).color(MUTED));
        ui.add_space(6.0);
        let support = egui::Button::new(
            RichText::new(format!("{}  {}", icon::HEART, self.tr("about-support")))
                .strong()
                .color(Color32::WHITE),
        )
        .fill(sc_ui::ACCENT.gamma_multiply(0.85));
        if ui
            .add(support)
            .on_hover_text(self.tr("about-support-tip"))
            .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(DONATE_URL));
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("ScMon {}", crate::VERSION))
                .small()
                .color(MUTED),
        );
    }
}

/// 32 hex characters from the process's random hasher keys.
fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i ^ crate::now_ms() as u64);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl eframe::App for ScMonApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The close button hides the window in the tray; Quit is in the tray menu.
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            match self.window {
                Some(w) => platform::hide_to_tray(w),
                None => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            }
        }
        if !self.window.is_some_and(platform::in_tray) {
            // Live status and counters.
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.window.is_some_and(platform::in_tray) {
            return;
        }
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(56.0)
            .show(root, |ui| self.nav(ui));
        egui::Panel::bottom("buttons").show(root, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if let Some((text, color)) = &self.message {
                    ui.label(RichText::new(text).color(*color));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let dirty = self.dirty();
                    let buttons = [
                        DialogButton::primary(self.tr("button-save")).enabled(dirty),
                        DialogButton::secondary(self.tr("button-cancel")).enabled(dirty),
                    ];
                    match sc_ui::dialog_buttons(ui, &buttons) {
                        Some(0) => self.save(),
                        Some(1) => {
                            self.draft = self.hub.settings();
                            self.reset_texts();
                            self.message = None;
                        }
                        _ => {}
                    }
                });
            });
            ui.add_space(4.0);
        });
        let frame = egui::Frame::central_panel(&root.ctx().global_style()).inner_margin(18);
        egui::CentralPanel::default().frame(frame).show(root, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.page {
                Page::Status => self.status_page(ui),
                Page::Game => self.game_page(ui),
                Page::Api => self.api_page(ui),
                Page::Forwarding => self.forwarding_page(ui),
                Page::Osc => self.osc_page(ui),
                Page::General => self.general_page(ui),
            });
        });
    }
}
