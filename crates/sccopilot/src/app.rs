//! The dashboard window: top bar (the screens that are tabs, client channel, link status, clock,
//! full screen, editor, all screens, settings) and the chosen tab, all fed by one SSE stream from
//! ScMon. What is on a screen is in boards.rs, its own window in screens.rs, the editor in
//! editor.rs.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, pos2, vec2};
use gob_i18n::I18n;
use sc_ui::{Skinned as _, col, icon};
use scmon_client::{Client, Live};
use scmon_model::*;
use serde_json::Value;

use crate::settings::{self, Settings};

/// How often ScCoPilot tries again to take its own token while ScMon cannot give one yet.
const OWN_RETRY: Duration = Duration::from_secs(30);
/// The least time between two own tokens taken.
const OWN_AGAIN: Duration = Duration::from_secs(5);
/// Its own token is renewed this long before it expires (seconds).
const RENEW_BEFORE: i64 = 7 * 86_400;

/// The game's own frame rate (20 Hz): the flight display eases between frames.
const STREAM_HZ: f32 = 20.0;

/// Every resource the pages read.
const RESOURCES: &[&str] = &[
    "system/status",
    "system/client",
    "system/screens",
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
    /// The primary flight display (the drive display in a ground vehicle).
    Navigation,
    /// The ship: its top view in the shield, armour and hull rings, its systems.
    Status,
    Weapons,
    /// The ship's card: three views with the dimensions, role, size and crew.
    Ship,
    /// The body: health, pulse, air and the like.
    Biometrics,
    /// The character and the tracked contract.
    Player,
    /// The server the player is on, with the statistics of the visit.
    Server,
}

impl MfdPage {
    /// All of them, as in a seat.
    pub const ALL: [MfdPage; 7] = [
        MfdPage::Navigation,
        MfdPage::Status,
        MfdPage::Weapons,
        MfdPage::Ship,
        MfdPage::Biometrics,
        MfdPage::Player,
        MfdPage::Server,
    ];
    /// Those there are on foot or in EVA.
    pub const ON_FOOT: [MfdPage; 3] = [MfdPage::Biometrics, MfdPage::Player, MfdPage::Server];

    /// The page's name, under the display.
    pub fn label(self) -> &'static str {
        match self {
            MfdPage::Navigation => "NAVIGATION",
            MfdPage::Status => "STATUS",
            MfdPage::Weapons => "WEAPONS",
            MfdPage::Ship => "SHIP",
            MfdPage::Biometrics => "BIOMETRICS",
            MfdPage::Player => "PLAYER",
            MfdPage::Server => "SERVER",
        }
    }

    /// The page shown on foot or in EVA for one chosen in the seat: the vehicle's give way to the
    /// player's.
    pub fn on_foot(self) -> Self {
        match self {
            MfdPage::Navigation | MfdPage::Weapons | MfdPage::Biometrics => MfdPage::Biometrics,
            MfdPage::Status | MfdPage::Ship | MfdPage::Player => MfdPage::Player,
            MfdPage::Server => MfdPage::Server,
        }
    }

    /// The page `by` further among `pages`, round.
    pub fn turned(self, pages: &[MfdPage], by: isize) -> Self {
        let at = pages.iter().position(|p| *p == self).unwrap_or(0) as isize;
        pages[(at + by).rem_euclid(pages.len() as isize) as usize]
    }
}

