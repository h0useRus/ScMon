//! The dashboard window: top bar (screen tabs, client channel, link status, clock, full screen,
//! layout editor, own window, settings) and the screen, all fed by one SSE stream from ScMon.
//! The user lays out the screens (layout.rs, screens.rs).

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, pos2, vec2};
use gob_i18n::I18n;
use sc_ui::{Skinned as _, col, icon};
use scmon_client::{Client, Live};
use scmon_model::*;
use serde_json::Value;

use crate::layout::{Op, Target};
use crate::screens::Dragged;
use crate::settings::{self, Settings};

/// How often ScCoPilot tries again to take its own token while ScMon cannot give one yet.
const OWN_RETRY: Duration = Duration::from_secs(30);
/// The least time between two own tokens taken.
const OWN_AGAIN: Duration = Duration::from_secs(5);
/// Its own token is renewed this long before it expires (seconds).
const RENEW_BEFORE: i64 = 7 * 86_400;
/// ScMon says for so long that no game runs: the player has left it.
const NO_GAME: Duration = Duration::from_secs(5);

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
    /// The names in the profile menu (and whether it is for a phone or tablet), when they were read, and the name being typed.
    pub profiles: (Vec<(String, bool)>, Option<Instant>, String),
    pub devices: crate::devices::Devices,
    pub i18n: I18n,
    pub client: Client,
    pub live: Live,
    pub cmd: Commander,
    /// Ground proximity warnings (own thread and stream).
    pub messages: crate::messages::Messages,
    /// Told that this ScMon sends no messages.
    old_told: bool,
    /// The screen shown in the main window (index in the layout).
    pub screen: usize,
    /// The layout editor is on.
    pub editing: bool,
    /// The editor is open; the main window's screen of before.
    edited: Option<Option<String>>,
    /// The screens edited last or whose tabs were clicked, until the game says where the player
    /// is: their displays show them, one each.
    left: Vec<String>,
    /// ScMon says since then that no game runs.
    pub(crate) no_game: Option<Instant>,
    /// The windows of the screens.
    pub(crate) windows: crate::screens::Windows,
    /// The screen whose window is held by hand (dragged or resized), and where it was then.
    pub by_hand: Option<(String, Option<[f32; 4]>)>,
    /// The canvas editor ([crate::canvasview]).
    pub editor: crate::canvasview::Editor,
    /// Drawing a block alone in its own window (the MFDs then fill it, without a card).
    pub bare: bool,
    /// Own windows by title: whether they are drawn borderless now (pinned ones are).
    pub borderless: std::collections::HashMap<String, bool>,
    /// Own windows by title: whether they leave the keyboard to the game, and when they were
    /// last told.
    pub passive: std::collections::HashMap<String, (bool, Instant)>,
    /// The own windows drawn this frame (a closed one forgets its border state).
    pub windows_shown: std::collections::HashSet<String>,
    /// A screen being renamed and the text so far.
    rename: Option<(String, String)>,
    /// The page each MFD block shows (absent: its default, see [crate::actions::default_page]).
    pub mfd_pages: std::collections::HashMap<&'static str, MfdPage>,
    /// On foot or in EVA ([CoPilot::follow_seat]).
    pub left_seat: bool,
    /// How the player gets about, the last ScMon said; `None`: nothing yet, or an older ScMon.
    pub travel: Option<Travel>,
    pub fade: crate::fade::Fade,
    /// The screen last chosen in each.
    pub tabs: std::collections::HashMap<Travel, String>,
    /// The tab whose menu is open: it stays while the ticks in it are set.
    menu_tab: Option<String>,
    /// The screens whose own windows are full screen, also when they open again.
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
    draft: Settings,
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
        settings.layout.normalize();
        let screen = settings
            .layout
            .screens
            .iter()
            .position(|s| s.id == settings.page)
            .unwrap_or(0);
        Self {
            screen,
            editing: cfg!(debug_assertions) && std::env::var_os("SCCOPILOT_EDIT").is_some(),
            edited: None,
            left: Vec::new(),
            no_game: None,
            windows: Default::default(),
            by_hand: None,
            editor: Default::default(),
            bare: false,
            borderless: Default::default(),
            passive: Default::default(),
            windows_shown: Default::default(),
            rename: None,
            draft: settings.clone(),
            settings,
            presence: Default::default(),
            profiles: Default::default(),
            devices: Default::default(),
            i18n,
            client,
            live,
            cmd,
            messages,
            mfd_pages: Default::default(),
            left_seat: false,
            travel: None,
            fade: Default::default(),
            tabs: Default::default(),
            menu_tab: None,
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
        self.travel = None;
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
        // EJECT, SELF DESTRUCT and EMERGENCY EXIT: a tablet has them, else only who put them on a
        // canvas asks for them. The player sees this right in ScMon's request.
        let emergency = crate::MOBILE && !crate::platform::phone() || self.has_emergency();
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
        let screens = self.settings.layout.screens.iter();
        screens
            .flat_map(|s| &s.canvas)
            .flat_map(|c| &c.elements)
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
                    // A right the player left out of a token they gave is no reason for another
                    // token: ScCoPilot's own would have it, and not the emergency actions.
                    self.refused = status == 401 || !(self.given() && self.own_possible());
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
                self.profile_menu(ui);
                // A phone or tablet has no windows.
                if self.settings.layout.device.is_none()
                    && self
                        .square(ui, icon::ARROW_SQUARE_OUT, &self.tr("screen-detach"))
                        .clicked()
                    && let Some(si) = self.shown_screen()
                {
                    let detached = self.settings.layout.screens[si].detached;
                    self.apply_ops(vec![Op::Detach(si, !detached)]);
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

    /// Which screens are to be seen: those for where the player is, all of them in the editor and
    /// without the game.
    pub fn screens_seen(&self) -> Vec<bool> {
        let travel = self.travel.as_ref().filter(|_| !self.editing);
        self.settings.layout.seen(travel)
    }

    /// The screen the main window shows: the chosen one, or the first not in its own window; in
    /// the editor the one that is edited, also one in a window of its own.
    pub fn shown_screen(&self) -> Option<usize> {
        let screens = &self.settings.layout.screens;
        let seen = self.screens_seen();
        let here = |si: usize| seen[si] && (self.editing || !screens[si].detached);
        if self.screen < screens.len() && here(self.screen) {
            return Some(self.screen);
        }
        (0..screens.len()).find(|si| here(*si))
    }

    /// The editor opens with the screen last edited or chosen, else with the canvas that is to
    /// be seen now; closed, the main window has its screen of before again.
    pub(crate) fn follow_editing(&mut self) {
        if crate::MOBILE || self.editing == self.edited.is_some() {
            return;
        }
        let screens = &self.settings.layout.screens;
        let find = |id: &String| screens.iter().position(|s| s.id == *id);
        if !self.editing {
            let before = self.edited.take().flatten();
            self.editor.canvas = screens.get(self.screen).map(|s| s.id.clone());
            let known = self.travel_now().is_some();
            let back = before.as_ref().and_then(find);
            let last = self.editor.canvas.clone().filter(|_| !known);
            if let Some(si) = back {
                self.turn(si);
            }
            if let Some(id) = last {
                self.show_instead(&id);
            }
            return;
        }
        let docked = |si: &usize| !screens[*si].detached;
        let now = Some(self.screen).filter(|si| *si < screens.len() && docked(si));
        let now = now.or_else(|| (0..screens.len()).find(docked));
        let canvas = |si: &usize| screens[*si].canvas.is_some();
        let open = self.settings.layout.windows(self.travel.as_ref(), None);
        // `SCCOPILOT_EDIT=screen-2`: opened with that one.
        #[cfg(debug_assertions)]
        if self.editor.canvas.is_none() {
            self.editor.canvas = std::env::var("SCCOPILOT_EDIT").ok();
        }
        let last = self.editor.canvas.as_ref().and_then(find);
        let to = last
            .or(now.filter(canvas))
            .or_else(|| (0..screens.len()).find(|si| open[*si] && canvas(si)));
        self.edited = Some(now.map(|si| screens[si].id.clone()));
        if let Some(si) = to {
            self.screen = si;
        }
    }

    /// Which screens in windows of their own are open now.
    pub(crate) fn open_windows(&self) -> Vec<bool> {
        let layout = &self.settings.layout;
        let edited = self.shown_screen().filter(|_| self.editing);
        let first: Vec<usize> = match self.editing {
            true => edited.into_iter().collect(),
            false => (0..layout.screens.len())
                .filter(|si| self.left.contains(&layout.screens[*si].id))
                .collect(),
        };
        let edited = edited.map(|si| &layout.screens[si].id);
        layout.windows_of(self.travel.as_ref(), &first, |s| {
            self.screen_comes(s) || edited == Some(&s.id)
        })
    }

    fn turn(&mut self, si: usize) {
        let Some(s) = self.settings.layout.screens.get(si) else {
            return;
        };
        self.settings.page = s.id.clone();
        self.screen = si;
    }

    /// Where the game says the player is; `None` without it.
    fn travel_now(&self) -> Option<Travel> {
        let player = self.live.get::<Player>("player");
        player.data.filter(|_| !player.meta.stale)?.travel
    }

    /// The player has left the game: where they were counts no more, and the next time a screen is
    /// turned to anew. Not at once, as a ScMon that starts looks for the game first, and not
    /// while the app goes with the game.
    fn forget_travel(&mut self, now: Instant) {
        let status = self.live.data::<SystemStatus>("system/status");
        if status.is_none_or(|s| s.game_running) {
            self.no_game = None;
            return;
        }
        let since = *self.no_game.get_or_insert(now);
        let goes = self.presence.with_game && !self.editing;
        if !goes && now.duration_since(since) >= NO_GAME {
            self.travel = None;
        }
    }

    /// Got in or out: the main window turns to a screen for it.
    pub(crate) fn follow_travel(&mut self) {
        let Some(travel) = self.travel_now() else {
            self.forget_travel(Instant::now());
            return;
        };
        self.no_game = None;
        self.left.clear();
        if self.travel.as_ref() == Some(&travel) {
            return;
        }
        // Back there later: the screen that is shown now, chosen by a click or not.
        if let Some(before) = self.travel.clone().filter(|_| !self.editing)
            && let Some(si) = self.shown_screen()
        {
            let id = self.settings.layout.screens[si].id.clone();
            self.tabs.insert(before, id);
        }
        let first = self.travel.replace(travel.clone()).is_none();
        if self.editing {
            return;
        }
        // At the start the screen of the last time counts as chosen.
        let last = if first {
            Some(self.settings.page.clone())
        } else {
            self.tabs.get(&travel).cloned()
        };
        let layout = &self.settings.layout;
        if let Some(si) = layout.turn_to(&travel, last.as_deref(), self.screen) {
            self.turn(si);
        }
    }

    /// Changes to another profile; the present one is saved. One for a phone or tablet opens in
    /// the editor.
    pub fn use_profile(&mut self, name: &str) {
        self.apply_name();
        settings::save(&self.settings);
        let read = crate::profiles::folder().and_then(|d| crate::profiles::read(&d, name));
        let Some(layout) = read else {
            let args = [("name", name.to_string().into())];
            let text = self.i18n.trf("profile-unreadable", &args);
            self.toast = Some((text, col::bad(), Instant::now()));
            return;
        };
        self.change_profile(name.into(), layout);
    }

    fn change_profile(&mut self, name: String, layout: crate::layout::Layout) {
        let for_device = layout.device.is_some();
        if for_device && self.settings.layout.device.is_none() {
            self.settings.own_profile = self.settings.profile.clone();
        }
        self.settings.profile = name;
        self.take_layout(layout);
        self.editing = for_device;
        settings::save(&self.settings);
    }

    /// A layout for a phone or tablet is here only to be edited: after that the computer's own
    /// screens are back.
    fn leave_device_layout(&mut self) {
        if crate::MOBILE || self.editing || self.settings.layout.device.is_none() {
            return;
        }
        settings::save(&self.settings);
        if let Some(dir) = crate::profiles::folder() {
            let (name, layout) = crate::profiles::own(&dir, &self.settings.own_profile, "");
            self.change_profile(name, layout);
        }
    }

    /// Another layout in place of the present one: nothing of that one's state stays.
    pub(crate) fn take_layout(&mut self, layout: crate::layout::Layout) {
        let old = std::mem::replace(&mut self.settings.layout, layout);
        for s in old.screens.iter().filter(|s| s.canvas.is_some()) {
            self.forget_canvas(&s.id);
        }
        self.editing = false;
        self.edited = None;
        self.left.clear();
        self.editor.name = None;
        self.rename = None;
        self.menu_tab = None;
        self.by_hand = None;
        self.changes = Default::default();
        self.presence.extra.clear();
        self.full_windows.clear();
        self.tabs.clear();
        self.fade.renew();
        let screens = &self.settings.layout.screens;
        let page = screens.iter().position(|s| s.id == self.settings.page);
        self.screen = page.unwrap_or(0);
        // It turns to the screen for where the player is.
        self.travel = None;
    }

    /// The button with the profiles.
    fn profile_menu(&mut self, ui: &mut egui::Ui) {
        let tip = self.i18n.trf(
            "profile-button",
            &[("name", self.settings.profile.clone().into())],
        );
        let resp = self.square(ui, icon::STACK, &tip);
        let menu =
            egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let shown = menu.show(|ui| {
            if let Some(dir) = crate::profiles::folder() {
                self.profile_list(ui, &dir);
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
        if shown.is_none() {
            self.profiles.1 = None;
        }
    }

    /// The profiles there are. A file put there or taken away meanwhile shows too.
    pub(crate) fn read_profiles(&mut self, dir: &std::path::Path) {
        use crate::profiles;
        let old = self.profiles.1;
        if old.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return;
        }
        if old.is_none() {
            self.profiles.2 = self.settings.profile.clone();
        }
        let for_device = |n: &str| profiles::read(dir, n).is_some_and(|l| l.device.is_some());
        let names = profiles::list(dir).into_iter();
        self.profiles.0 = names.map(|n| (n.clone(), for_device(&n))).collect();
        self.profiles.1 = Some(Instant::now());
    }

    fn profile_list(&mut self, ui: &mut egui::Ui, dir: &std::path::Path) {
        use crate::profiles;
        self.read_profiles(dir);
        ui.set_min_width(230.0);
        ui.label(
            RichText::new(self.tr("profiles"))
                .color(col::muted())
                .size(11.0),
        );
        let now = self.settings.profile.clone();
        let mut chosen = None;
        for (name, device) in &self.profiles.0 {
            let text = match device {
                true => format!("{}  {name}", icon::DEVICE_MOBILE),
                false => name.clone(),
            };
            if ui.selectable_label(*name == now, text).clicked() && *name != now {
                chosen = Some(name.clone());
            }
        }
        if let Some(name) = chosen {
            self.use_profile(&name);
            self.profiles.1 = None;
            ui.close();
            return;
        }
        ui.separator();
        ui.label(
            RichText::new(self.tr("screen-rename"))
                .color(col::muted())
                .size(11.0),
        );
        let r = ui.add(sc_ui::text_field(&mut self.profiles.2).desired_width(210.0));
        if r.lost_focus() && self.profiles.2 != now {
            // The file has to be there to get another name.
            settings::save(&self.settings);
            if let Some(name) = profiles::rename(dir, &now, &self.profiles.2) {
                self.settings.received_renamed(&now, Some(&name));
                self.settings.profile = name;
                settings::save(&self.settings);
            } else {
                let text = self.tr("profile-name-taken");
                self.toast = Some((text, col::warn(), Instant::now()));
            }
            self.profiles.1 = None;
        }
        let new = format!("{}  {}", icon::COPY, self.tr("profile-copy"));
        if ui.button(new).clicked() {
            settings::save(&self.settings);
            let name = profiles::free(dir, &now);
            self.settings.received_renamed(&name, None);
            self.settings.profile = name;
            settings::save(&self.settings);
            self.profiles.1 = None;
        }
        let others = self.profiles.0.iter().any(|(n, d)| *n != now && !d);
        let delete = format!("{}  {}", icon::TRASH, self.tr("profile-delete"));
        if ui.add_enabled(others, egui::Button::new(delete)).clicked() {
            self.delete_profile(dir);
            self.profiles.1 = None;
        }
        let devices = format!("{}  {}", icon::DEVICE_MOBILE, self.tr("devices"));
        if ui.button(devices).clicked() {
            self.devices.open = true;
            ui.close();
        }
        let open = format!("{}  {}", icon::FOLDER_OPEN, self.tr("profile-folder"));
        if ui.button(open).clicked() {
            crate::platform::open_folder(dir);
            ui.close();
        }
    }

    /// Deletes the present one and changes to the first other that can be read.
    fn delete_profile(&mut self, dir: &std::path::Path) {
        use crate::profiles;
        let now = self.settings.profile.clone();
        let (name, layout) = profiles::own(dir, &self.settings.own_profile, &now);
        if profiles::delete(dir, &now) {
            self.settings.received_renamed(&now, None);
            self.change_profile(name, layout);
        }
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

    /// The places there are for the screens, in groups: `ship_pilot` is the pilot of the ship.
    fn place_groups(&self) -> (Vec<Travel>, Vec<(String, Vec<Travel>)>) {
        let known = self.devices.places();
        let mut all = known.clone();
        // Those of the profile that ScMon does not name (now) too.
        for t in self
            .settings
            .layout
            .screens
            .iter()
            .flat_map(|s| s.places.names())
        {
            if !all.contains(t) {
                all.push(t.clone());
            }
        }
        let mut groups: Vec<(String, Vec<Travel>)> = Vec::new();
        for t in all {
            let group = match t.name().split_once('_') {
                Some((group, _)) if group != "on" => group.to_string(),
                _ => String::new(),
            };
            match groups.iter_mut().find(|g| g.0 == group) {
                Some(g) => g.1.push(t),
                None => groups.push((group, vec![t])),
            }
        }
        (known, groups)
    }

    fn group_caption(&self, group: &str) -> String {
        let glyph = match group {
            "ship" => icon::AIRPLANE_TILT,
            "vehicle" => icon::JEEP,
            _ => icon::SQUARES_FOUR,
        };
        format!("{glyph}  {}", self.place_name(group))
    }

    /// In its group: `ship_pilot` is just the pilot.
    fn short_place(&self, group: &str, t: &Travel) -> String {
        let name = t.name();
        let name = match group {
            "" => name,
            _ => name.split_once('_').map_or(name, |n| n.1),
        };
        self.place_name(name)
    }

    /// The ticks that say where screen `si` is shown, in the menu of its tab.
    fn place_ticks(&self, ui: &mut egui::Ui, si: usize, ops: &mut Vec<Op>) {
        let (known, groups) = self.place_groups();
        for (group, places) in groups {
            let mut ticks = |ui: &mut egui::Ui| {
                for t in &places {
                    let mut on = self.settings.layout.shown_at(si, t);
                    if sc_ui::tick(ui, &mut on, &self.short_place(&group, t), col::text())
                        .on_hover_text(self.tr("place-hint"))
                        .changed()
                    {
                        ops.push(Op::Show(si, t.clone(), on, known.clone()));
                    }
                }
            };
            if group.is_empty() {
                ticks(ui);
                continue;
            }
            let caption = RichText::new(self.group_caption(&group));
            sc_ui::boxed(ui, 4, egui::Margin::symmetric(8, 3), |ui| {
                ui.label(caption.color(col::accent()).size(12.0));
                ui.horizontal(ticks);
            });
        }
    }

    /// In the editor: every screen with where it is and when it is shown. A click on one edits
    /// it.
    pub(crate) fn place_table(&mut self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        const NAME: f32 = 170.0;
        const WHERE: f32 = 170.0;
        const CELL: f32 = 72.0;
        const GAME: f32 = 100.0;
        const FIRST: f32 = 104.0;
        const ROW: f32 = 23.0;
        const GAP: f32 = 10.0;
        let (known, groups) = self.place_groups();
        let count: usize = groups.iter().map(|g| g.1.len()).sum();
        // A phone's layout has no windows.
        let with_game = crate::platform::HIDES_MAIN && self.settings.layout.device.is_none();
        let places = NAME + WHERE + CELL * count as f32 + GAP * groups.len() as f32;
        // Which one of a display is the first: with windows only.
        let first = !crate::MOBILE && self.settings.layout.device.is_none();
        let game_at = places + if first { FIRST } else { 0.0 };
        let width = game_at + if with_game { GAME } else { 0.0 };
        let names = self.screen_names();
        let (edited, travel) = (self.shown_screen(), self.travel.clone());
        // Where each column begins.
        let mut columns: Vec<(f32, String, Travel)> = Vec::new();
        let (head, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
        let p = ui.painter().clone();
        let text = |at: egui::Pos2, align: Align2, text: String, size: f32, color: Color32| {
            p.text(at, align, text, FontId::proportional(size), color);
        };
        let left = |y: f32| pos2(head.left() + 8.0, y);
        text(
            left(head.bottom() - 9.0),
            Align2::LEFT_CENTER,
            self.tr("place-table"),
            12.0,
            col::muted(),
        );
        let mut x = head.left() + NAME + WHERE;
        for (group, places) in &groups {
            x += GAP;
            let wide = CELL * places.len() as f32;
            if !group.is_empty() {
                let at = pos2(x + wide / 2.0, head.top() + 8.0);
                let caption = self.group_caption(group);
                text(at, Align2::CENTER_CENTER, caption, 12.0, col::accent());
            }
            for t in places {
                let name = self.short_place(group, t);
                let now = travel.as_ref() == Some(t);
                let color = if now { col::glow() } else { col::muted() };
                let at = pos2(x + CELL / 2.0, head.bottom() - 9.0);
                text(at, Align2::CENTER_CENTER, name.clone(), 12.0, color);
                columns.push((x, name, t.clone()));
                x += CELL;
            }
        }
        if first {
            let at = pos2(head.left() + places + FIRST / 2.0, head.bottom() - 9.0);
            let caption = self.tr("place-default");
            text(at, Align2::CENTER_CENTER, caption, 12.0, col::muted());
        }
        if with_game {
            let at = pos2(head.left() + game_at + GAME / 2.0, head.bottom() - 9.0);
            let caption = self.tr("with-game");
            text(at, Align2::CENTER_CENTER, caption, 12.0, col::muted());
        }
        let rows = names.len() as f32 * (ROW + 2.0);
        let mut chosen = None;
        egui::ScrollArea::vertical()
            .id_salt("place-table")
            .max_height(6.5 * (ROW + 2.0))
            .auto_shrink([true, true])
            .show(ui, |ui| {
                let (all, _) = ui.allocate_exact_size(vec2(width, rows), Sense::hover());
                let p = ui.painter().clone();
                // Where the player is now.
                if let Some((x, ..)) = columns.iter().find(|c| travel.as_ref() == Some(&c.2)) {
                    let now = egui::Rect::from_min_size(pos2(*x, all.top()), vec2(CELL, rows));
                    p.rect_filled(now, 3.0, col::glow().gamma_multiply(0.08));
                }
                for (si, name) in names.iter().enumerate() {
                    let y = all.top() + si as f32 * (ROW + 2.0);
                    let row = egui::Rect::from_min_size(pos2(all.left(), y), vec2(width, ROW));
                    let id = &self.settings.layout.screens[si].id;
                    let title = row.with_max_x(row.left() + NAME + WHERE);
                    let r =
                        ui.interact(title, ui.scope_id().with(("place-row", id)), Sense::click());
                    let r = r.on_hover_text(self.tr("place-edit"));
                    if r.clicked() {
                        chosen = Some(si);
                    }
                    let own = edited == Some(si);
                    if own || r.hovered() {
                        let k = if own { 0.16 } else { 0.07 };
                        p.rect_filled(row, 3.0, col::accent().gamma_multiply(k));
                    }
                    let color = if own { col::text() } else { col::muted() };
                    let glyph = if own {
                        icon::PENCIL_SIMPLE
                    } else {
                        self.screen_glyph(si)
                    };
                    let line = |text: &str, x: f32, w: f32, color: Color32| {
                        let g = crate::playerview::line(&p, text, 12.5, color, w);
                        p.galley(pos2(x, row.center().y - g.size().y / 2.0), g, color);
                    };
                    line(
                        &format!("{glyph}  {name}"),
                        row.left() + 8.0,
                        NAME - 14.0,
                        color,
                    );
                    line(
                        &self.screen_where(si),
                        row.left() + NAME,
                        WHERE - 8.0,
                        col::muted(),
                    );
                    for (x, place, t) in &columns {
                        let cell = egui::Rect::from_min_size(pos2(*x, y), vec2(CELL, ROW));
                        let mut on = self.settings.layout.shown_at(si, t);
                        let tick = egui::Rect::from_center_size(
                            cell.center() + vec2(3.0, 0.0),
                            vec2(20.0, 18.0),
                        );
                        let mut at = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt(("place", id, t.name()))
                                .max_rect(tick),
                        );
                        let color = if own { col::text() } else { col::muted() };
                        if sc_ui::tick(&mut at, &mut on, "", color)
                            .on_hover_text(format!("{name}: {place}\n\n{}", self.tr("place-hint")))
                            .changed()
                        {
                            ops.push(Op::Show(si, t.clone(), on, known.clone()));
                        }
                    }
                    let s = &self.settings.layout.screens[si];
                    if first && s.detached && s.display.is_some() {
                        let mut on = s.default;
                        let tick = egui::Rect::from_center_size(
                            pos2(all.left() + places + FIRST / 2.0 + 3.0, y + ROW / 2.0),
                            vec2(20.0, 18.0),
                        );
                        let mut at = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt(("default", id))
                                .max_rect(tick),
                        );
                        let color = if own { col::text() } else { col::muted() };
                        if sc_ui::tick(&mut at, &mut on, "", color)
                            .on_hover_text(self.tr("place-default-hint"))
                            .changed()
                            && on
                        {
                            ops.push(Op::Default(si));
                        }
                    }
                    // The main window is not one of them.
                    if with_game && s.detached {
                        let mut on = s.with_game;
                        let cell = egui::Rect::from_min_size(
                            pos2(all.left() + game_at, y),
                            vec2(GAME, ROW),
                        );
                        let mut at = ui.new_child(
                            egui::UiBuilder::new().id_salt(("with-game", id)).max_rect(
                                egui::Rect::from_center_size(
                                    cell.center() - vec2(0.0, 3.0),
                                    vec2(36.0, 20.0),
                                ),
                            ),
                        );
                        if at
                            .add(sc_ui::switch(&mut on, ""))
                            .on_hover_text(self.tr("with-game-hint"))
                            .changed()
                        {
                            ops.push(Op::WithGame(si, on));
                        }
                    }
                }
            });
        if let Some(si) = chosen {
            self.select_screen(si);
        }
    }

    /// Where a screen is: in the main window, in one of its own, on a display.
    fn screen_where(&self, si: usize) -> String {
        let s = &self.settings.layout.screens[si];
        match (s.detached, s.display) {
            _ if self.settings.layout.device.is_some() => String::new(),
            (false, _) => self.tr("place-main"),
            (true, None) => self.tr("place-window"),
            (true, Some([_, _, w, h])) => {
                let size = format!("{w:.0} × {h:.0}");
                self.i18n.trf("place-display", &[("size", size.into())])
            }
        }
    }

    /// The display that this screen fills shows it instead of another, as long as the game does
    /// not say where the player is: then that decides.
    pub(crate) fn show_instead(&mut self, sid: &str) {
        let l = &self.settings.layout;
        let find = |id: &str| l.screens.iter().position(|s| s.id == id);
        let Some(si) = find(sid).filter(|_| self.travel_now().is_none()) else {
            return;
        };
        // The other displays keep theirs.
        let mut left = self.left.clone();
        left.retain(|id| find(id).is_some_and(|o| !l.same_display(si, o)));
        left.push(sid.to_string());
        self.left = left;
    }

    pub(crate) fn select_screen(&mut self, si: usize) {
        if let Some(t) = self.travel.clone().filter(|_| !self.editing) {
            self.tabs
                .insert(t, self.settings.layout.screens[si].id.clone());
        }
        if self.screen != si {
            self.screen = si;
            self.settings.page = self.settings.layout.screens[si].id.clone();
            self.editor.canvas = Some(self.settings.page.clone());
            settings::save(&self.settings);
        }
    }

    pub(crate) fn screen_glyph(&self, si: usize) -> &'static str {
        match self.settings.layout.screens[si].id.as_str() {
            "mfds" => icon::SQUARE_SPLIT_HORIZONTAL,
            "telemetry" => icon::CHART_LINE,
            "interaction" => icon::SMILEY,
            _ => icon::SQUARES_FOUR,
        }
    }

    pub(crate) fn open_settings(&mut self) {
        self.draft = self.settings.clone();
        self.show_settings = true;
    }

    /// One tab per screen. A click shows it (or brings its window forward); dropping a dragged
    /// block on a tab moves the block to that screen; right click: window, rename, delete.
    fn screen_tabs(&mut self, ui: &mut egui::Ui) {
        let mut ops = Vec::new();
        let shown = self.shown_screen();
        let seen = self.screens_seen();
        let names = self.screen_names();
        for (si, seen) in seen.into_iter().enumerate() {
            let s = &self.settings.layout.screens[si];
            if !seen && self.menu_tab.as_ref() != Some(&s.id) {
                continue;
            }
            let glyph = self.screen_glyph(si);
            let (detached, builtin, sid) = (s.detached, s.is_builtin(), s.id.clone());
            let mut caption = names[si].clone();
            if detached {
                caption = format!("{caption}  {}", icon::ARROW_SQUARE_OUT);
            }
            let resp = self.tab(ui, shown == Some(si), glyph, &caption);
            if resp.clicked() {
                if detached && !self.editing {
                    if let Some(vid) = self.windows.of(&sid) {
                        ui.ctx()
                            .send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
                    } else {
                        self.show_instead(&sid);
                    }
                    // One that did not come with the game comes now.
                    self.open_too(sid.clone());
                } else {
                    self.select_screen(si);
                }
            }
            if resp.dnd_hover_payload::<Dragged>().is_some() {
                ui.painter().skin_frame(
                    resp.rect.expand(2.0),
                    4.0,
                    Stroke::new(2.0, col::glow()),
                    StrokeKind::Outside,
                );
                if !detached || self.editing {
                    self.select_screen(si);
                }
            }
            if let Some(d) = resp.dnd_release_payload::<Dragged>() {
                ops.push(Op::Move(d.0.clone(), Target::Screen(si)));
            }
            // A click on a tick or in the name leaves it open.
            let menu = egui::Popup::context_menu(&resp)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            let menu = menu.show(|ui| {
                let (glyph, key) = if detached {
                    (icon::ARROW_SQUARE_IN, "screen-dock")
                } else {
                    (icon::ARROW_SQUARE_OUT, "screen-detach")
                };
                if self.settings.layout.device.is_none() {
                    if ui.button(format!("{glyph}  {}", self.tr(key))).clicked() {
                        ops.push(Op::Detach(si, !detached));
                        ui.close();
                    }
                    ui.separator();
                }
                ui.label(
                    RichText::new(self.tr("screen-rename"))
                        .color(col::muted())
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
                ui.separator();
                ui.label(
                    RichText::new(self.tr("place-title"))
                        .color(col::muted())
                        .size(11.0),
                );
                self.place_ticks(ui, si, &mut ops);
                let layout = &self.settings.layout;
                let last = layout.device.is_some() && layout.screens.len() == 1;
                if !builtin && !last {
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
            if menu.is_some() {
                self.menu_tab = Some(sid);
            } else if self.menu_tab.as_ref() == Some(&sid) {
                self.menu_tab = None;
            }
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
                        if crate::MOBILE {
                            self.own_layout_button(ui);
                        }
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
        if save {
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
            self.draft.own_profile = self.settings.own_profile.clone();
            self.draft.device_layout = self.settings.device_layout;
            self.draft.received = self.settings.received.clone();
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
    }

    /// Shown when every screen is in its own window.
    fn all_detached(&mut self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.3);
            ui.label(RichText::new(icon::BROWSERS).size(56.0).color(col::muted()));
            ui.add_space(8.0);
            ui.label(
                RichText::new(self.tr("screens-all-detached"))
                    .size(20.0)
                    .color(col::text()),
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
        self.follow_travel();
        self.follow_editing();
        self.settle_name();
        self.keep_screen();
        self.keep_presence(ctx);
        self.leave_device_layout();
        self.poll_devices(ctx);
        let seat = crate::skin::seat(&self.live);
        self.skin.update(ctx, &self.settings.skin, seat);
        // Animations (ECG, scan line, flashing lamps, the flight display easing between frames)
        // at the screen's rate, about 60 per second; nothing is drawn while minimized.
        ctx.request_repaint_after(Duration::from_millis(16));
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
        let offline = self.finder.open || (!self.live.connected && self.live.values.is_empty());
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
        if self.editing {
            let tray = egui::Frame::new()
                .fill(sc_ui::col::bg())
                .inner_margin(egui::Margin::symmetric(10, 6));
            egui::Panel::bottom("tray")
                .frame(tray)
                .show(root, |ui| self.tray(ui, &mut ops));
        }
        if let Some(si) = self.edited_canvas() {
            let tools = egui::Frame::new()
                .fill(sc_ui::col::bg())
                .inner_margin(egui::Margin::symmetric(10, 4));
            egui::Panel::right("canvas-tools")
                .resizable(false)
                .exact_size(300.0)
                .frame(tools)
                .show(root, |ui| self.canvas_tools(ui, si, &mut ops));
        }
        let page = egui::Frame::new().fill(sc_ui::col::bg()).inner_margin(10);
        egui::CentralPanel::default().frame(page).show(root, |ui| {
            if offline {
                self.no_scmon(ui);
                return;
            }
            let (shown, veil) = self.faded_screen();
            match shown {
                Some(si) => self.screen_ui(ui, si, &mut ops),
                None => self.all_detached(ui, &mut ops),
            }
            crate::fade::draw(ui, veil);
        });
        self.apply_ops(ops);
        // Not while a name or a number is typed, or something is dragged.
        let busy = ctx.memory(|m| m.focused().is_some()) || ctx.input(|i| i.pointer.any_down());
        if self.editing
            && !busy
            && let Some(back) = ctx.input(crate::undo::key)
        {
            self.undo(back);
        }
        // Opened or closed just now: the windows are drawn as they will stay.
        self.follow_editing();
        if !offline {
            self.detached_windows(&ctx);
            self.floating_windows(&ctx);
            let shown = std::mem::take(&mut self.windows_shown);
            self.borderless.retain(|t, _| shown.contains(t));
            self.passive.retain(|t, _| shown.contains(t));
        }
        self.settings_window(&ctx);
        self.devices_window(&ctx);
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
