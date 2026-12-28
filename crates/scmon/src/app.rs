//! The settings window (egui + gob-ui, the RSI launcher's colors). Closing it hides it in
//! the tray; Quit is in the tray menu.

mod access;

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
/// The source code, and where bugs are reported.
pub const REPO_URL: &str = "https://github.com/h0useRus/ScMon";
/// Where the "Made by the Community" logo leads.
const RSI_URL: &str = "https://robertsspaceindustries.com";
/// CIG's "Made by the Community" logo (RSI fan kit, see assets/icon/README.md), made small by
/// hand from assets/icon/MadeByTheCommunity_Black.png.
const COMMUNITY_LOGO: &[u8] = include_bytes!("../assets/made-by-the-community.png");

/// A new issue on GitHub, its text started with this build's version and system (nothing else
/// about the user).
pub(crate) fn new_issue_url() -> String {
    let body = format!(
        "ScMon {} ({})\n\nWhat happened:\n\nWhat I expected:\n\nSteps:\n",
        crate::VERSION,
        std::env::consts::OS
    );
    let encoded: String = body
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{REPO_URL}/issues/new?body={encoded}")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Status,
    Game,
    Api,
    Access,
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
    /// The first start's question for the telemetry passphrase, while it is open: the text.
    first_passphrase: Option<String>,
    usage: crate::usage::UsageMeter,
    trimmer: crate::usage::Trimmer,
    updater: crate::update::Updater,
    /// The community logo of the About section, loaded on first show.
    community_logo: Option<egui::TextureHandle>,
    /// The new token dialog, while open.
    token_editor: Option<access::ScopeChoice>,
    /// A token just made, shown once.
    new_token: Option<String>,
    /// The program's access request on screen.
    consent: Option<access::Consent>,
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
        i18n.set_language(&language(&settings));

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
        // A program's access request brings the window up.
        let shower = Shower {
            window,
            ctx: cc.egui_ctx.clone(),
        };
        let _ = hub
            .access
            .wake
            .set(Box::new(move || crate::tray::WindowControl::show(&shower)));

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
            first_passphrase: None,
            usage: Default::default(),
            trimmer: Default::default(),
            updater: Default::default(),
            community_logo: None,
            token_editor: None,
            new_token: None,
            consent: None,
        };
        // A new version found on start installs right away (Windows: the setup's UAC prompt).
        if app.draft.general.check_updates && crate::update::enabled() {
            let channel = app.draft.general.update_channel;
            app.updater.check(&cc.egui_ctx, true, channel);
        }
        // First start: ask for the passphrase unless one is set already.
        if !app.draft.general.passphrase_asked && app.draft.game.passphrase.is_empty() {
            app.first_passphrase = Some(String::new());
        }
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
                    self.i18n.set_language(&language(&self.draft));
                }
                self.message = Some((self.tr("msg-saved"), OK));
            }
            Err(e) => self.message = Some((e, BAD)),
        }
    }

    fn dirty(&self) -> bool {
        let saved = self.hub.settings();
        // Access is saved as it changes, not with the draft.
        let mut draft = self.draft.clone();
        draft.access = saved.access.clone();
        let ports: Vec<u16> = self
            .ports_text
            .split([',', ' ', ';'])
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        draft != saved
            || ports != saved.game.ports
            || self.headers_text != saved.forwarding.headers.join("\n")
            || self.resources_text != saved.forwarding.resources.join(", ")
    }

    // ---------------------------------------------------------------- pages

    const PAGES: [(Page, &'static str, &'static str); 7] = [
        (Page::Status, icon::PULSE, "nav-status"),
        (Page::Game, icon::GAME_CONTROLLER, "nav-game"),
        (Page::Api, icon::PLUGS_CONNECTED, "nav-api"),
        (Page::Access, icon::SHIELD_CHECK, "nav-access"),
        (Page::Forwarding, icon::CLOUD_ARROW_UP, "nav-forwarding"),
        (Page::Osc, icon::BROADCAST, "nav-osc"),
        (Page::General, icon::GEAR_SIX, "nav-general"),
    ];

    /// The left rail's width: its icons, and with labels the widest label beside them, plus
    /// the panel's margins (8 on each side).
    fn nav_width(&self, ui: &egui::Ui) -> f32 {
        let inner = if self.draft.general.nav_labels {
            let labels: Vec<String> = Self::PAGES.iter().map(|(_, _, k)| self.tr(k)).collect();
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            sc_ui::nav_width(ui, &labels)
        } else {
            sc_ui::NAV_ICON_COLUMN
        };
        inner + 16.0
    }

    /// The pages down the left, with their names beside the icons (as JoystickGobloon); the
    /// arrow at the bottom shows or hides the names and keeps the choice.
    fn nav(&mut self, ui: &mut egui::Ui) {
        let open = self.draft.general.nav_labels;
        ui.add_space(8.0);
        for (page, glyph, key) in Self::PAGES {
            let label = self.tr(key);
            if sc_ui::nav_item(ui, self.page == page, glyph, &label, open).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(8.0);
            let tip = self.tr(if open { "nav-collapse" } else { "nav-expand" });
            if sc_ui::nav_expander(ui, open, &tip).clicked() {
                self.save_now(|s| s.general.nav_labels = !open);
            }
        });
    }

    /// Saves one change at once (not the rest of the draft) and keeps it in the draft too.
    fn save_now(&mut self, change: impl Fn(&mut Settings)) {
        let mut next = self.hub.settings();
        change(&mut next);
        match crate::apply_settings(&self.hub, next) {
            Ok(()) => change(&mut self.draft),
            Err(e) => self.message = Some((e, BAD)),
        }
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
        let [r, g, b] = crate::tray::color(status.status);
        let color = Color32::from_rgb(r, g, b);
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
        if let Some(version) = self.updater.available() {
            let text = self.i18n.trf(
                "update-available",
                &[("version", version.to_string().into())],
            );
            ui.add_space(6.0);
            let link =
                ui.link(RichText::new(format!("{}  {text}", icon::GIFT)).color(sc_ui::ACCENT));
            if link.clicked() {
                self.page = Page::General;
            }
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
        if let Some(r) = self.usage.read() {
            ui.add_space(16.0);
            self.heading(ui, "status-usage");
            ui.label(RichText::new(r.text()).color(MUTED));
        }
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
        // Sticks are read only on Windows so far.
        if cfg!(windows) {
            let label = self.tr("game-joystick");
            ui.add(sc_ui::switch(&mut self.draft.game.joystick, label));
            ui.label(
                RichText::new(self.tr("game-joystick-help"))
                    .small()
                    .color(MUTED),
            );
        }
        ui.horizontal(|ui| {
            ui.label(self.tr("game-ports"));
            ui.add(sc_ui::text_field(&mut self.ports_text).desired_width(200.0));
        });
        ui.label(
            RichText::new(self.tr("game-ports-help"))
                .small()
                .color(MUTED),
        );
        // The game simulation (scmon-mock) only with `developer = true` in the settings file.
        if self.draft.general.developer {
            ui.add_space(10.0);
            let label = self.tr("game-assume");
            ui.add(sc_ui::switch(&mut self.draft.game.assume_running, label));
            ui.label(
                RichText::new(self.tr("game-assume-help"))
                    .small()
                    .color(MUTED),
            );
        }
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
        if self.draft.api.allow_lan {
            let port = self.draft.api.port;
            let all: Vec<_> = crate::discovery::lan_addresses()
                .iter()
                .map(|ip| format!("{ip}:{port}"))
                .collect();
            if !all.is_empty() {
                let text = format!("{} {}", self.tr("api-lan-address"), all.join(" · "));
                ui.label(RichText::new(text).color(OK));
            }
        }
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
        self.update_section(ui);
        ui.add_space(16.0);
        self.heading(ui, "about-title");
        let logo = self.community_logo(ui.ctx()).clone();
        ui.horizontal_top(|ui| {
            let image =
                egui::Image::new((logo.id(), egui::vec2(96.0, 96.0))).sense(egui::Sense::click());
            let r = ui
                .add(image)
                .on_hover_text(self.tr("about-community-tip"))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(RSI_URL));
            }
            ui.add_space(12.0);
            ui.vertical(|ui| {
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
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let source = ui
                        .button(format!(
                            "{}  {}",
                            icon::GITHUB_LOGO,
                            self.tr("about-source")
                        ))
                        .on_hover_text(REPO_URL);
                    if source.clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(REPO_URL));
                    }
                    let bug = ui
                        .button(format!("{}  {}", icon::BUG, self.tr("about-bug")))
                        .on_hover_text(self.tr("about-bug-tip"));
                    if bug.clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(new_issue_url()));
                    }
                });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("ScMon {}", crate::VERSION))
                        .small()
                        .color(MUTED),
                );
            });
        });
    }
}

