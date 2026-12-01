//! The dashboard window: top bar (pages, client channel, link status, clock, full screen,
//! settings) and the pages, all fed by one SSE stream from ScMon.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, vec2};
use gob_i18n::I18n;
use sc_ui::{ACCENT, BAD, BG_DEEP, GLOW, GRAY, LINE, MUTED, OK, PANEL, TEXT, icon};
use scmon_client::{Client, Live};
use scmon_model::*;
use serde_json::Value;

use crate::settings::{self, Settings};

/// Every resource the pages read.
const RESOURCES: &[&str] = &[
    "system/status",
    "system/client",
    "session",
    "session/performance",
    "session/network",
    "player",
    "player/vitals",
    "player/environment",
    "player/location",
    "wallet",
    "contracts/tracked",
    "vehicle",
    "vehicle/flight",
    "vehicle/flight/assists",
    "vehicle/flight/boost",
    "vehicle/fuel",
    "vehicle/landing-gear",
    "vehicle/lights",
    "vehicle/power",
    "vehicle/shields",
    "vehicle/doors",
    "vehicle/master-mode",
    "vehicle/quantum",
    "vehicle/warnings",
    "vehicle/hud",
    "vehicle/weapons",
    "vehicle/countermeasures",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Character,
    Flight,
    Ship,
    Session,
}

impl Page {
    fn key(self) -> &'static str {
        match self {
            Page::Character => "character",
            Page::Flight => "flight",
            Page::Ship => "ship",
            Page::Session => "session",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "flight" => Page::Flight,
            "ship" => Page::Ship,
            "session" => Page::Session,
            _ => Page::Character,
        }
    }
}

/// Centre of the MFD.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MfdPage {
    Flt,
    Pwr,
    Ship,
    Wpn,
}

/// Sends changes to ScMon off the UI thread and collects the answers.
pub struct Commander {
    client: Client,
    tx: Sender<(String, Result<CommandResult, scmon_client::Error>)>,
    rx: Receiver<(String, Result<CommandResult, scmon_client::Error>)>,
    ctx: egui::Context,
}

impl Commander {
    fn new(client: Client, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            client,
            tx,
            rx,
            ctx,
        }
    }

    fn run(
        &self,
        label: String,
        f: impl FnOnce(&Client) -> Result<CommandResult, scmon_client::Error> + Send + 'static,
    ) {
        let (client, tx, ctx) = (self.client.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = f(&client);
            let _ = tx.send((label, r));
            ctx.request_repaint();
        });
    }

    /// PATCH `resource` with `body`.
    pub fn patch(&self, label: &str, resource: &'static str, body: Value) {
        self.run(label.to_string(), move |c| c.patch(resource, &body));
    }

    /// POST to a command or action path.
    pub fn post(&self, label: &str, path: String, body: Value) {
        self.run(label.to_string(), move |c| c.post(&path, &body));
    }
}

pub struct CoPilot {
    pub settings: Settings,
    pub i18n: I18n,
    pub client: Client,
    pub live: Live,
    pub cmd: Commander,
    pub page: Page,
    pub mfd: MfdPage,
    /// Journal entries removed by the user (event seq), and everything up to a "clear".
    pub dismissed: HashSet<u64>,
    pub cleared_up_to: u64,
    /// Ship actions from the game catalog (5.x), for LANDING / DOCKING.
    pub ship_actions: Option<Vec<GameAction>>,
    actions_asked: Option<Instant>,
    toast: Option<(String, Color32, Instant)>,
    show_settings: bool,
    draft: Settings,
    fullscreen: bool,
    /// Hold-to-activate start per button id.
    pub holds: std::collections::HashMap<&'static str, Instant>,
}