/// Sends changes to ScMon off the UI thread and collects the answers.
pub struct Commander {
    client: Client,
    tx: Sender<(String, Result<CommandResult, scmon_client::Error>)>,
    rx: Receiver<(String, Result<CommandResult, scmon_client::Error>)>,
    pub ctx: egui::Context,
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
    pub presence: crate::presence::Presence,
    pub devices: crate::devices::Devices,
    pub i18n: I18n,
    pub client: Client,
    pub live: Live,
    pub cmd: Commander,
    /// Ground proximity warnings (own thread and stream).
    pub messages: crate::messages::Messages,
    /// Told that this ScMon sends no messages.
    old_told: bool,
    /// The player's screens, as ScMon keeps them.
    pub boards: crate::boards::Boards,
    /// The editor is open.
    pub editing: bool,
    /// What it works on, or did last: the screen's key and the layer.
    pub edit_at: (String, usize),
    pub dialog: Option<crate::editor::Dialog>,
    /// Going once everything is saved.
    pub leave: Option<crate::editor::Leave>,
    /// A panel with what is on it, to be put on another layer.
    pub clip: Option<Vec<crate::canvas::Element>>,
    /// When the screens of before were last offered to ScMon in vain.
    pub(crate) import_at: Option<Instant>,
    /// On a phone: the layer ScMon's states were for, and the one chosen instead.
    pub(crate) picked: Option<(usize, usize)>,
    /// On a phone or tablet: since when there is no screen, though ScMon is there.
    pub(crate) no_screen: Option<Instant>,
    /// The windows of the screens.
    pub(crate) windows: crate::screens::Windows,
    /// The screen (its key) whose window is held by hand (dragged or resized), and where it was then.
    pub by_hand: Option<(String, Option<[f32; 4]>)>,
    /// The canvas editor ([crate::canvasview]).
    pub editor: crate::canvasview::Editor,
    /// Own windows by title: whether they are drawn borderless now (pinned ones are).
    pub borderless: std::collections::HashMap<String, bool>,
    /// Own windows by title: whether they leave the keyboard to the game, and when they were
    /// last told.
    pub passive: std::collections::HashMap<String, (bool, Instant)>,
    /// The own windows drawn this frame (a closed one forgets its border state).
    pub windows_shown: std::collections::HashSet<String>,
    /// The page each MFD shows, by its name ([crate::canvasview]).
    pub mfd_pages: std::collections::HashMap<&'static str, MfdPage>,
    /// On foot or in EVA ([CoPilot::follow_seat]).
    pub left_seat: bool,
    pub fade: crate::fade::Fade,
    /// The screens (keys) whose own windows are full screen, also when they open again.
    pub full_windows: std::collections::HashSet<String>,
    /// What Windows was last told of keeping the screens on.
    screen_kept: Option<(bool, Instant)>,
    /// Those turned to on foot: back in the seat the MFD has its page of before.
    pub foot_pages: std::collections::HashMap<&'static str, MfdPage>,
    /// The last two minutes of the changing values (TELEMETRY), and the one shown large.
    pub history: crate::telemetry::History,
    pub chart: usize,
    /// The shards the player was on (TELEMETRY).
    pub shards: crate::shards::Shards,
    /// What can be undone in the layout.
    pub changes: crate::undo::Changes,
    /// The game runs in a channel ScMon does not follow: told to the user.
    told_channel: Option<String>,
    /// What the computer with the game uses.
    pub pc: crate::usage::PcUsage,
    pub ships: crate::ships::Ships,
    /// Journal entries closed by the user: (seq, time), as seq starts over with ScMon.
    pub dismissed: HashSet<(u64, i64)>,
    /// "Clear": events up to this time are hidden.
    pub cleared_at_ms: i64,
    /// The game's action catalog (5.x): what the buttons may send.
    pub game_actions: Option<Vec<GameAction>>,
    /// The dangerous button tapped once, and when: the second tap sends it.
    pub(crate) armed: Option<(&'static str, Instant)>,
    actions_asked: Option<Instant>,
    /// The catalog request in flight (it may take seconds: never on the UI thread).
    actions_rx: Option<Receiver<Option<Vec<GameAction>>>>,
    pub toast: Option<(String, Color32, Instant)>,
    /// The access request to ScMon in flight (the player approves it in ScMon's window).
    pub(crate) auth: Option<Receiver<Result<scmon_client::Granted, scmon_client::Error>>>,
    auth_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Access was asked for by itself once this run (again only by the button).
    auth_asked: bool,
    /// ScCoPilot's own token being taken from the ScMon of its folder (no player involved).
    own: Option<Receiver<Result<String, scmon_client::Error>>>,
    /// When it was last tried.
    own_at: Option<Instant>,
    /// That ScMon gives no own token (older ScMon, turned off or revoked, another folder).
    own_off: bool,
    /// ScMon refused a command (401, or a scope missing).
    pub refused: bool,
    /// The search for ScMon on the local network (phones and tablets).
    pub finder: crate::connect::Finder,
    pub show_settings: bool,
    pub(crate) draft: Settings,
    fullscreen: bool,
    skin: crate::skin::Switcher,
    /// Renders every skin to files (`SCCOPILOT_PREVIEW=folder`).
    #[cfg(debug_assertions)]
    preview: Option<crate::preview::Preview>,
    /// Takes the website's pictures (tools/promo/shots.ps1).
    #[cfg(debug_assertions)]
    shots: Option<crate::shots::Shots>,
    /// Records the MFD panel for the promo picture (tools/promo).
    #[cfg(debug_assertions)]
    film: Option<crate::film::Film>,
}

/// The height of every control in the top bar.
pub(crate) const BAR_H: f32 = 36.0;

/// A framed box of the top bar, `width` wide, for its caller to draw in.
pub(crate) fn bar_box(ui: &mut egui::Ui, width: f32) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(width, BAR_H), Sense::hover());
    let p = ui.painter();
    p.skin_fill(rect, 3.0, col::panel());
    p.skin_frame(rect, 3.0, Stroke::new(1.0, col::line()), StrokeKind::Inside);
    rect
}

/// The id and name ScCoPilot asks ScMon for access with: a phone or tablet under its own, so
/// the player tells the devices apart and one's request does not replace another's. `own`: this
/// device's random id, for two of the same model.
fn program(device: Option<String>, own: &str) -> (String, String) {
    let Some(device) = device else {
        return (COPILOT.into(), "SC Co-Pilot".into());
    };
    let id: String = device
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    (
        format!("{COPILOT}-{id}-{own}"),
        format!("SC Co-Pilot · {device} ({own})"),
    )
}

fn client_of(s: &Settings) -> Client {
    Client::new(&s.url, Some(&s.token), Some(&s.identity_key))
}

impl CoPilot {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: Settings) -> Self {
        sc_ui::install(&cc.egui_ctx);
        if !crate::MOBILE {
            cc.egui_ctx.set_zoom_factor(settings.zoom.clamp(0.6, 2.0));
        }
        let mut i18n = I18n::new(crate::LANGUAGES, None);
        let lang = if settings.language.is_empty() {
            crate::platform::system_language().to_string()
        } else {
            settings.language.clone()
        };
        i18n.set_language(&lang);
        let mut settings = settings;
        if crate::MOBILE {
            settings.drop_unprovable();
        }
        let client = client_of(&settings);
        let ctx = cc.egui_ctx.clone();
        let live = Live::start(&client, RESOURCES, STREAM_HZ, move || ctx.request_repaint());
        let cmd = Commander::new(client.clone(), cc.egui_ctx.clone());
        let messages =
            crate::messages::Messages::start(&client, &settings.url, cc.egui_ctx.clone());
        Self {
            boards: Default::default(),
            editing: false,
            edit_at: Default::default(),
            dialog: None,
            leave: None,
            clip: None,
            import_at: None,
            picked: None,
            no_screen: None,
            windows: Default::default(),
            by_hand: None,
            editor: Default::default(),
            borderless: Default::default(),
            passive: Default::default(),
            windows_shown: Default::default(),
            draft: settings.clone(),
            settings,
            presence: Default::default(),
            devices: Default::default(),
            i18n,
            client,
            live,
            cmd,
            messages,
            mfd_pages: Default::default(),
            left_seat: false,
            fade: Default::default(),
            full_windows: Default::default(),
            screen_kept: None,
            foot_pages: Default::default(),
            history: Default::default(),
            chart: 0,
            shards: Default::default(),
            changes: Default::default(),
            told_channel: None,
            pc: Default::default(),
            ships: Default::default(),
            dismissed: HashSet::new(),
            cleared_at_ms: 0,
            game_actions: None,
            armed: None,
            actions_asked: None,
            actions_rx: None,
            old_told: false,
            toast: None,
            auth: None,
            auth_cancel: Default::default(),
            auth_asked: false,
            own: None,
            own_at: None,
            own_off: false,
            refused: false,
            finder: Default::default(),
            show_settings: false,
            fullscreen: false,
            skin: Default::default(),
            #[cfg(debug_assertions)]
            preview: crate::preview::Preview::from_env(),
            #[cfg(debug_assertions)]
            shots: crate::shots::Shots::from_env(),
            #[cfg(debug_assertions)]
            film: crate::film::Film::from_env(),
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
        self.client = client_of(&self.settings);
        let c = ctx.clone();
        self.live = Live::start(&self.client, RESOURCES, STREAM_HZ, move || {
            c.request_repaint()
        });
        self.cmd = Commander::new(self.client.clone(), ctx.clone());
        self.messages =
            crate::messages::Messages::start(&self.client, &self.settings.url, ctx.clone());
        self.old_told = false;
        self.game_actions = None;
        self.actions_rx = None;
        self.shards = Default::default();
        self.pc = Default::default();
        self.ships = Default::default();
    }

