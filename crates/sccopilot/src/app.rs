//! The dashboard window: top bar (screen tabs, client channel, link status, clock, full screen,
//! layout editor, own window, settings) and the screen, all fed by one SSE stream from ScMon.
//! The user lays out the screens (layout.rs, screens.rs).

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, vec2};
use gob_i18n::I18n;
use sc_ui::{ACCENT, BAD, BG_DEEP, GLOW, GRAY, LINE, MUTED, OK, PANEL, TEXT, icon};
use scmon_client::{Client, Live};
use scmon_model::*;
use serde_json::Value;

use crate::layout::{Op, Target};
use crate::screens::Dragged;
use crate::settings::{self, Settings};

/// The game's own frame rate (20 Hz): the flight display eases between frames.
const STREAM_HZ: f32 = 20.0;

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
    "navigation/heading-marker",
];

/// An MFD's page; the arrows under the display (or a right click on it) turn them round.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MfdPage {
    /// The primary flight display (the drive display in a ground vehicle, the biometrics on
    /// foot).
    Navigation,
    /// The ship: its top view in the shield, armour and hull rings, its systems.
    Status,
    /// Power distribution.
    Power,
    Weapons,
}

impl MfdPage {
    pub const ALL: [MfdPage; 4] = [
        MfdPage::Navigation,
        MfdPage::Status,
        MfdPage::Power,
        MfdPage::Weapons,
    ];