impl ScMonApp {
    fn community_logo(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.community_logo.get_or_insert_with(|| {
            let img = image::load_from_memory(COMMUNITY_LOGO)
                .expect("embedded logo is a valid PNG")
                .to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            ctx.load_texture("community-logo", pixels, egui::TextureOptions::LINEAR)
        })
    }

    /// Updates: the channel, the check on start, the check button and what it found.
    fn update_section(&mut self, ui: &mut egui::Ui) {
        self.heading(ui, "update-title");
        let label = self.tr("update-on-start");
        ui.add(sc_ui::switch(&mut self.draft.general.check_updates, label));
        ui.add_space(6.0);
        let saved = self.hub.settings().general.update_channel;
        let mut channel = saved;
        ui.horizontal(|ui| {
            ui.label(self.tr("update-channel"));
            let choices = [
                (UpdateChannel::Release, "update-channel-release"),
                (UpdateChannel::Alpha, "update-channel-alpha"),
            ];
            let current = choices
                .iter()
                .find(|(c, _)| *c == channel)
                .map_or(String::new(), |(_, k)| self.tr(k));
            egui::ComboBox::from_id_salt("update-channel")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (c, key) in choices {
                        ui.selectable_value(&mut channel, c, self.tr(key))
                            .on_hover_text(self.tr(&format!("{key}-tip")));
                    }
                });
        });
        // The channel applies at once: the next check follows it.
        if channel != saved {
            self.save_now(|s| s.general.update_channel = channel);
            self.updater.forget();
        }
        ui.add_space(6.0);
        self.updater.ui(ui, &self.i18n, channel);
        if !crate::update::enabled() {
            ui.label(RichText::new(self.tr("update-debug")).small().color(MUTED));
        }
    }

    /// First start: where the game's telemetry passphrase is, a field for it. Saved, or put
    /// off with Later; either way not asked again (the Status page says when the game refuses
    /// one, and the Game page has the field).
    fn first_passphrase_dialog(&mut self, ctx: &egui::Context) {
        if self.first_passphrase.is_none() {
            return;
        }
        // One set in the running channel's user.cfg already: nothing to ask.
        let in_cfg = self
            .hub
            .client()
            .exe_path
            .and_then(|p| crate::detect::channel_of(std::path::Path::new(&p)))
            .is_some_and(|(_, dir)| crate::detect::user_cfg_passphrase(&dir).is_some());
        if in_cfg {
            self.first_passphrase = None;
            self.save_now(|s| s.general.passphrase_asked = true);
            return;
        }
        let Some(text) = self.first_passphrase.as_mut() else {
            return;
        };
        let mut answer = None;
        let show = self.show_passphrase;
        let tr = |k: &str| self.i18n.tr(k);
        let (title, intro, steps, later, save) = (
            tr("first-pass-title"),
            tr("first-pass-intro"),
            [
                tr("first-pass-step-1"),
                tr("first-pass-step-2"),
                tr("first-pass-step-3"),
            ],
            tr("first-pass-later"),
            tr("button-save"),
        );
        let (hide_tip, show_tip, cfg_note) = (
            tr("game-passphrase-hide"),
            tr("game-passphrase-show"),
            tr("first-pass-cfg"),
        );
        let mut toggle = false;
        sc_ui::modal(ctx, "first-passphrase").show(ctx, |ui| {
            ui.set_width(460.0);
            sc_ui::dialog_title(ui, Some((icon::KEY, Some(sc_ui::ACCENT))), &title);
            ui.label(&intro);
            ui.add_space(8.0);
            for (i, step) in steps.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{}.", i + 1))
                            .strong()
                            .color(sc_ui::ACCENT),
                    );
                    ui.label(step);
                });
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add(
                    sc_ui::text_field(text)
                        .password(!show)
                        .char_limit(crate::game::PASSPHRASE_MAX)
                        .desired_width(360.0),
                );
                let (glyph, tip) = if show {
                    (icon::EYE_SLASH, &hide_tip)
                } else {
                    (icon::EYE, &show_tip)
                };
                toggle = sc_ui::icon_button(ui, true, glyph, tip).clicked();
            });
            let check = crate::game::parse_passphrase(text);
            match &check {
                Err(e) => {
                    ui.label(RichText::new(*e).small().color(BAD));
                }
                Ok(_) => {
                    ui.label(RichText::new(&cfg_note).small().color(MUTED));
                }
            }
            ui.add_space(12.0);
            let ok = matches!(check, Ok(Some(_)));
            let buttons = [
                DialogButton::primary(save.clone()).enabled(ok),
                DialogButton::secondary(later.clone()),
            ];
            match sc_ui::dialog_buttons(ui, &buttons) {
                Some(0) => answer = Some(Some(text.trim().to_string())),
                Some(1) => answer = Some(None),
                _ => {}
            }
        });
        if toggle {
            self.show_passphrase = !self.show_passphrase;
        }
        if let Some(passphrase) = answer {
            self.first_passphrase = None;
            self.save_now(|s| {
                s.general.passphrase_asked = true;
                if let Some(p) = &passphrase {
                    s.game.passphrase = p.clone();
                }
            });
            if passphrase.is_some() {
                self.message = Some((self.tr("msg-saved"), OK));
            }
        }
    }
}