impl CoPilot {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: Settings) -> Self {
        sc_ui::install(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(settings.zoom.clamp(0.6, 2.0));
        let mut i18n = I18n::new(crate::LANGUAGES, None);
        let lang = if settings.language.is_empty() {
            crate::platform::system_language().to_string()
        } else {
            settings.language.clone()
        };
        i18n.set_language(&lang);
        let client = Client::new(&settings.url, Some(&settings.token));
        let ctx = cc.egui_ctx.clone();
        let live = Live::start(&client, RESOURCES, 10.0, move || ctx.request_repaint());
        let cmd = Commander::new(client.clone(), cc.egui_ctx.clone());
        Self {
            page: Page::from_key(&settings.page),
            draft: settings.clone(),
            settings,
            i18n,
            client,
            live,
            cmd,
            mfd: MfdPage::Ship,
            dismissed: HashSet::new(),
            cleared_up_to: 0,
            ship_actions: None,
            actions_asked: None,
            toast: None,
            show_settings: false,
            fullscreen: false,
            holds: Default::default(),
        }
    }

    pub fn tr(&self, key: &str) -> String {
        self.i18n.tr(key)
    }

    pub fn writable(&self) -> bool {
        self.live.writable()
    }

    fn reconnect(&mut self, ctx: &egui::Context) {
        self.client = Client::new(&self.settings.url, Some(&self.settings.token));
        let c = ctx.clone();
        self.live = Live::start(&self.client, RESOURCES, 10.0, move || c.request_repaint());
        self.cmd = Commander::new(self.client.clone(), ctx.clone());
        self.ship_actions = None;
    }

    fn poll(&mut self) {
        self.live.drain();
        while let Ok((label, r)) = self.cmd.rx.try_recv() {
            let (text, color) = match r {
                Ok(res) if res.sent.is_empty() => {
                    (format!("{label}: {}", self.tr("toast-already")), MUTED)
                }
                Ok(res) if res.ok => (format!("{label}: OK"), OK),
                Ok(res) => {
                    let s = res
                        .sent
                        .iter()
                        .map(|o| format!("{} {:?}", o.action, o.status))
                        .collect::<Vec<_>>()
                        .join(", ");
                    (format!("{label}: {s}"), sc_ui::WARN)
                }
                Err(scmon_client::Error::Api { error, .. })
                    if error.error == "actions_unsupported" =>
                {
                    (
                        format!("{label}: {}", self.tr("toast-readonly")),
                        sc_ui::WARN,
                    )
                }
                Err(e) => (format!("{label}: {e}"), BAD),
            };
            self.toast = Some((text, color, Instant::now()));
        }
        // The ship action catalog, once per connection while the client takes actions.
        if self.ship_actions.is_none()
            && self.writable()
            && self
                .actions_asked
                .is_none_or(|t| t.elapsed() > Duration::from_secs(10))
        {
            self.actions_asked = Some(Instant::now());
            self.ship_actions = self.client.actions("vehicle/actions").ok();
        }
    }