    /// The page's name, under the display.
    pub fn label(self) -> &'static str {
        match self {
            MfdPage::Navigation => "NAVIGATION",
            MfdPage::Status => "STATUS",
            MfdPage::Power => "POWER",
            MfdPage::Weapons => "WEAPONS",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    /// The next page, round.
    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    /// The previous page, round.
    pub fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }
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
    /// Ground proximity warnings (own thread and stream).
    pub gpws: crate::gpws::Gpws,
    /// The screen shown in the main window (index in the layout).
    pub screen: usize,
    /// The layout editor is on.
    pub editing: bool,
    /// Drawing a block alone in its own window (the MFDs then fill it, without a card).
    pub bare: bool,
    /// Own windows by title: whether they are drawn borderless now (pinned ones are).
    pub borderless: std::collections::HashMap<String, bool>,
    /// The own windows drawn this frame (a closed one forgets its border state).
    pub windows_shown: std::collections::HashSet<String>,
    /// A screen being renamed and the text so far.
    rename: Option<(String, String)>,
    /// The page each MFD block shows (absent: its default, see [crate::actions::default_page]).
    pub mfd_pages: std::collections::HashMap<&'static str, MfdPage>,
    /// Journal entries removed by the user (event seq), and everything up to a "clear".
    /// Journal entries closed by the user: (seq, time), as seq starts over with ScMon.
    pub dismissed: HashSet<(u64, i64)>,
    /// "Clear": events up to this time are hidden.
    pub cleared_at_ms: i64,
    /// Ship actions from the game catalog (5.x), for LANDING / DOCKING.
    pub ship_actions: Option<Vec<GameAction>>,
    actions_asked: Option<Instant>,
    /// The catalog request in flight (it may take seconds: never on the UI thread).
    actions_rx: Option<Receiver<Option<Vec<GameAction>>>>,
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
        let live = Live::start(&client, RESOURCES, STREAM_HZ, move || ctx.request_repaint());
        let cmd = Commander::new(client.clone(), cc.egui_ctx.clone());
        let gpws = crate::gpws::Gpws::start(
            &client,
            settings.terrain_warning,
            settings.sound,
            cc.egui_ctx.clone(),
        );
        let mut settings = settings;
        settings.layout.normalize();
        let screen = settings
            .layout
            .screens
            .iter()
            .position(|s| s.id == settings.page)
            .unwrap_or(0);
        Self {
            screen,
            editing: false,
            bare: false,
            borderless: Default::default(),
            windows_shown: Default::default(),
            rename: None,
            draft: settings.clone(),
            settings,
            i18n,
            client,
            live,
            cmd,
            gpws,
            mfd_pages: Default::default(),
            dismissed: HashSet::new(),
            cleared_at_ms: 0,
            ship_actions: None,
            actions_asked: None,
            actions_rx: None,
            toast: None,
            show_settings: false,
            fullscreen: false,
            holds: Default::default(),
        }
    }

    pub fn tr(&self, key: &str) -> String {
        self.i18n.tr(key)
    }

    /// A whole number grouped the way the UI language writes it.
    pub fn num(&self, n: i64) -> String {
        crate::character::group(n, self.i18n.language())
    }

    pub fn writable(&self) -> bool {
        self.live.writable()
    }

    fn reconnect(&mut self, ctx: &egui::Context) {
        self.client = Client::new(&self.settings.url, Some(&self.settings.token));
        let c = ctx.clone();
        self.live = Live::start(&self.client, RESOURCES, STREAM_HZ, move || {
            c.request_repaint()
        });
        self.cmd = Commander::new(self.client.clone(), ctx.clone());
        self.gpws = crate::gpws::Gpws::start(
            &self.client,
            self.settings.terrain_warning,
            self.settings.sound,
            ctx.clone(),
        );
        self.ship_actions = None;
        self.actions_rx = None;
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
        // The ship action catalog, once per connection while the client takes actions; an
        // empty list (before the character spawned) is asked again.
        if let Some(rx) = &self.actions_rx {
            match rx.try_recv() {
                Ok(list) => {
                    self.ship_actions = list;
                    self.actions_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.actions_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.ship_actions.is_none()
            && self.actions_rx.is_none()
            && self.writable()
            && self
                .actions_asked
                .is_none_or(|t| t.elapsed() > Duration::from_secs(10))
        {
            self.actions_asked = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            let (client, ctx) = (self.client.clone(), self.cmd.ctx.clone());
            std::thread::spawn(move || {
                let list = client
                    .actions("vehicle/actions")
                    .ok()
                    .filter(|l| !l.is_empty());
                let _ = tx.send(list);
                ctx.request_repaint();
            });
            self.actions_rx = Some(rx);
        }
    }

    // ---------------------------------------------------------------- top bar

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            self.screen_tabs(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self
                    .square(ui, icon::GEAR_SIX, &self.tr("settings"))
                    .clicked()
                {
                    self.draft = self.settings.clone();
                    self.show_settings = true;
                }
                if self
                    .square(ui, icon::ARROW_SQUARE_OUT, &self.tr("screen-detach"))
                    .clicked()
                    && let Some(si) = self.shown_screen()
                {
                    self.apply_ops(vec![Op::Detach(si, true)]);
                }
                let edit_glyph = if self.editing {
                    icon::CHECK
                } else {
                    icon::PENCIL_SIMPLE
                };
                if self
                    .square(ui, edit_glyph, &self.tr("edit-layout"))
                    .clicked()
                {
                    self.editing = !self.editing;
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

    /// The screen the main window shows: the chosen one, or the first not in its own window.
    pub fn shown_screen(&self) -> Option<usize> {
        let screens = &self.settings.layout.screens;
        if screens.get(self.screen).is_some_and(|s| !s.detached) {
            return Some(self.screen);
        }
        screens.iter().position(|s| !s.detached)
    }

    fn select_screen(&mut self, si: usize) {
        if self.screen != si {
            self.screen = si;
            self.settings.page = self.settings.layout.screens[si].id.clone();
            settings::save(&self.settings);
        }
    }

    /// One tab per screen. A click shows it (or brings its window forward); dropping a dragged
    /// block on a tab moves the block to that screen; right click: window, rename, delete.
    fn screen_tabs(&mut self, ui: &mut egui::Ui) {
        let mut ops = Vec::new();
        let shown = self.shown_screen();
        for si in 0..self.settings.layout.screens.len() {
            let s = &self.settings.layout.screens[si];
            let glyph = match s.id.as_str() {
                "character" => icon::USER,
                "flight" => icon::AIRPLANE_TILT,
                "ship" => icon::ROCKET,
                "mfds" => icon::SQUARE_SPLIT_HORIZONTAL,
                "session" => icon::LIST_BULLETS,
                _ => icon::SQUARES_FOUR,
            };
            let (detached, builtin, sid) = (s.detached, s.is_builtin(), s.id.clone());
            let mut caption = self.screen_name(si);
            if detached {
                caption = format!("{caption}  {}", icon::ARROW_SQUARE_OUT);
            }
            let resp = self.tab(ui, shown == Some(si), glyph, &caption);
            let vid = egui::ViewportId::from_hash_of(("sccopilot-screen", &sid));
            if resp.clicked() {
                if detached {
                    ui.ctx()
                        .send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
                } else {
                    self.select_screen(si);
                }
            }
            if resp.dnd_hover_payload::<Dragged>().is_some() {
                ui.painter().rect_stroke(
                    resp.rect.expand(2.0),
                    4.0,
                    Stroke::new(2.0, GLOW),
                    StrokeKind::Outside,
                );
                if !detached {
                    self.select_screen(si);
                }
            }
            if let Some(d) = resp.dnd_release_payload::<Dragged>() {
                ops.push(Op::Move(d.0.clone(), Target::Screen(si)));
            }
            resp.context_menu(|ui| {
                let (glyph, key) = if detached {
                    (icon::ARROW_SQUARE_IN, "screen-dock")
                } else {
                    (icon::ARROW_SQUARE_OUT, "screen-detach")
                };
                if ui.button(format!("{glyph}  {}", self.tr(key))).clicked() {
                    ops.push(Op::Detach(si, !detached));
                    ui.close();
                }
                ui.separator();
                ui.label(
                    RichText::new(self.tr("screen-rename"))
                        .color(MUTED)
                        .size(11.0),
                );
                // Keyed by the screen id: indices shift when a screen goes away.
                if self.rename.as_ref().is_none_or(|(id, _)| *id != sid) {
                    self.rename = Some((sid.clone(), self.screen_name(si)));
                }
                let mut commit = None;
                if let Some((_, text)) = &mut self.rename {
                    let r = ui.add(sc_ui::text_field(text).desired_width(180.0));
                    if r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = Some(text.clone());
                    }
                }
                if let Some(text) = commit {
                    ops.push(Op::Rename(si, text));
                    // Taken again from the (new) name the next time the menu opens.
                    self.rename = None;
                }
                if !builtin {
                    ui.separator();
                    if ui
                        .button(format!("{}  {}", icon::TRASH, self.tr("screen-delete")))
                        .clicked()
                    {
                        ops.push(Op::RemoveScreen(si));
                        ui.close();
                    }
                }
            });
        }
        // Renaming a built-in screen to its own name keeps it translated.
        for op in &mut ops {
            if let Op::Rename(si, name) = op
                && let Some(k) = self
                    .settings
                    .layout
                    .screens
                    .get(*si)
                    .and_then(|s| s.builtin_key())
                && *name == self.tr(k)
            {
                name.clear();
            }
        }
        if !ops.is_empty() {
            self.apply_ops(ops);
        }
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
                let label = self.i18n.tr("set-sound");
                ui.add(sc_ui::switch(&mut self.draft.sound, label))
                    .on_hover_text(self.i18n.tr("set-sound-hint"));
                let label = self.i18n.tr("set-terrain-warning");
                ui.add(sc_ui::switch(&mut self.draft.terrain_warning, label))
                    .on_hover_text(self.i18n.tr("set-terrain-warning-hint"));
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
            self.draft.layout = self.settings.layout.clone();
            self.draft.page = self.settings.page.clone();
            self.settings = self.draft.clone();
            settings::save(&self.settings);
            self.gpws.enabled.store(
                self.settings.terrain_warning,
                std::sync::atomic::Ordering::Relaxed,
            );
            self.gpws
                .sound
                .store(self.settings.sound, std::sync::atomic::Ordering::Relaxed);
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

    /// Shown when every screen is in its own window.
    fn all_detached(&mut self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.3);
            ui.label(RichText::new(icon::BROWSERS).size(56.0).color(MUTED));
            ui.add_space(8.0);
            ui.label(
                RichText::new(self.tr("screens-all-detached"))
                    .size(20.0)
                    .color(TEXT),
            );
            ui.add_space(12.0);
            if ui
                .button(format!(
                    "{}  {}",
                    icon::ARROW_SQUARE_IN,
                    self.tr("screens-dock-all")
                ))
                .clicked()
            {
                for si in 0..self.settings.layout.screens.len() {
                    ops.push(Op::Detach(si, false));
                }
            }
        });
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
        // Animations (ECG, scan line, flashing lamps, the flight display easing between frames)
        // at the screen's rate, about 60 per second; nothing is drawn while minimized.
        ctx.request_repaint_after(Duration::from_millis(16));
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
        let mut ops = Vec::new();
        if self.editing {
            let tray = egui::Frame::new()
                .fill(sc_ui::BG)
                .inner_margin(egui::Margin::symmetric(10, 6));
            egui::Panel::bottom("tray")
                .frame(tray)
                .show(root, |ui| self.tray(ui, &mut ops));
        }
        let page = egui::Frame::new().fill(sc_ui::BG).inner_margin(10);
        let offline = !self.live.connected && self.live.values.is_empty();
        egui::CentralPanel::default().frame(page).show(root, |ui| {
            if offline {
                self.no_scmon(ui);
                return;
            }
            match self.shown_screen() {
                Some(si) => self.screen_ui(ui, si, &mut ops),
                None => self.all_detached(ui, &mut ops),
            }
        });
        self.apply_ops(ops);
        if !offline {
            self.detached_windows(&ctx);
            self.floating_windows(&ctx);
            let shown = std::mem::take(&mut self.windows_shown);
            self.borderless.retain(|t, _| shown.contains(t));
        }
        self.settings_window(&ctx);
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