    /// Saves the settings after another ScMon was chosen and connects to it.
    pub fn settings_replaced(&mut self, ctx: &egui::Context) {
        self.draft = self.settings.clone();
        settings::save(&self.settings);
        self.drop_requests();
        self.reconnect(ctx);
    }

    /// Another ScMon: the last one's answer to a request for a token is not for it, nor what it
    /// said of the player.
    fn drop_requests(&mut self) {
        self.left_seat = false;
        self.boards = Default::default();
        self.changes = Default::default();
        (self.editing, self.dialog, self.leave) = (false, None, None);
        self.foot_pages.clear();
        self.auth_cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.auth = None;
        self.auth_asked = false;
        self.own = None;
        self.own_at = None;
        self.own_off = false;
        self.refused = false;
    }

    /// The random id by which ScMon tells this phone or tablet from others.
    pub(crate) fn name_device(&mut self) {
        if self.settings.device_id.is_empty() {
            self.settings.device_id = scmon_client::random_id();
            self.draft.device_id = self.settings.device_id.clone();
            settings::save(&self.settings);
        }
    }

    /// Asks ScMon for an access token: ScMon shows the request in its window.
    fn ask_access(&mut self) {
        if self.auth.is_some() {
            return;
        }
        self.auth_asked = true;
        self.auth_cancel = Default::default();
        if crate::MOBILE {
            self.name_device();
        }
        let own = self.settings.device_id.clone();
        // EJECT, SELF DESTRUCT and EMERGENCY EXIT: only who put them on a screen asks for them. The
        // player sees this right in ScMon's request.
        let emergency = self.has_emergency();
        let (tx, rx) = mpsc::channel();
        let (base, cancel, ctx) = (
            self.settings.url.clone(),
            self.auth_cancel.clone(),
            self.cmd.ctx.clone(),
        );
        std::thread::spawn(move || {
            // Everything the panels read and the buttons send, and the channel switch.
            let mut scopes = copilot_scopes();
            if emergency {
                scopes.push(EMERGENCY);
            }
            let (id, name) = program(crate::platform::device(), &own);
            let r = scmon_client::authorize(&base, &id, &name, &scopes, &cancel);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.auth = Some(rx);
    }

    /// An emergency action is on one of the screens.
    fn has_emergency(&self) -> bool {
        let layers = self.boards.list.iter().flat_map(|b| &b.body.layers);
        layers
            .flat_map(|l| &l.canvas.elements)
            .any(|e| crate::canvas::is_emergency(&e.kind))
    }

    /// Whether ScMon takes the emergency actions from here, as far as the token says: the one
    /// ScCoPilot gets by itself has no right to them.
    pub(crate) fn may_emergency(&self) -> bool {
        scmon_client::token_scopes(&self.settings.token)
            .is_none_or(|l| l.iter().any(|s| s == EMERGENCY))
    }

    /// The token has more rights than ScCoPilot's own: the player gave it.
    fn given(&self) -> bool {
        scmon_client::token_scopes(&self.settings.token)
            .is_some_and(|l| l.iter().any(|s| s == EMERGENCY))
    }

    /// Whether ScMon's refusal calls for another token; `out`: it does not take this one at all. A
    /// right the player left out of a token they gave is no reason: ScCoPilot's own would have it,
    /// and not the emergency actions.
    pub(crate) fn needs_token(&self, out: bool) -> bool {
        out || !(self.given() && self.own_possible())
    }

    /// Asks the player for that right, in ScMon's window.
    pub(crate) fn ask_emergency(&mut self) {
        self.ask_access();
        self.toast = Some((self.tr("access-emergency"), col::warn(), Instant::now()));
    }

    /// Whether ScCoPilot may take its own token: from a ScMon on this computer that gives one.
    fn own_possible(&self) -> bool {
        !self.own_off && scmon_client::is_local(&self.settings.url)
    }

    /// Keeps ScCoPilot's own token: takes one on the first start (also on an install from
    /// before tokens), renews it a week before it expires and when ScMon refuses it. The ScMon
    /// of its folder gives it without asking the player.
    fn poll_own(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.own {
            match rx.try_recv() {
                Ok(Ok(token)) => {
                    self.own = None;
                    self.refused = false;
                    // A refusal of this token is answered within seconds, not after the
                    // pause between failed tries.
                    self.own_at = Instant::now().checked_sub(OWN_RETRY - OWN_AGAIN);
                    if token != self.settings.token {
                        // On this computer: no proof needed.
                        self.keep_token(token, String::new());
                        settings::save(&self.settings);
                        self.reconnect(ctx);
                    }
                }
                Ok(Err(scmon_client::Error::Api { status, error }))
                    if status == 404
                        || matches!(
                            error.error.as_str(),
                            "unauthorized_client" | "access_denied" | "unsupported_grant_type"
                        ) =>
                {
                    self.own = None;
                    self.own_off = true;
                }
                // ScMon not running, or no passphrase yet: again later.
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => self.own = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            return;
        }
        if !self.own_possible() || self.own_at.is_some_and(|t| t.elapsed() < OWN_RETRY) {
            return;
        }
        let token = &self.settings.token;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        // One with more rights, given by the player, is used to its end: its own has fewer.
        let before = if self.given() { 0 } else { RENEW_BEFORE };
        let wanted = token.is_empty()
            || scmon_client::token_expiry(token).is_some_and(|e| e - now < before)
            || self.live.denied == Some(401)
            || self.refused;
        if !wanted {
            return;
        }
        self.own_at = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        let (base, ctx) = (self.settings.url.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(scmon_client::companion_token(&base));
            ctx.request_repaint();
        });
        self.own = Some(rx);
    }

    fn keep_token(&mut self, token: String, identity_key: String) {
        for s in [&mut self.settings, &mut self.draft] {
            s.token = token.clone();
            s.identity_key = identity_key.clone();
        }
    }

    /// The access request's answer: the token is kept and used from now on.
    fn poll_access(&mut self, ctx: &egui::Context) {
        self.poll_own(ctx);
        if self.messages.too_old() && !self.old_told {
            self.old_told = true;
            let text = self.tr("messages-old-scmon");
            self.toast = Some((text, col::warn(), Instant::now()));
        }
        let Some(rx) = &self.auth else {
            // Refused by ScMon and no own token to be had: ask the player once by itself.
            let refused = self.live.denied.is_some() || self.refused;
            if refused && !self.auth_asked && !self.own_possible() && self.own.is_none() {
                self.ask_access();
            }
            return;
        };
        match rx.try_recv() {
            Ok(Ok(g)) if crate::MOBILE && g.identity_key.is_none() => {
                self.auth = None;
                self.toast = Some((self.tr("access-old-scmon"), col::bad(), Instant::now()));
            }
            Ok(Ok(g)) => {
                self.auth = None;
                self.refused = false;
                self.keep_token(g.token, g.identity_key.unwrap_or_default());
                settings::save(&self.settings);
                self.reconnect(ctx);
                self.toast = Some((self.tr("access-granted"), col::ok(), Instant::now()));
            }
            Ok(Err(e)) => {
                self.auth = None;
                let text = format!("{}: {e}", self.tr("access-refused"));
                self.toast = Some((text, col::bad(), Instant::now()));
            }
            Err(mpsc::TryRecvError::Disconnected) => self.auth = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll(&mut self) {
        self.live.drain();
        let client = self.live.data::<ClientInfo>("system/client");
        let other = client.and_then(|c| c.other_channel);
        if other != self.told_channel {
            if let Some(c) = &other {
                let text = self
                    .i18n
                    .trf("channel-other", &[("channel", c.clone().into())]);
                self.toast = Some((text, col::warn(), Instant::now()));
            }
            self.told_channel = other;
        }
        while let Ok((label, r)) = self.cmd.rx.try_recv() {
            let (text, color) = match r {
                Ok(res) if res.sent.is_empty() => (
                    format!("{label}: {}", self.tr("toast-already")),
                    col::muted(),
                ),
                Ok(res) if res.ok => (format!("{label}: OK"), col::ok()),
                Ok(res) => {
                    let s = res
                        .sent
                        .iter()
                        .map(|o| format!("{} {:?}", o.action, o.status))
                        .collect::<Vec<_>>()
                        .join(", ");
                    (format!("{label}: {s}"), sc_ui::col::warn())
                }
                Err(scmon_client::Error::Api { status, error })
                    if status == 401 || error.error == "insufficient_scope" =>
                {
                    self.refused = self.needs_token(status == 401);
                    (
                        format!("{label}: {}", self.tr("toast-no-access")),
                        sc_ui::col::warn(),
                    )
                }
                Err(scmon_client::Error::Api { error, .. })
                    if error.error == "actions_unsupported" =>
                {
                    (
                        format!("{label}: {}", self.tr("toast-readonly")),
                        sc_ui::col::warn(),
                    )
                }
                Err(scmon_client::Error::Unproven) => (
                    format!("{label}: {}", self.tr("connect-unproven")),
                    col::bad(),
                ),
                Err(e) => (format!("{label}: {e}"), col::bad()),
            };
            self.toast = Some((text, color, Instant::now()));
        }
        // The action catalog, once per connection while the client takes actions; an
        // empty list (before the character spawned) is asked again.
        if let Some(rx) = &self.actions_rx {
            match rx.try_recv() {
                Ok(list) => {
                    self.game_actions = list;
                    self.actions_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.actions_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.game_actions.is_none()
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
                let list = client.actions("actions").ok().filter(|l| !l.is_empty());
                let _ = tx.send(list);
                ctx.request_repaint();
            });
            self.actions_rx = Some(rx);
        }
    }

    // ---------------------------------------------------------------- top bar

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        // Exactly as high as its controls, which all are BAR_H: one straight row.
        let size = vec2(ui.available_width(), BAR_H);
        let row = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, row, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            self.screen_tabs(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self
                    .square(ui, icon::GEAR_SIX, &self.tr("settings"))
                    .clicked()
                {
                    self.open_settings();
                }
                self.screens_menu(ui);
                let edit_glyph = if self.editing {
                    icon::CHECK
                } else {
                    icon::PENCIL_SIMPLE
                };
                if self
                    .square(ui, edit_glyph, &self.tr("edit-layout"))
                    .clicked()
                {
                    self.toggle_editing();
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
                let g = ui.painter().layout_no_wrap(
                    format!("{h:02}:{m:02}"),
                    FontId::proportional(18.0),
                    col::text(),
                );
                let rect = bar_box(ui, g.size().x + 24.0);
                ui.painter()
                    .galley(rect.center() - g.size() / 2.0, g, col::text());
                self.link_pill(ui);
                self.channel_switch(ui, 148.0);
            });
        });
    }

    /// The tab the main window shows: the one last chosen, else the first; a phone's one screen.
    pub fn shown_tab(&self) -> Option<usize> {
        let tabs = self.tabs();
        let page = &self.settings.page;
        let chosen = tabs.iter().copied().find(|b| {
            let b = &self.boards.list[*b];
            b.key == *page || b.file == *page
        });
        chosen.or(tabs.first().copied())
    }

    /// The screens that are tabs of the main window now.
    fn tabs(&self) -> Vec<usize> {
        let all = 0..self.boards.list.len();
        let tab = |b: &usize| {
            let own = self.boards.list[*b].body.source == ScreenSource::Tab;
            (own || crate::MOBILE) && self.boards.open(*b)
        };
        all.filter(tab).collect()
    }

    fn select_tab(&mut self, b: usize) {
        let page = self.boards.list[b].file.clone();
        if self.settings.page != page {
            self.settings.page = page;
            settings::save(&self.settings);
        }
    }

    /// The button with all the screens: each opened and closed by its switch.
    fn screens_menu(&mut self, ui: &mut egui::Ui) {
        // Elsewhere than on ScMon's computer there are only the tabs.
        if !self.boards.here {
            return;
        }
        let resp = self.square(ui, icon::STACK, &self.tr("screens"));
        let menu =
            egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        menu.show(|ui| {
            ui.set_min_width(260.0);
            ui.label(
                RichText::new(self.tr("screens-open"))
                    .color(col::muted())
                    .size(11.0),
            );
            for b in 0..self.boards.list.len() {
                let board = &self.boards.list[b];
                let file = board.file.clone();
                let source = board.body.source;
                if file.is_empty() || source == ScreenSource::Application {
                    continue;
                }
                let text = format!("{}  {}", Self::source_glyph(source), board.body.name);
                let tip = self.place_of(source, board.body.monitor);
                let missing = self.display_missing(b);
                let mut on = self.boards.open(b) && !missing;
                let r = ui.add_enabled(!missing, sc_ui::switch(&mut on, text));
                if r.on_hover_text(tip).changed() {
                    self.open_board(b, on);
                    if on && source == ScreenSource::Tab {
                        self.select_tab(b);
                    }
                }
                if missing {
                    let text = RichText::new(self.tr("screen-no-display"));
                    ui.label(text.color(col::warn()).size(11.0));
                }
                self.reset_button(ui, &file);
            }
            if self.may_hide() {
                ui.separator();
                if ui
                    .button(format!("{}  {}", icon::POWER, self.tr("quit")))
                    .clicked()
                {
                    self.presence.quit = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
    }

    /// Tells the system once a second whether the screens stay on.
    fn keep_screen(&mut self) {
        let on = self.settings.keep_screen_on;
        let told = self.screen_kept;
        if told.is_some_and(|(o, at)| o == on && (!on || at.elapsed().as_secs() < 1)) {
            return;
        }
        // Nothing to take back at the start.
        if on || told.is_some() {
            crate::platform::keep_screen_on(on, told.map(|t| t.0) != Some(on));
        }
        self.screen_kept = Some((on, Instant::now()));
    }

    pub(crate) fn open_settings(&mut self) {
        self.draft = self.settings.clone();
        self.show_settings = true;
    }

    /// A click shows the tab, in the editor it edits it.
    fn screen_tabs(&mut self, ui: &mut egui::Ui) {
        let edited = self.edited_at().map(|at| at.b);
        let now = if self.editing {
            edited
        } else {
            self.shown_tab()
        };
        for b in self.tabs() {
            let name = self.boards.list[b].body.name.clone();
            let resp = self.tab(ui, now == Some(b), &name);
            if resp.clicked() && now != Some(b) {
                if self.editing {
                    self.edit(self.boards.shown(b));
                } else {
                    self.select_tab(b);
                }
            }
            if !self.boards.here {
                continue;
            }
            resp.context_menu(|ui| {
                let text = format!("{}  {}", icon::X, self.tr("screen-close"));
                if ui.button(text).clicked() {
                    self.open_board(b, false);
                    ui.close();
                }
            });
        }
    }

    fn tab(&self, ui: &mut egui::Ui, selected: bool, caption: &str) -> egui::Response {
        let text = caption.to_uppercase();
        let galley =
            ui.painter()
                .layout_no_wrap(text.clone(), FontId::proportional(12.5), col::text());
        let size = vec2(galley.size().x + 28.0, BAR_H);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        let fill = if selected {
            col::selected()
        } else {
            col::panel()
        };
        p.skin_fill(rect, 3.0, fill);
        let stroke = if selected {
            Stroke::new(1.5, col::accent())
        } else if resp.hovered() {
            Stroke::new(1.0, col::accent())
        } else {
            Stroke::new(1.0, col::line())
        };
        p.skin_frame(rect, 3.0, stroke, StrokeKind::Inside);
        // The selected one's glow stays inside: outside it looked taller than the rest.
        if selected {
            p.skin_frame(
                rect.shrink(1.5),
                2.0,
                Stroke::new(2.0, col::glow().gamma_multiply(0.15)),
                StrokeKind::Inside,
            );
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.5),
            if selected { col::text() } else { col::muted() },
        );
        resp
    }

    pub(crate) fn square(&self, ui: &mut egui::Ui, glyph: &str, tip: &str) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(BAR_H, BAR_H), Sense::click());
        let p = ui.painter();
        p.skin_fill(rect, 3.0, col::panel());
        p.skin_frame(
            rect,
            3.0,
            Stroke::new(
                1.0,
                if resp.hovered() {
                    col::accent()
                } else {
                    col::line()
                },
            ),
            StrokeKind::Inside,
        );
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            glyph,
            FontId::proportional(16.0),
            col::text(),
        );
        resp.on_hover_text(tip)
    }

    /// The link's color and the i18n key of its name.
    pub(crate) fn link_state(&self) -> (Color32, &'static str) {
        let status = self.live.data::<SystemStatus>("system/status");
        match (&status, self.live.connected) {
            (_, false) => (col::bad(), "link-no-scmon"),
            (Some(s), true) => match s.status {
                LinkStatus::Gray => (col::gray(), "link-gray"),
                LinkStatus::Blue => (col::glow(), "link-blue"),
                LinkStatus::Green => (col::ok(), "link-green"),
                LinkStatus::Red => (col::bad(), "link-red"),
            },
            (None, true) => (col::gray(), "link-gray"),
        }
    }

    fn link_pill(&self, ui: &mut egui::Ui) {
        let (color, key) = self.link_state();
        let g = ui.painter().layout_no_wrap(
            self.tr(key).to_uppercase(),
            FontId::proportional(12.0),
            col::text(),
        );
        let rect = bar_box(ui, g.size().x + 40.0);
        let p = ui.painter();
        let at = pos2(rect.left() + 12.0, rect.center().y - g.size().y / 2.0);
        p.galley(at, g, col::text());
        let dot = pos2(rect.right() - 17.0, rect.center().y);
        p.circle_filled(dot, 4.5, color);
        p.circle_filled(dot, 8.0, color.gamma_multiply(0.2));
    }

    /// LIVE, PTU or AUTO, `width` wide.
    pub(crate) fn channel_switch(&mut self, ui: &mut egui::Ui, width: f32) {
        let client = self.live.data::<ClientInfo>("system/client");
        let running = client.as_ref().and_then(|c| c.channel.clone());
        let chosen = client.as_ref().and_then(|c| c.follows.clone());
        let other = client.as_ref().and_then(|c| c.other_channel.clone());
        let bar = bar_box(ui, width).shrink(2.0);
        let segment = bar.width() / 3.0;
        let all = [
            ("LIVE", "live", ChannelChoice::Live),
            ("PTU", "ptu", ChannelChoice::Ptu),
            ("AUTO", "auto", ChannelChoice::Auto),
        ];
        for (i, (label, choice, which)) in all.into_iter().enumerate() {
            let active = match (&chosen, running.as_deref()) {
                (Some(c), _) => *c == which,
                // An older ScMon only says what runs.
                (None, Some(ch)) if choice != "auto" => ch.eq_ignore_ascii_case(label),
                (None, None) => choice == "auto",
                _ => false,
            };
            // The game runs there, and ScMon does not follow it.
            let missed = other
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(label));
            let rect = egui::Rect::from_min_size(
                bar.min + vec2(i as f32 * segment, 0.0),
                vec2(segment, bar.height()),
            );
            let resp = ui.interact(rect, egui::Id::unique(("channel", choice)), Sense::click());
            let p = ui.painter();
            if active {
                p.skin_fill(rect, 2.0, col::selected());
                let y = rect.bottom() - 1.0;
                p.line_segment(
                    [pos2(rect.left() + 8.0, y), pos2(rect.right() - 8.0, y)],
                    Stroke::new(2.0, col::accent()),
                );
            }
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                if missed {
                    col::warn()
                } else if active {
                    col::text()
                } else {
                    col::muted()
                },
            );
            let tip = match &other {
                Some(c) => self
                    .i18n
                    .trf("channel-other", &[("channel", c.clone().into())]),
                None => self.i18n.tr("channel-tip"),
            };
            if resp.on_hover_text(tip).clicked() {
                let body = serde_json::json!({ "game": { "channel": choice } });
                let client = self.client.clone();
                std::thread::spawn(move || {
                    let _ = client.put_config(&body);
                });
            }
        }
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
                // A high zoom leaves little height: the rows scroll, Save is always in reach.
                let room = (ui.ctx().content_rect().height() - 170.0).max(80.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .show(ui, |ui| {
                        egui::Grid::new("set")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                // A phone chooses from the network (connect.rs) and asks by itself.
                                if crate::MOBILE {
                                    ui.label(self.i18n.tr("set-url"));
                                    let text = format!(
                                        "{}  {}",
                                        icon::DESKTOP,
                                        self.i18n.tr("connect-other")
                                    );
                                    if ui.button(text).clicked() {
                                        self.finder.open = true;
                                        self.show_settings = false;
                                    }
                                    ui.end_row();
                                } else {
                                    ui.label(self.i18n.tr("set-url"));
                                    ui.add(
                                        sc_ui::text_field(&mut self.draft.url).desired_width(260.0),
                                    );
                                    ui.end_row();
                                    ui.label(self.i18n.tr("set-token"));
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            sc_ui::text_field(&mut self.draft.token)
                                                .desired_width(230.0)
                                                .password(true),
                                        );
                                        let tip = self.i18n.tr("access-ask");
                                        if sc_ui::icon_button(
                                            ui,
                                            self.auth.is_none(),
                                            icon::KEY,
                                            &tip,
                                        )
                                        .clicked()
                                        {
                                            self.ask_access();
                                        }
                                    });
                                    ui.end_row();
                                }
                                ui.label(self.i18n.tr("set-language"));
                                let mut options =
                                    vec![(String::new(), self.i18n.tr("language-system"))];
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
                                            ui.selectable_value(
                                                &mut self.draft.language,
                                                code,
                                                name,
                                            );
                                        }
                                    });
                                ui.end_row();
                                ui.label(self.i18n.tr("set-skin"));
                                sc_ui::switcher::choice(
                                    ui,
                                    &mut self.draft.skin,
                                    &self.i18n.tr("skin-auto"),
                                    &self.i18n.tr("skin-default"),
                                )
                                .on_hover_text(self.i18n.tr("set-skin-hint"));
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
                        // Android: always the whole screen.
                        if !crate::MOBILE {
                            let label = self.i18n.tr("set-on-top");
                            ui.add(sc_ui::switch(&mut self.draft.always_on_top, label));
                        }
                        if crate::platform::HIDES_MAIN {
                            let label = self.i18n.tr("set-without-main");
                            ui.add(sc_ui::switch(&mut self.draft.without_main, label))
                                .on_hover_text(self.i18n.tr("set-without-main-hint"));
                        }
                        if crate::platform::KEEPS_SCREEN_ON {
                            let label = self.i18n.tr("set-keep-screen");
                            ui.add(sc_ui::switch(&mut self.draft.keep_screen_on, label))
                                .on_hover_text(self.i18n.tr("set-keep-screen-hint"));
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .button(format!("{}  {}", icon::HEART, self.i18n.tr("support")))
                                .clicked()
                            {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(crate::DONATE_URL));
                            }
                            ui.label(
                                RichText::new(format!("{} {}", crate::APP_NAME, crate::VERSION))
                                    .small()
                                    .color(col::muted()),
                            );
                        });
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
        // Another ScMon has other screens.
        if save
            && self.draft.url != self.settings.url
            && self.leave_asked(crate::editor::Leave::Settings)
        {
            self.show_settings = false;
            save = false;
        }
        if save {
            self.save_draft();
        }
    }

    /// What was chosen in the settings counts.
    pub(crate) fn save_draft(&mut self) {
        let ctx = &self.cmd.ctx.clone();
        let reconnect =
            self.draft.url != self.settings.url || self.draft.token != self.settings.token;
        let lang_changed = self.draft.language != self.settings.language;
        if self.draft.url != self.settings.url {
            self.drop_requests();
        }
        // A token typed in has no key.
        if self.draft.token != self.settings.token {
            self.draft.identity_key.clear();
        }
        // Another address, the token left as it was: that one is not for the new ScMon.
        if self.draft.url != self.settings.url && self.draft.token == self.settings.token {
            let url = std::mem::replace(&mut self.draft.url, self.settings.url.clone());
            self.draft.use_scmon(url, None);
        }
        self.draft.layout = self.settings.layout.clone();
        self.draft.page = self.settings.page.clone();
        self.draft.profile = self.settings.profile.clone();
        self.draft.imported = self.settings.imported;
        self.draft.windows = self.settings.windows.clone();
        self.draft.device_id = self.settings.device_id.clone();
        self.draft.journal_hidden = self.settings.journal_hidden.clone();
        self.settings = self.draft.clone();
        settings::save(&self.settings);
        if !crate::MOBILE {
            ctx.set_zoom_factor(self.settings.zoom.clamp(0.6, 2.0));
        }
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

    /// Shown when no tab is open.
    fn no_tab(&mut self, ui: &mut egui::Ui) {
        // Not before it is known what there is.
        if self.boards.have.is_none() || self.boards.importing {
            return;
        }
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.3);
            ui.label(RichText::new(icon::BROWSERS).size(56.0).color(col::muted()));
            ui.add_space(8.0);
            ui.label(
                RichText::new(self.tr("screens-no-tab"))
                    .size(20.0)
                    .color(col::text()),
            );
            ui.label(RichText::new(self.tr("screens-no-tab-hint")).color(col::muted()));
            ui.add_space(12.0);
            let text = format!("{}  {}", icon::PENCIL_SIMPLE, self.tr("edit-layout"));
            if ui.button(text).clicked() {
                self.start_editing();
            }
        });
    }

    /// Shown while ScMon refuses ScCoPilot: waiting for the player's approval, or a button
    /// to ask again.
    fn no_access(&mut self, ui: &mut egui::Ui) {
        let button = |ui: &mut egui::Ui, text: &str| match crate::MOBILE {
            true => crate::connect::big(ui, text, 320.0),
            false => ui.button(text),
        };
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.28);
            ui.label(
                RichText::new(icon::SHIELD_WARNING)
                    .size(56.0)
                    .color(sc_ui::col::warn()),
            );
            ui.add_space(8.0);
            ui.label(
                RichText::new(self.tr("no-access"))
                    .size(22.0)
                    .color(col::text()),
            );
            ui.add_space(4.0);
            if self.auth.is_some() {
                ui.label(RichText::new(self.tr("access-waiting")).color(col::muted()));
                ui.add_space(12.0);
                if button(ui, &self.tr("cancel")).clicked() {
                    self.auth_cancel
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
            } else {
                ui.label(RichText::new(self.tr("access-explain")).color(col::muted()));
                ui.add_space(12.0);
                if button(ui, &format!("{}  {}", icon::KEY, self.tr("access-ask"))).clicked() {
                    self.ask_access();
                }
            }
            if crate::MOBILE {
                ui.add_space(8.0);
                if button(ui, &self.tr("connect-other")).clicked() {
                    self.finder.open = true;
                }
            }
        });
    }

    /// Shown while ScMon does not answer.
    fn no_scmon(&mut self, ui: &mut egui::Ui) {
        if self.live.denied.is_some() && !self.finder.open {
            self.no_access(ui);
            return;
        }
        if crate::MOBILE {
            self.connect_page(ui);
            return;
        }
        // It answers, but does not know the screens.
        if self.live.refused == Some(400) {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.28);
                ui.label(RichText::new(icon::PLUGS).size(56.0).color(col::muted()));
                ui.add_space(8.0);
                let text = RichText::new(self.tr("scmon-too-old"));
                ui.label(text.size(22.0).color(col::text()));
            });
            return;
        }
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.28);
            ui.label(RichText::new(icon::PLUGS).size(56.0).color(col::muted()));
            ui.add_space(8.0);
            ui.label(
                RichText::new(self.tr("no-scmon"))
                    .size(22.0)
                    .color(col::text()),
            );
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    self.settings.url,
                    self.live.last_error.clone().unwrap_or_default()
                ))
                .color(col::muted()),
            );
            ui.add_space(12.0);
            if self.live.unproven {
                ui.label(RichText::new(self.tr("connect-unproven")).color(sc_ui::col::warn()));
                ui.add_space(12.0);
                let text = format!("{}  {}", icon::KEY, self.tr("access-ask"));
                if ui
                    .add_enabled(self.auth.is_none(), egui::Button::new(text))
                    .clicked()
                {
                    self.ask_access();
                }
            } else if let Some(exe) = crate::platform::scmon_exe() {
                if ui
                    .button(format!("{}  {}", icon::PLAY, self.tr("start-scmon")))
                    .clicked()
                    && let Err(e) = std::process::Command::new(&exe).spawn()
                {
                    self.toast = Some((e.to_string(), col::bad(), Instant::now()));
                }
            } else {
                ui.label(RichText::new(self.tr("scmon-missing")).color(col::muted()));
            }
        });
    }

    /// The latest message over the top edge, for a phone or tablet: it has no bottom bar, and
    /// the buttons are at the bottom.
    fn toast_over(&self, ctx: &egui::Context) {
        let Some((text, color, at)) = &self.toast else {
            return;
        };
        if at.elapsed() >= Duration::from_secs(4) {
            return;
        }
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, 10.0))
            .interactable(false)
            .show(ctx, |ui| {
                // Else the area keeps the width of the message before and breaks a longer one.
                ui.set_max_width(ctx.content_rect().width() * 0.7);
                egui::Frame::new()
                    .fill(col::deep())
                    .stroke(Stroke::new(1.0, col::line()))
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).size(15.0).color(*color));
                    });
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
            ui.label(
                RichText::new(sc_ui::spaced(&name))
                    .size(12.0)
                    .color(col::muted()),
            );
            ui.label(
                RichText::new(format!("{}TLM LINK", icon::CARET_RIGHT))
                    .size(12.0)
                    .color(if self.live.connected {
                        col::glow()
                    } else {
                        col::muted()
                    })
                    .strong(),
            );
            if let Some(v) = vehicle {
                ui.label(
                    RichText::new(format!("{}{}", icon::CARET_RIGHT, v.name.to_uppercase()))
                        .size(12.0)
                        .color(col::text())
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
                    ui.label(RichText::new(text).size(11.0).color(col::muted()));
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

#[cfg(debug_assertions)]
impl CoPilot {
    /// `SCCOPILOT_EDIT=name`: the editor opens with that screen, or with the first one.
    fn edit_by_env(&mut self) {
        static DONE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        let Ok(name) = std::env::var("SCCOPILOT_EDIT") else {
            return;
        };
        if self.boards.have.is_none() || self.boards.list.is_empty() || DONE.set(()).is_err() {
            return;
        }
        self.start_editing();
        if let Some(b) = self.boards.list.iter().position(|b| b.file == name) {
            self.edit(self.boards.shown(b));
        }
    }
}

impl eframe::App for CoPilot {
    /// A drag for the pictures of the editor (shots.rs).
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(s) = &mut self.shots {
            raw.events.extend(s.drag());
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        self.poll_access(ctx);
        self.poll_boards();
        crate::sync::waits(self, ctx);
        #[cfg(debug_assertions)]
        self.edit_by_env();
        #[cfg(debug_assertions)]
        if let Some(mut s) = self.shots.take() {
            s.step(self, ctx);
            self.shots = Some(s);
        }
        #[cfg(debug_assertions)]
        if let Some(mut p) = self.preview.take() {
            p.step(self, ctx);
            self.preview = Some(p);
        }
        #[cfg(debug_assertions)]
        if let Some(mut f) = self.film.take() {
            f.step(self, ctx);
            self.film = Some(f);
        }
        if let Some(s) = self.live.data::<SystemStatus>("system/status") {
            crate::units::set(s.units);
        }
        self.ships.update(ctx, self.live.connected);
        self.follow_seat();
        self.keep_screen();
        self.keep_presence(ctx);
        self.poll_devices(ctx);
        let seat = crate::skin::seat(&self.live);
        self.skin.update(ctx, &self.settings.skin, seat);
        // Animations (ECG, scan line, flashing lamps, the flight display easing between frames)
        // at the screen's rate, about 60 per second; nothing is drawn while minimized. Without the
        // game's telemetry nothing of that moves.
        let each = if self.telemetry() { 16 } else { 100 };
        ctx.request_repaint_after(Duration::from_millis(each));
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if crate::MOBILE {
            fit_screen(ctx, self.settings.zoom);
            // Android's Back closes what is open over the dashboard.
            if ctx.input(|i| i.key_pressed(egui::Key::BrowserBack)) {
                if self.show_settings {
                    self.show_settings = false;
                } else if self.devices.controls {
                    self.devices.controls = false;
                } else {
                    self.finder.back();
                }
            }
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
            .fill(col::deep())
            .inner_margin(egui::Margin::symmetric(10, 8));
        // What came last stays for a while, as long as there is something to show it on.
        let empty = self.live.values.is_empty() || !self.editing && self.shown_tab().is_none();
        let offline = self.finder.open || (!self.live.connected && empty);
        if crate::MOBILE {
            // No bars: their controls are beside the panels (mobile.rs).
            self.sample_history(root.ctx());
            let page = egui::Frame::new().fill(sc_ui::col::bg()).inner_margin(4);
            egui::CentralPanel::default().frame(page).show(root, |ui| {
                if offline {
                    self.no_scmon(ui);
                } else {
                    self.mobile_screen(ui);
                }
            });
            self.toast_over(&ctx);
            self.settings_window(&ctx);
            return;
        }
        egui::Panel::top("top")
            .frame(bar)
            .show(root, |ui| self.top_bar(ui));
        egui::Panel::bottom("bottom")
            .frame(bar)
            .show(root, |ui| self.bottom_bar(ui));
        self.sample_history(root.ctx());
        let mut ops = Vec::new();
        let side = egui::Frame::new()
            .fill(sc_ui::col::bg())
            .inner_margin(egui::Margin::symmetric(10, 4));
        if self.editing {
            let tray = egui::Frame::new()
                .fill(sc_ui::col::bg())
                .inner_margin(egui::Margin::symmetric(10, 6));
            egui::Panel::bottom("tray")
                .frame(tray)
                .show(root, |ui| self.editor_bar(ui));
        }
        // The button in the bar may have closed it.
        if self.editing {
            egui::Panel::left("boards")
                .resizable(false)
                .exact_size(270.0)
                .frame(side)
                .show(root, |ui| self.board_list(ui, &mut ops));
        }
        if let Some(at) = self.edited_at() {
            egui::Panel::right("canvas-tools")
                .resizable(false)
                .exact_size(300.0)
                .frame(side)
                .show(root, |ui| self.canvas_tools(ui, at, &mut ops));
        }
        let page = egui::Frame::new().fill(sc_ui::col::bg()).inner_margin(10);
        egui::CentralPanel::default().frame(page).show(root, |ui| {
            if offline {
                self.no_scmon(ui);
                return;
            }
            let edited = self.edited_at();
            let tab = self.shown_tab().map(|b| self.boards.shown(b));
            let Some(want) = edited.or(tab) else {
                self.fade.renew();
                self.no_tab(ui);
                return;
            };
            let (at, veil) = self.fade.follow(&self.boards, want, edited.is_some());
            self.canvas_ui(ui, at, false, &mut ops);
            crate::fade::draw(ui, veil);
        });
        self.apply_ops(ops);
        // Not while a name or a number is typed, or something is dragged.
        let busy = ctx.memory(|m| m.focused().is_some()) || ctx.input(|i| i.pointer.any_down());
        if self.editing
            && !busy
            && self.dialog.is_none()
            && let Some(back) = ctx.input(crate::undo::key)
        {
            self.undo(back);
        }
        if !offline {
            self.screen_windows(&ctx);
            let shown = std::mem::take(&mut self.windows_shown);
            self.borderless.retain(|t, _| shown.contains(t));
            self.passive.retain(|t, _| shown.contains(t));
        }
        self.settings_window(&ctx);
        self.editor_dialog(&ctx);
    }
}

/// Zooms so that the dashboard fits the screen: about 1180 x 737 points on a tablet, 1080 x 580
/// on a phone (its actions are not under the MFDs). The zoom setting goes on top.
fn fit_screen(ctx: &egui::Context, zoom: f32) {
    let size = ctx.content_rect().size() * ctx.zoom_factor();
    let fit = fit_zoom(size, crate::platform::phone()) * zoom.clamp(0.6, 2.0);
    if (fit - ctx.zoom_factor()).abs() > 0.005 {
        ctx.set_zoom_factor(fit);
    }
}

fn fit_zoom(size: egui::Vec2, phone: bool) -> f32 {
    let (w, h) = if phone {
        (1080.0, 580.0)
    } else {
        (1180.0, 737.0)
    };
    (size.x / w).min(size.y / h).clamp(0.45, 2.0)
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