    // ---------------------------------------------------------------- top bar

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (page, glyph, key) in [
                (Page::Character, icon::USER, "page-character"),
                (Page::Flight, icon::AIRPLANE_TILT, "page-flight"),
                (Page::Ship, icon::ROCKET, "page-ship"),
                (Page::Session, icon::LIST_BULLETS, "page-session"),
            ] {
                if self
                    .tab(ui, self.page == page, glyph, &self.tr(key))
                    .clicked()
                {
                    self.page = page;
                    self.settings.page = page.key().into();
                    settings::save(&self.settings);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self
                    .square(ui, icon::GEAR_SIX, &self.tr("settings"))
                    .clicked()
                {
                    self.draft = self.settings.clone();
                    self.show_settings = true;
                }
                let fs_glyph = if self.fullscreen {
                    icon::CORNERS_IN
                } else {
                    icon::CORNERS_OUT
                };
                if self.square(ui, fs_glyph, &self.tr("fullscreen")).clicked() {
                    self.fullscreen = !self.fullscreen;
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                }
                let (h, m, _) = crate::platform::local_time();
                self.boxed(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{h:02}:{m:02}"))
                            .font(FontId::proportional(18.0))
                            .color(TEXT),
                    );
                });
                self.link_pill(ui);
                self.channel_switch(ui);
            });
        });
    }

    fn tab(&self, ui: &mut egui::Ui, selected: bool, glyph: &str, caption: &str) -> egui::Response {
        let text = format!("{glyph}  {}", caption.to_uppercase());
        let galley = ui
            .painter()
            .layout_no_wrap(text.clone(), FontId::proportional(12.5), TEXT);
        let size = vec2(galley.size().x + 28.0, 36.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        let fill = if selected {
            Color32::from_rgb(0x16, 0x34, 0x52)
        } else {
            PANEL
        };
        p.rect_filled(rect, 3.0, fill);
        let stroke = if selected {
            Stroke::new(1.5, ACCENT)
        } else if resp.hovered() {
            Stroke::new(1.0, ACCENT)
        } else {
            Stroke::new(1.0, LINE)
        };
        p.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
        if selected {
            p.rect_stroke(
                rect.expand(2.0),
                4.0,
                Stroke::new(3.0, GLOW.gamma_multiply(0.15)),
                StrokeKind::Outside,
            );
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.5),
            if selected { TEXT } else { MUTED },
        );
        resp
    }

    fn square(&self, ui: &mut egui::Ui, glyph: &str, tip: &str) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
        let p = ui.painter();
        p.rect_filled(rect, 3.0, PANEL);
        p.rect_stroke(
            rect,
            3.0,
            Stroke::new(1.0, if resp.hovered() { ACCENT } else { LINE }),
            StrokeKind::Inside,
        );
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(16.0),
            TEXT,
        );
        resp.on_hover_text(tip)
    }

    fn boxed(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(3)
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, add);
    }

    fn link_pill(&self, ui: &mut egui::Ui) {
        let status = self.live.data::<SystemStatus>("system/status");
        let (color, key) = match (&status, self.live.connected) {
            (_, false) => (BAD, "link-no-scmon"),
            (Some(s), true) => match s.status {
                LinkStatus::Gray => (GRAY, "link-gray"),
                LinkStatus::Blue => (GLOW, "link-blue"),
                LinkStatus::Green => (OK, "link-green"),
                LinkStatus::Red => (BAD, "link-red"),
            },
            (None, true) => (GRAY, "link-gray"),
        };
        let tip = status.and_then(|s| s.reason).unwrap_or_default();
        self.boxed(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, color);
                ui.painter()
                    .circle_filled(r.center(), 8.0, color.gamma_multiply(0.2));
                ui.label(
                    RichText::new(self.tr(key).to_uppercase())
                        .size(12.0)
                        .color(TEXT),
                );
            });
        });
        let _ = tip;
    }

    fn channel_switch(&mut self, ui: &mut egui::Ui) {
        let client = self.live.data::<ClientInfo>("system/client");
        let running = client.as_ref().and_then(|c| c.channel.clone());
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(3)
            .inner_margin(egui::Margin::symmetric(2, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // Right to left: AUTO, PTU, LIVE.
                    for (label, choice) in [("AUTO", "auto"), ("PTU", "ptu"), ("LIVE", "live")] {
                        let active = match running.as_deref() {
                            Some(ch) if choice != "auto" => ch.eq_ignore_ascii_case(label),
                            None => choice == "auto",
                            _ => false,
                        };
                        let (rect, resp) = ui.allocate_exact_size(vec2(48.0, 30.0), Sense::click());
                        let p = ui.painter();
                        if active {
                            p.rect_filled(rect, 2.0, Color32::from_rgb(0x16, 0x34, 0x52));
                            p.line_segment(
                                [rect.left_bottom(), rect.right_bottom()],
                                Stroke::new(2.0, ACCENT),
                            );
                        }
                        p.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(12.0),
                            if active { TEXT } else { MUTED },
                        );
                        if resp.on_hover_text(self.i18n.tr("channel-tip")).clicked() {
                            let body = serde_json::json!({ "game": { "channel": choice } });
                            let client = self.client.clone();
                            std::thread::spawn(move || {
                                let _ = client.put_config(&body);
                            });
                        }
                    }
                });
            });
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        let mut save = false;
        egui::Window::new(self.tr("settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::Grid::new("set")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(self.i18n.tr("set-url"));
                        ui.add(sc_ui::text_field(&mut self.draft.url).desired_width(260.0));
                        ui.end_row();
                        ui.label(self.i18n.tr("set-token"));
                        ui.add(
                            sc_ui::text_field(&mut self.draft.token)
                                .desired_width(260.0)
                                .password(true),
                        );
                        ui.end_row();
                        ui.label(self.i18n.tr("set-language"));
                        let mut options = vec![(String::new(), self.i18n.tr("language-system"))];
                        options.extend(self.i18n.languages());
                        let current = options
                            .iter()
                            .find(|(c, _)| *c == self.draft.language)
                            .map(|(_, n)| n.clone())
                            .unwrap_or_default();
                        egui::ComboBox::from_id_salt("lang")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for (code, name) in options {
                                    ui.selectable_value(&mut self.draft.language, code, name);
                                }
                            });
                        ui.end_row();
                        ui.label(self.i18n.tr("set-zoom"));
                        ui.add(
                            sc_ui::Spin::new(&mut self.draft.zoom)
                                .range(0.6..=2.0)
                                .step(0.1)
                                .decimals(1)
                                .width(70.0),
                        );
                        ui.end_row();
                    });
                let label = self.i18n.tr("set-on-top");
                ui.add(sc_ui::switch(&mut self.draft.always_on_top, label));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("{}  {}", icon::HEART, self.i18n.tr("support")))
                        .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(crate::DONATE_URL));
                    }
                    ui.label(
                        RichText::new(format!("ScCoPilot {}", crate::VERSION))
                            .small()
                            .color(MUTED),
                    );
                });
                ui.add_space(8.0);
                let buttons = [
                    sc_ui::DialogButton::primary(self.i18n.tr("save")),
                    sc_ui::DialogButton::secondary(self.i18n.tr("cancel")),
                ];
                match sc_ui::dialog_buttons(ui, &buttons) {
                    Some(0) => save = true,
                    Some(1) => self.show_settings = false,
                    _ => {}
                }
            });
        if !open {
            self.show_settings = false;
        }
        if save {
            let reconnect =
                self.draft.url != self.settings.url || self.draft.token != self.settings.token;
            let lang_changed = self.draft.language != self.settings.language;
            self.settings = self.draft.clone();
            settings::save(&self.settings);
            ctx.set_zoom_factor(self.settings.zoom.clamp(0.6, 2.0));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                if self.settings.always_on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                },
            ));
            if lang_changed {
                let lang = if self.settings.language.is_empty() {
                    crate::platform::system_language().to_string()
                } else {
                    self.settings.language.clone()
                };
                self.i18n.set_language(&lang);
            }
            if reconnect {
                self.reconnect(ctx);
            }
            self.show_settings = false;
        }
    }

    /// Shown while ScMon does not answer.
    fn no_scmon(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.28);
            ui.label(RichText::new(icon::PLUGS).size(56.0).color(MUTED));
            ui.add_space(8.0);
            ui.label(RichText::new(self.tr("no-scmon")).size(22.0).color(TEXT));
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    self.settings.url,
                    self.live.last_error.clone().unwrap_or_default()
                ))
                .color(MUTED),
            );
            ui.add_space(12.0);
            if let Some(exe) = crate::platform::scmon_exe() {
                if ui
                    .button(format!("{}  {}", icon::PLAY, self.tr("start-scmon")))
                    .clicked()
                    && let Err(e) = std::process::Command::new(&exe).spawn()
                {
                    self.toast = Some((e.to_string(), BAD, Instant::now()));
                }
            } else {
                ui.label(RichText::new(self.tr("scmon-missing")).color(MUTED));
            }
        });
    }

    fn bottom_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let player = self.live.data::<Player>("player");
            let vehicle = self.live.data::<Vehicle>("vehicle");
            let client = self.live.data::<ClientInfo>("system/client");
            let name = player
                .and_then(|p| p.name)
                .unwrap_or_else(|| self.tr("pilot"));
            ui.label(RichText::new(sc_ui::spaced(&name)).size(12.0).color(MUTED));
            ui.label(
                RichText::new(format!("{}TLM LINK", icon::CARET_RIGHT))
                    .size(12.0)
                    .color(if self.live.connected { GLOW } else { MUTED })
                    .strong(),
            );
            if let Some(v) = vehicle {
                ui.label(
                    RichText::new(format!("{}{}", icon::CARET_RIGHT, v.name.to_uppercase()))
                        .size(12.0)
                        .color(TEXT)
                        .strong(),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(c) = client {
                    let caps = match c.capabilities.actions {
                        Some(true) => self.tr("caps-control"),
                        Some(false) => self.tr("caps-read"),
                        None => String::new(),
                    };
                    let text = format!(
                        "{} {} {}",
                        c.channel.unwrap_or_default(),
                        c.version.unwrap_or_default(),
                        caps
                    );
                    ui.label(RichText::new(text).size(11.0).color(MUTED));
                }
                if let Some((text, color, at)) = &self.toast
                    && at.elapsed() < Duration::from_secs(4)
                {
                    ui.label(RichText::new(text).size(12.0).color(*color));
                }
            });
        });
    }
}