/// The UI language: the one chosen, else the system's.
fn language(settings: &Settings) -> String {
    if settings.general.language.is_empty() {
        platform::system_language().to_string()
    } else {
        settings.general.language.clone()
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
        if let Some(prepared) = self.updater.poll(ctx) {
            match crate::update::apply(&prepared) {
                // The new version starts (the installer, or the swapped exe) once this one is gone.
                Ok(()) => std::process::exit(0),
                Err(e) => {
                    let text = self
                        .i18n
                        .trf("update-install-error", &[("error", e.clone().into())]);
                    self.message = Some((text, BAD));
                    self.updater.failed(e);
                }
            }
        }
        let in_tray = self.window.is_some_and(platform::in_tray);
        if let Some(after) = self.trimmer.tick(in_tray) {
            ctx.request_repaint_after(after);
        } else {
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
            .exact_size(self.nav_width(root))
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
        self.first_passphrase_dialog(root.ctx());
        self.consent_dialog(root.ctx());
        self.token_dialogs(root.ctx());
        let frame = egui::Frame::central_panel(&root.ctx().global_style()).inner_margin(18);
        egui::CentralPanel::default().frame(frame).show(root, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.page {
                Page::Status => self.status_page(ui),
                Page::Game => self.game_page(ui),
                Page::Api => self.api_page(ui),
                Page::Access => self.access_page(ui),
                Page::Forwarding => self.forwarding_page(ui),
                Page::Osc => self.osc_page(ui),
                Page::General => self.general_page(ui),
            });
        });
    }
}
