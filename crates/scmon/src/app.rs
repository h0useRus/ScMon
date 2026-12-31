//! The settings window (egui + gob-ui, the RSI launcher's colors). Closing it hides it in
//! the tray; Quit is in the tray menu.

mod about;
mod access;
mod messages;
mod overlay;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
/// A new issue on GitHub, its text started with this build's version and system (nothing else
/// about the user).
pub(crate) fn new_issue_url() -> String {
    let body = format!(
        "SC Monitor {} ({})\n\nWhat happened:\n\nWhat I expected:\n\nSteps:\n",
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

/// Asks for a star on GitHub, a week after the first use. Debug builds show the box at once with
/// `SCMON_STAR=1`.
fn star_prompt() -> sc_ui::StarPrompt {
    if cfg!(debug_assertions) && std::env::var_os("SCMON_STAR").is_some() {
        return sc_ui::StarPrompt::preview();
    }
    sc_ui::StarPrompt::new(crate::settings::data_dir().map(Into::into))
}

/// The page the window opens with; in debug builds `SCMON_PAGE=messages` shows that one
/// (tools/promo/shots.ps1).
fn first_page() -> Page {
    let page = std::env::var("SCMON_PAGE").unwrap_or_default();
    match page.as_str() {
        "messages" if cfg!(debug_assertions) => Page::Messages,
        "general" if cfg!(debug_assertions) => Page::General,
        "about" if cfg!(debug_assertions) => Page::About,
        _ => Page::Status,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Status,
    General,
    Game,
    Api,
    Access,
    Messages,
    Overlay,
    Forwarding,
    Osc,
    About,
}

/// Shows the window from the tray thread.
#[derive(Clone)]
struct Shower {
    window: Option<Window>,
    ctx: egui::Context,
    /// `ScMonApp::to_tray`: called off once the window is asked for.
    to_tray: Arc<AtomicBool>,
}

impl crate::tray::WindowControl for Shower {
    fn show(&self) {
        self.to_tray.store(false, Ordering::SeqCst);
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
    /// Started in the tray, and the window is not there yet: see `logic`.
    to_tray: Arc<AtomicBool>,
    /// The first frame was drawn.
    drawn: bool,
    updater: crate::update::Updater,
    /// The logo of the About page.
    logo: about::Logo,
    /// The box asking for a star on GitHub.
    star: sc_ui::StarPrompt,
    /// The new token dialog, while open.
    token_editor: Option<access::ScopeChoice>,
    /// A token just made, shown once.
    new_token: Option<String>,
    /// The program's access request on screen.
    consent: Option<access::Consent>,
    overlay: crate::overlay::Overlay,
    /// Which skin the overlay wears.
    overlay_look: sc_ui::switcher::Switcher,
    /// The overlay's new key combination is being pressed.
    overlay_key_wait: bool,
    /// The Windows key was held in the last frame of that.
    overlay_win_key: bool,
    /// Messages that did not get onto the screen, for the log.
    overlay_watch: overlay::Watch,
}

impl ScMonApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        hub: Arc<Hub>,
        instance: platform::InstanceEvent,
        minimized: bool,
    ) -> Self {
        sc_ui::install_with(&cc.egui_ctx, crate::overlay::add_fonts);
        cc.egui_ctx.add_plugin(SmallTextures);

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
        let to_tray = Arc::new(AtomicBool::new(minimized));
        let access = Shower {
            window,
            ctx: cc.egui_ctx.clone(),
            to_tray: to_tray.clone(),
        };
        crate::tray::spawn(hub.clone(), captions, access.clone());
        let shower = access.clone();
        platform::listen_instance(
            instance,
            Box::new(move || crate::tray::WindowControl::show(&shower)),
        );
        // A program's access request brings the window up.
        let _ = hub
            .access
            .wake
            .set(Box::new(move || crate::tray::WindowControl::show(&access)));
        let ctx = cc.egui_ctx.clone();
        let _ = hub
            .messages
            .wake
            .set(Box::new(move || ctx.request_repaint()));

        let mut app = Self {
            hub,
            i18n,
            window,
            page: first_page(),
            draft: settings,
            ports_text: String::new(),
            headers_text: String::new(),
            resources_text: String::new(),
            show_passphrase: false,
            message: None,
            first_passphrase: None,
            usage: Default::default(),
            trimmer: Default::default(),
            to_tray,
            drawn: false,
            updater: Default::default(),
            logo: about::Logo::default(),
            star: star_prompt(),
            token_editor: None,
            new_token: None,
            consent: None,
            overlay: Default::default(),
            overlay_look: Default::default(),
            overlay_key_wait: false,
            overlay_win_key: false,
            overlay_watch: Default::default(),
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

    const PAGES: [(Page, &'static str, &'static str); 10] = [
        (Page::Status, icon::PULSE, "nav-status"),
        (Page::General, icon::GEAR_SIX, "nav-general"),
        (Page::Game, icon::GAME_CONTROLLER, "nav-game"),
        (Page::Api, icon::PLUGS_CONNECTED, "nav-api"),
        (Page::Access, icon::SHIELD_CHECK, "nav-access"),
        (Page::Messages, icon::WARNING, "nav-messages"),
        (Page::Overlay, icon::STACK, "nav-overlay"),
        (Page::Forwarding, icon::CLOUD_ARROW_UP, "nav-forwarding"),
        (Page::Osc, icon::BROADCAST, "nav-osc"),
        (Page::About, icon::INFO, "nav-about"),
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

    /// The title above a group of settings (as the other Gobloon apps); the first one of a page
    /// stands at its top.
    fn section(&self, ui: &mut egui::Ui, glyph: &str, key: &str) {
        if ui.min_rect().height() > 1.0 {
            ui.add_space(18.0);
        }
        ui.label(RichText::new(format!("{glyph}  {}", self.tr(key))).strong());
        ui.add_space(4.0);
    }

    /// Small print under a setting.
    fn help(&self, ui: &mut egui::Ui, key: &str) {
        ui.label(RichText::new(self.tr(key)).small().color(MUTED));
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
                self.page = Page::About;
            }
        }
        self.section(ui, icon::GAME_CONTROLLER, "status-client");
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

        ui.add_space(20.0);
        let base = format!("http://127.0.0.1:{}", self.hub.settings().api.port);
        let copilot = crate::tray::copilot_exe().is_some();
        // Square ones side by side: a big icon, the name under it.
        let gap = 12.0;
        let side = ((ui.available_width() - 2.0 * gap) / 3.0)
            .floor()
            .min(144.0);
        let button = |ui: &mut egui::Ui, on: bool, glyph: &str, key: &str| {
            let name = self.tr(key);
            let r = ui.add_enabled(on, egui::Button::new("").min_size(egui::Vec2::splat(side)));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, &name));
            let mut color = ui.style().interact(&r).text_color();
            if !on {
                color = color.gamma_multiply(0.4);
            }
            for (text, y, size) in [(glyph, 0.4, 0.38), (&name, 0.78, 0.115)] {
                ui.painter().text(
                    r.rect.center_top() + egui::vec2(0.0, side * y),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional((side * size).max(14.0)),
                    color,
                );
            }
            r.clicked()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if button(ui, copilot, icon::AIRPLANE_TILT, "status-copilot") {
                crate::tray::launch_copilot();
            }
            if button(ui, true, icon::GAUGE, "tray-dashboard") {
                platform::open(&format!("{base}/"));
            }
            if button(ui, true, icon::BRACKETS_CURLY, "tray-docs") {
                platform::open(&format!("{base}/docs"));
            }
        });
        ui.add_space(6.0);
        self.api_address(ui, &format!("{base}/api/v1"));
        if let Some(r) = self.usage.read() {
            self.section(ui, icon::PULSE, "status-usage");
            ui.label(RichText::new(r.text()).color(MUTED));
        }
    }

    /// The API's address, copied by a click on it or on the button beside it (a tick says so).
    /// Not opened: the bare address has no page.
    fn api_address(&self, ui: &mut egui::Ui, url: &str) {
        let id = egui::Id::unique("api-address-copied");
        let now = ui.input(|i| i.time);
        ui.horizontal(|ui| {
            let link = ui.link(RichText::new(url).monospace().color(sc_ui::ACCENT));
            let tip = self.tr("access-copy");
            let link = link.on_hover_text(&tip);
            let copied = ui
                .data(|d| d.get_temp::<f64>(id))
                .is_some_and(|at| now - at < 2.0);
            let glyph = if copied { icon::CHECK } else { icon::COPY };
            let button = sc_ui::icon_button(ui, true, glyph, &tip);
            if link.clicked() || button.clicked() {
                ui.ctx().copy_text(url.into());
                ui.data_mut(|d| d.insert_temp(id, now));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(2));
            }
        });
    }

    fn game_page(&mut self, ui: &mut egui::Ui) {
        self.section(ui, icon::GAME_CONTROLLER, "game-title");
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
        self.section(ui, icon::POWER, "game-enable");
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
        self.section(ui, icon::PLUGS_CONNECTED, "game-port-title");
        let label = self.tr("game-port-from-log");
        ui.add(sc_ui::switch(&mut self.draft.game.port_from_log, label));
        ui.horizontal(|ui| {
            ui.label(self.tr("game-ports"));
            ui.add(sc_ui::text_field(&mut self.ports_text).desired_width(200.0));
        });
        self.help(ui, "game-ports-help");
        // Sticks are read only on Windows so far.
        if cfg!(windows) {
            self.section(ui, icon::JOYSTICK, "game-joystick-title");
            let label = self.tr("game-joystick");
            ui.add(sc_ui::switch(&mut self.draft.game.joystick, label));
            self.help(ui, "game-joystick-help");
        }
        // The game simulation (scmon-mock) only with `developer = true` in the settings file.
        if self.draft.general.developer {
            self.section(ui, icon::BUG, "game-developer");
            let label = self.tr("game-assume");
            ui.add(sc_ui::switch(&mut self.draft.game.assume_running, label));
            self.help(ui, "game-assume-help");
        }
    }

    fn api_page(&mut self, ui: &mut egui::Ui) {
        self.section(ui, icon::PLUGS_CONNECTED, "api-title");
        ui.horizontal(|ui| {
            ui.label(self.tr("api-port"));
            ui.add(
                Spin::new(&mut self.draft.api.port)
                    .range(1024..=65535)
                    .width(80.0),
            );
        });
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
        self.section(ui, icon::BROADCAST, "api-lan-title");
        let label = self.tr("api-lan");
        ui.add(sc_ui::switch(&mut self.draft.api.allow_lan, label));
        self.help(ui, "api-lan-help");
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
        self.section(ui, icon::KEY, "api-token-title");
        ui.horizontal(|ui| {
            ui.label(self.tr("api-token"));
            ui.add(sc_ui::text_field(&mut self.draft.api.token).desired_width(300.0));
            if sc_ui::icon_button(ui, true, icon::ARROWS_CLOCKWISE, &self.tr("api-generate"))
                .clicked()
            {
                self.draft.api.token = random_token();
            }
        });
    }

    fn forwarding_page(&mut self, ui: &mut egui::Ui) {
        self.section(ui, icon::CLOUD_ARROW_UP, "fwd-title");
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
        self.section(ui, icon::BROADCAST, "osc-title");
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
        self.section(ui, icon::LIST_BULLETS, "osc-mappings");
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
        self.section(ui, icon::POWER, "general-startup");
        let label = self.tr("general-autostart");
        ui.add(sc_ui::switch(&mut self.draft.general.autostart, label));
        if crate::tray::copilot_exe().is_some() {
            let label = self.tr("general-copilot");
            let on = &mut self.draft.general.copilot_with_game;
            ui.add(sc_ui::switch(on, label))
                .on_hover_text(self.i18n.tr("general-copilot-hint"));
        }
        let label = self.tr("update-on-start");
        ui.add(sc_ui::switch(&mut self.draft.general.check_updates, label));
        self.section(ui, icon::TRANSLATE, "general-appearance");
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
            ui.label(self.tr("general-units"));
            let name = |u| match u {
                Units::Metric => self.tr("units-metric"),
                Units::Imperial => self.tr("units-imperial"),
            };
            let names = Units::ALL.map(|u| (u, name(u)));
            egui::ComboBox::from_id_salt("units")
                .selected_text(name(self.draft.general.units))
                .show_ui(ui, |ui| {
                    for (u, name) in names {
                        ui.selectable_value(&mut self.draft.general.units, u, name);
                    }
                });
        });
        self.help(ui, "general-units-help");
        self.section(ui, icon::FILE_TEXT, "general-log");
        ui.horizontal(|ui| {
            ui.label(self.tr("general-log-level"));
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

/// egui makes the texture of its glyphs as wide as the graphics card can (16384 pixels), nearly
/// all of it empty: megabytes in memory, in the driver and on the card. For every window alike,
/// or each frame would make it anew. The side is also its greatest height: room for the overlay's
/// biggest letters on a 4K screen.
struct SmallTextures;

impl SmallTextures {
    const SIDE: usize = 4096;
}

impl egui::Plugin for SmallTextures {
    fn debug_name(&self) -> &'static str {
        "small textures"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        // Only in a window's first pass; without it egui keeps what it had.
        if let Some(side) = &mut input.max_texture_side {
            *side = (*side).min(Self::SIDE);
        }
    }
}

/// How often the overlay looks which window is in front.
const OVERLAY_EVERY: Duration = Duration::from_millis(250);

impl eframe::App for ScMonApp {
    /// Nothing: the overlay's windows are transparent, and this one's panels cover all of it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Also in the tray, where nothing is drawn: or the window coming back is not noticed.
        self.star.watch(ctx);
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
                Ok(()) => {
                    self.hub.shards.save();
                    std::process::exit(0)
                }
                Err(e) => {
                    let text = self
                        .i18n
                        .trf("update-install-error", &[("error", e.clone().into())]);
                    self.message = Some((text, BAD));
                    self.updater.failed(e);
                }
            }
        }
        if self.overlay_tick(ctx) {
            // Soon enough after the game comes to the front.
            ctx.request_repaint_after(OVERLAY_EVERY);
        }
        // eframe shows the window once its first frame is drawn (not every pass draws), whatever
        // it was before: into the tray (again) after it, unless it was asked for meanwhile.
        if self.drawn
            && self.to_tray.swap(false, Ordering::SeqCst)
            && let Some(w) = self.window
        {
            platform::hide_to_tray(w);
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
        self.drawn = true;
        if self.to_tray.load(Ordering::SeqCst) {
            root.ctx().request_repaint();
            return;
        }
        if self.window.is_some_and(platform::in_tray) {
            return;
        }
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(self.nav_width(root))
            .show(root, |ui| self.nav(ui));
        let buttons = egui::Panel::bottom("buttons").show(root, |ui| {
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
        let texts = sc_ui::StarTexts {
            title: &self.i18n.tr("star-title"),
            text: &self.i18n.tr("star-text"),
            star: &self.i18n.tr("star-open"),
            later: &self.i18n.tr("star-later"),
        };
        let above = buttons.response.rect.height();
        self.star.show(root.ctx(), above, REPO_URL, &texts);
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
                Page::Messages => self.messages_page(ui),
                Page::Overlay => self.overlay_page(ui),
                Page::Forwarding => self.forwarding_page(ui),
                Page::Osc => self.osc_page(ui),
                Page::General => self.general_page(ui),
                Page::About => self.about_page(ui),
            });
        });
    }
}