impl eframe::App for CoPilot {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        // Animations (ECG, scan line, flashing lamps) and the clock.
        ctx.request_repaint_after(Duration::from_millis(50));
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let w = [r.min.x, r.min.y, r.width(), r.height()];
            if self.settings.window != Some(w)
                && !self.fullscreen
                && ctx.input(|i| i.pointer.any_released())
            {
                self.settings.window = Some(w);
                settings::save(&self.settings);
            }
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let bar = egui::Frame::new()
            .fill(BG_DEEP)
            .inner_margin(egui::Margin::symmetric(10, 8));
        egui::Panel::top("top")
            .frame(bar)
            .show(root, |ui| self.top_bar(ui));
        egui::Panel::bottom("bottom")
            .frame(bar)
            .show(root, |ui| self.bottom_bar(ui));
        let page = egui::Frame::new().fill(sc_ui::BG).inner_margin(10);
        egui::CentralPanel::default().frame(page).show(root, |ui| {
            if !self.live.connected && self.live.values.is_empty() {
                self.no_scmon(ui);
                return;
            }
            match self.page {
                Page::Character => self.character_page(ui),
                Page::Flight => self.flight_page(ui),
                Page::Ship => self.ship_page(ui),
                Page::Session => self.session_page(ui),
            }
        });
        self.settings_window(&ctx);
    }
}

/// Lays out `n` columns with the given width fractions and a gap; calls `f(i, ui)` in each.
pub fn columns(
    ui: &mut egui::Ui,
    fractions: &[f32],
    gap: f32,
    mut f: impl FnMut(usize, &mut egui::Ui),
) {
    let h = ui.available_height();
    let total = ui.available_width() - gap * (fractions.len() as f32 - 1.0);
    let sum: f32 = fractions.iter().sum();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, fr) in fractions.iter().enumerate() {
            let w = total * fr / sum;
            ui.allocate_ui_with_layout(
                vec2(w, h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(w);
                    ui.set_max_height(h);
                    f(i, ui);
                },
            );
        }
    });
}

/// Splits the height into rows with the given fractions.
pub fn rows(
    ui: &mut egui::Ui,
    fractions: &[f32],
    gap: f32,
    mut f: impl FnMut(usize, &mut egui::Ui),
) {
    let w = ui.available_width();
    let total = ui.available_height() - gap * (fractions.len() as f32 - 1.0);
    let sum: f32 = fractions.iter().sum();
    ui.spacing_mut().item_spacing.y = gap;
    for (i, fr) in fractions.iter().enumerate() {
        let h = total * fr / sum;
        ui.allocate_ui_with_layout(vec2(w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(vec2(w, h));
            ui.set_max_height(h);
            f(i, ui);
        });
    }
}

/// A card that fills its cell.
pub fn cell_card<R>(
    ui: &mut egui::Ui,
    title: &str,
    mark: Color32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let w = ui.available_width();
    let h = ui.available_height();
    // The frame adds 12 px margins left/right, 10 px top/bottom and a 1 px stroke.
    let inner = vec2((w - 26.0).max(10.0), (h - 22.0).max(10.0));
    sc_ui::card_sized(ui, title, mark, Some(inner), add).inner
}
