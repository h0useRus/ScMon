//! Layouts sent to other dashboards. Here: the dialog with the ones that ScMon knows (phones,
//! tablets, other computers), a new layout in the size of one, and sending it. There: it tells
//! ScMon that it is there and how large it is, and shows the layout that was sent to it, a computer
//! as a new profile. ScMon keeps them, and sends the events that turn their screens.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, RichText, vec2};
use sc_ui::{col, icon};
use scmon_client::Error;
use scmon_model::{
    COPILOT, Dashboard, DashboardEvent, DashboardHello, DashboardKind, DashboardLayout, Travel,
};

use crate::app::CoPilot;
use crate::layout::{Device, Layout};
use crate::{profiles, settings};

/// How often the computer asks for the devices while it shows them.
const LIST: Duration = Duration::from_secs(2);
/// How often the device tells ScMon that it is there.
const HELLO: Duration = Duration::from_secs(4);
/// An older ScMon knows nothing of this: asked again this much later.
const OLD: Duration = Duration::from_secs(60);

/// Common sizes, for a device that is not at hand: the text, a phone, the room on it as
/// app.rs `fit_zoom` makes it.
const SIZES: [(&str, bool, [f32; 2]); 4] = [
    ("20:9", true, [1281.0, 572.0]),
    ("16:9", true, [1072.0, 599.0]),
    ("16:10", false, [1172.0, 729.0]),
    ("4:3", false, [1172.0, 877.0]),
];

/// A layout ScMon has for this device; `None`: its own.
type Got = Result<(u64, Option<DashboardLayout>), Error>;

/// A layout on its way: to whom, whether the device gets its own back, and the answer.
type Sending = (String, bool, Receiver<Result<Dashboard, Error>>);

#[derive(Default)]
pub struct Devices {
    /// The dialog is open.
    pub open: bool,
    list: Vec<Dashboard>,
    asked: Option<Instant>,
    asking: Option<Receiver<Result<Vec<Dashboard>, Error>>>,
    /// ScMon did not know the question.
    old: bool,
    sending: Option<Sending>,
    /// What screens can be chosen by: as ScMon says, until then as this version knows it.
    events: Option<Vec<DashboardEvent>>,
    asking_events: Option<Receiver<Option<Vec<DashboardEvent>>>>,
    /// On the device: its turn to say hello, and the answer.
    told: Option<Instant>,
    got: Option<Receiver<Got>>,
    /// On the device: the controls are open over the layout.
    pub controls: bool,
}

fn glyph(phone: bool) -> &'static str {
    if phone {
        icon::DEVICE_MOBILE
    } else {
        icon::DEVICE_TABLET
    }
}

impl Devices {
    /// Where the player can be.
    pub fn places(&self) -> Vec<Travel> {
        let all = self.events.clone().unwrap_or_else(DashboardEvent::all);
        all.into_iter().map(|e| Travel::new(e.name)).collect()
    }
}

/// Whether ScMon is one from before the devices.
fn is_old(e: &Error) -> bool {
    matches!(e, Error::Api { status, .. } if matches!(status, 403..=405))
}

impl CoPilot {
    // ------------------------------------------------------------ on the computer

    /// The answers of ScMon, and the next question while the devices are shown.
    pub(crate) fn poll_devices(&mut self, ctx: &egui::Context) {
        self.ask_events(ctx);
        self.follow_layout(ctx);
        if crate::MOBILE {
            return;
        }
        if let Some((name, back, rx)) = &self.devices.sending
            && let Some(answer) = match rx.try_recv() {
                Ok(a) => Some(Some(a)),
                Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            }
        {
            let args = [("name", name.clone().into())];
            let (text, color) = match answer {
                Some(Ok(d)) => {
                    let key = match (*back, d.online) {
                        (true, _) => "device-taken-back",
                        (false, true) => "device-sent",
                        (false, false) => "device-sent-later",
                    };
                    (self.i18n.trf(key, &args), col::ok())
                }
                Some(Err(e)) if is_old(&e) => (self.tr("devices-old-scmon"), col::warn()),
                Some(Err(e)) => (e.to_string(), col::bad()),
                None => (self.tr("toast-no-access"), col::warn()),
            };
            self.toast = Some((text, color, Instant::now()));
            self.devices.sending = None;
            self.devices.asked = None;
        }
        if let Some(rx) = &self.devices.asking {
            match rx.try_recv() {
                Ok(Ok(mut list)) => {
                    // Those that show these layouts, without this one.
                    let own = &self.settings.device_id;
                    list.retain(|d: &Dashboard| d.app == COPILOT && d.id != *own);
                    self.devices.list = list;
                    self.devices.old = false;
                    self.devices.asking = None;
                }
                Ok(Err(e)) => {
                    self.devices.old = is_old(&e);
                    self.devices.asking = None;
                }
                Err(TryRecvError::Disconnected) => self.devices.asking = None,
                Err(TryRecvError::Empty) => return,
            }
        }
        let shown = self.devices.open || self.settings.layout.device.is_some();
        if !shown || !self.live.connected || self.devices.asked.is_some_and(|t| t.elapsed() < LIST)
        {
            return;
        }
        self.devices.asked = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        let (client, ctx) = (self.client.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(client.get("dashboards"));
            ctx.request_repaint();
        });
        self.devices.asking = Some(rx);
    }

    /// Asks ScMon once each time it is connected.
    fn ask_events(&mut self, ctx: &egui::Context) {
        if !self.live.connected {
            self.devices.asking_events = None;
        } else if let Some(rx) = &self.devices.asking_events {
            if let Ok(Some(list)) = rx.try_recv() {
                self.devices.events = Some(list);
            }
        } else {
            let (tx, rx) = mpsc::channel();
            let (client, ctx) = (self.client.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(client.get("dashboards/events").ok());
                ctx.request_repaint();
            });
            self.devices.asking_events = Some(rx);
        }
    }

    /// Sends the layout to the device, or gives it its own back (`None`).
    fn send_layout(&mut self, d: &Dashboard, layout: Option<(String, Layout)>) {
        if self.devices.sending.is_some() {
            return;
        }
        let back = layout.is_none();
        let body = layout.map(|(name, layout)| DashboardLayout {
            app: COPILOT.into(),
            name,
            revision: 0,
            layout: serde_json::to_value(layout).unwrap_or_default(),
        });
        let (tx, rx) = mpsc::channel();
        let (client, ctx, id) = (self.client.clone(), self.cmd.ctx.clone(), d.id.clone());
        std::thread::spawn(move || {
            let _ = tx.send(client.send_layout(&id, body.as_ref()));
            ctx.request_repaint();
        });
        self.devices.sending = Some((d.name.clone(), back, rx));
    }

    /// A new profile with a layout of the device's size, open in the editor.
    fn new_device_layout(&mut self, name: &str, device: Device) {
        let Some(dir) = profiles::folder() else {
            return;
        };
        let name = profiles::clean(name).unwrap_or_else(|| "Phone".into());
        let name = profiles::free(&dir, &name);
        let layout = Layout::for_device(device);
        if let Err(e) = profiles::write(&dir, &name, &layout) {
            self.toast = Some((e.to_string(), col::bad(), Instant::now()));
            return;
        }
        self.devices.open = false;
        self.use_profile(&name);
    }

    pub(crate) fn devices_window(&mut self, ctx: &egui::Context) {
        if crate::MOBILE || !self.devices.open {
            return;
        }
        let mut open = true;
        egui::Window::new(self.tr("devices"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new(self.tr("devices-hint")).color(col::muted()));
                ui.add_space(8.0);
                let room = (ui.ctx().content_rect().height() - 300.0).max(80.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .show(ui, |ui| self.device_list(ui));
                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    RichText::new(self.tr("devices-other"))
                        .color(col::muted())
                        .size(12.0),
                );
                ui.horizontal(|ui| {
                    for (text, phone, size) in SIZES {
                        let kind = self.tr(if phone {
                            "device-phone"
                        } else {
                            "device-tablet"
                        });
                        let name = format!("{kind} {text}");
                        let b = ui.button(format!("{}  {name}", glyph(phone)));
                        if b.clicked() {
                            let device = Device {
                                phone,
                                size,
                                ..Default::default()
                            };
                            self.new_device_layout(&kind, device);
                        }
                    }
                });
            });
        if !open {
            self.devices.open = false;
        }
    }

    fn device_list(&mut self, ui: &mut egui::Ui) {
        if self.devices.list.is_empty() {
            let key = if self.devices.old {
                "devices-old-scmon"
            } else {
                "devices-none"
            };
            ui.label(self.tr(key));
        }
        for d in self.devices.list.clone() {
            sc_ui::boxed(ui, 4, egui::Margin::symmetric(10, 8), |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(kind_glyph(d.kind))
                            .size(20.0)
                            .color(col::text()),
                    );
                    ui.label(RichText::new(&d.name).color(col::text()).strong());
                    let [w, h] = d.size;
                    ui.label(RichText::new(format!("{w:.0} × {h:.0}")).color(col::muted()));
                    let (key, color) = if d.online {
                        ("device-online", col::ok())
                    } else {
                        ("device-offline", col::muted())
                    };
                    ui.label(RichText::new(self.tr(key)).color(color).size(12.0));
                });
                let shows = match &d.layout {
                    Some(l) => self.i18n.trf("device-shows", &[("name", l.clone().into())]),
                    None => self.tr("device-shows-own"),
                };
                ui.label(RichText::new(shows).color(col::muted()).size(12.0));
                ui.horizontal(|ui| {
                    let new = format!("{}  {}", icon::PLUS, self.tr("device-new"));
                    if is_mobile(&d) && ui.button(new).clicked() {
                        self.new_device_layout(&d.name, device_of(&d));
                    }
                    let free = self.devices.sending.is_none();
                    ui.add_enabled_ui(free, |ui| {
                        let send =
                            format!("{}  {}", icon::PAPER_PLANE_TILT, self.tr("device-send"));
                        ui.menu_button(send, |ui| self.send_menu(ui, &d));
                    });
                    let own = format!(
                        "{}  {}",
                        icon::ARROW_COUNTER_CLOCKWISE,
                        self.tr("device-own")
                    );
                    let can = free && d.layout.is_some();
                    // A computer has its own profiles to turn back to.
                    if is_mobile(&d) && ui.add_enabled(can, egui::Button::new(own)).clicked() {
                        self.send_layout(&d, None);
                    }
                });
            });
            ui.add_space(6.0);
        }
    }

    /// The profiles that can be sent to it: a phone or tablet takes those made for one.
    fn send_menu(&mut self, ui: &mut egui::Ui, d: &Dashboard) {
        let Some(dir) = profiles::folder() else {
            return;
        };
        self.read_profiles(&dir);
        let names: Vec<String> = self
            .profiles
            .0
            .iter()
            .filter(|p| p.1 == is_mobile(d))
            .map(|p| p.0.clone())
            .collect();
        if names.is_empty() {
            ui.label(RichText::new(self.tr("device-no-layouts")).color(col::muted()));
        }
        for name in names {
            if ui.button(&name).clicked() {
                if let Some(l) = profiles::read(&dir, &name) {
                    self.send_layout(d, Some((name, l)));
                }
                ui.close();
            }
        }
    }

    /// In the editor's tools: the device the layout is for, and sending it there.
    pub(crate) fn device_tools(&mut self, ui: &mut egui::Ui) {
        let Some(device) = self.settings.layout.device.clone() else {
            return;
        };
        let mut known = self.devices.list.clone();
        known.retain(is_mobile);
        let free = self.devices.sending.is_none();
        ui.add_enabled_ui(free, |ui| {
            let send = |s: &mut Self, d: &Dashboard| {
                let layout = (s.settings.profile.clone(), s.settings.layout.clone());
                s.send_layout(d, Some(layout));
            };
            if let Some(d) = known.iter().find(|d| d.id == device.id) {
                let args = [("name", d.name.clone().into())];
                let text = self.i18n.trf("device-send-to", &args);
                let text = format!("{}  {text}", icon::PAPER_PLANE_TILT);
                if ui.button(text).clicked() {
                    send(self, d);
                }
            } else if known.is_empty() {
                ui.label(
                    RichText::new(self.tr("devices-none"))
                        .color(col::muted())
                        .size(11.0),
                );
            } else {
                let text = format!("{}  {}", icon::PAPER_PLANE_TILT, self.tr("device-send"));
                ui.menu_button(text, |ui| {
                    for d in &known {
                        if ui
                            .button(format!("{}  {}", kind_glyph(d.kind), d.name))
                            .clicked()
                        {
                            send(self, d);
                            ui.close();
                        }
                    }
                });
            }
        });
    }

    /// The sizes of the known devices and the common ones, for the canvas in the editor; the one
    /// chosen.
    pub(crate) fn device_sizes(&mut self, ui: &mut egui::Ui, now: [f32; 2]) -> Option<[f32; 2]> {
        let mut chosen = None;
        let own = self
            .devices
            .list
            .iter()
            .filter(|d| is_mobile(d))
            .map(|d| (d.name.clone(), device_of(d)));
        let common = SIZES.iter().map(|(text, phone, size)| {
            let kind = self.tr(if *phone {
                "device-phone"
            } else {
                "device-tablet"
            });
            let device = Device {
                phone: *phone,
                size: *size,
                ..Default::default()
            };
            (format!("{kind} {text}"), device)
        });
        for (name, device) in own.chain(common).collect::<Vec<_>>() {
            let [w, h] = device.size;
            let text = format!("{}  {name}  {w:.0} × {h:.0}", glyph(device.phone));
            if ui.selectable_label(now == device.size, text).clicked() {
                chosen = Some(device.size);
                self.settings.layout.device = Some(device);
            }
        }
        chosen
    }

    // -------------------------------------------------------------- on the device

    /// Says that it is there, and takes the layout that was sent to it.
    fn follow_layout(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.devices.got {
            match rx.try_recv() {
                Ok(Ok((revision, layout))) => {
                    self.devices.got = None;
                    let name = layout.as_ref().map(|l| l.name.clone());
                    if revision != self.settings.device_layout {
                        self.settings.device_layout = revision;
                        let read = layout.and_then(|l| readable(l, crate::MOBILE));
                        match (crate::MOBILE, name, read) {
                            // One that cannot be read (of a newer version) is as none.
                            (true, _, l) => self.show_received(l.unwrap_or_default()),
                            (false, Some(name), Some(l)) => self.keep_received(&name, l),
                            (false, Some(name), None) => {
                                settings::save(&self.settings);
                                let args = [("name", name.into())];
                                let text = self.i18n.trf("device-unreadable", &args);
                                self.toast = Some((text, col::warn(), Instant::now()));
                            }
                            // Taken back: it keeps what it shows.
                            (false, None, _) => settings::save(&self.settings),
                        }
                    }
                }
                Ok(Err(e)) => {
                    self.devices.old = is_old(&e);
                    self.devices.got = None;
                }
                Err(TryRecvError::Disconnected) => self.devices.got = None,
                Err(TryRecvError::Empty) => return,
            }
        }
        let every = if self.devices.old { OLD } else { HELLO };
        // Not while the player changes the layout.
        let busy = self.editing || !self.live.connected;
        if busy || self.devices.told.is_some_and(|t| t.elapsed() < every) {
            return;
        }
        // The page's margins (app.rs) are no room for a layout.
        let room = ctx.content_rect().size() - vec2(8.0, 8.0);
        if crate::MOBILE && room.x < room.y || room.min_elem() < 100.0 {
            // On its way to landscape.
            return;
        }
        self.devices.told = Some(Instant::now());
        self.name_device();
        let hello = DashboardHello {
            name: crate::platform::device()
                .or_else(crate::platform::computer)
                .unwrap_or_default(),
            app: COPILOT.into(),
            kind: match (crate::MOBILE, crate::platform::phone()) {
                (false, _) => DashboardKind::Computer,
                (_, true) => DashboardKind::Phone,
                (_, false) => DashboardKind::Tablet,
            },
            size: [room.x.round(), room.y.round()],
        };
        let (id, have) = (self.settings.device_id.clone(), self.settings.device_layout);
        let (tx, rx) = mpsc::channel();
        let (client, ctx) = (self.client.clone(), ctx.clone());
        std::thread::spawn(move || {
            let answer = client.hello(&id, &hello).and_then(|d| {
                if d.revision == have || d.revision == 0 {
                    return Ok((d.revision, None));
                }
                let l: DashboardLayout = client.get(&format!("dashboards/{id}/layout"))?;
                Ok((l.revision, Some(l)))
            });
            let _ = tx.send(answer);
            ctx.request_repaint();
        });
        self.devices.got = Some(rx);
    }

    /// On a computer: a profile of its own from now on.
    fn keep_received(&mut self, sent: &str, mut layout: Layout) {
        let Some(dir) = profiles::folder() else {
            return;
        };
        // Where the windows are on the other computer says nothing here.
        for s in &mut layout.screens {
            (s.window, s.display) = (None, None);
        }
        for f in &mut layout.floating {
            f.window = None;
        }
        // The next version of one that came before takes its place.
        let name = self.settings.received.get(sent).cloned();
        let name = name.unwrap_or_else(|| {
            let name = profiles::clean(sent).unwrap_or_else(|| "Layout".into());
            profiles::free(&dir, &name)
        });
        settings::save(&self.settings);
        if let Err(e) = profiles::write(&dir, &name, &layout) {
            self.toast = Some((e.to_string(), col::bad(), Instant::now()));
            return;
        }
        self.settings.received_renamed(&name, None);
        self.settings
            .received
            .insert(sent.to_string(), name.clone());
        self.use_profile(&name);
        let args = [("name", name.into())];
        let text = self.i18n.trf("device-new-profile", &args);
        self.toast = Some((text, col::ok(), Instant::now()));
    }

    fn show_received(&mut self, layout: Layout) {
        let own = layout.device.is_none();
        self.take_layout(layout);
        self.devices.controls = false;
        settings::save(&self.settings);
        let key = if own {
            "device-own-now"
        } else {
            "device-new-now"
        };
        self.toast = Some((self.tr(key), col::ok(), Instant::now()));
    }

    /// In the device's settings: its own layout again.
    pub(crate) fn own_layout_button(&mut self, ui: &mut egui::Ui) {
        if self.settings.layout.device.is_none() {
            return;
        }
        let text = format!(
            "{}  {}",
            icon::ARROW_COUNTER_CLOCKWISE,
            self.tr("device-own-back")
        );
        if ui.button(text).clicked() {
            let (client, id) = (self.client.clone(), self.settings.device_id.clone());
            let ctx = ui.ctx().clone();
            let (tx, rx) = mpsc::channel();
            // The answer says that there is no layout (any more): the same way as from ScMon.
            std::thread::spawn(move || {
                let _ = tx.send(client.send_layout(&id, None).map(|d| (d.revision, None)));
                ctx.request_repaint();
            });
            self.devices.got = Some(rx);
            self.show_settings = false;
        }
    }
}

fn is_mobile(d: &Dashboard) -> bool {
    matches!(d.kind, DashboardKind::Phone | DashboardKind::Tablet)
}

fn kind_glyph(kind: DashboardKind) -> &'static str {
    match kind {
        DashboardKind::Computer => icon::DESKTOP,
        DashboardKind::Tablet => icon::DEVICE_TABLET,
        _ => icon::DEVICE_MOBILE,
    }
}

fn is_phone(d: &Dashboard) -> bool {
    d.kind == DashboardKind::Phone
}

fn device_of(d: &Dashboard) -> Device {
    Device {
        id: d.id.clone(),
        name: d.name.clone(),
        phone: is_phone(d),
        size: d.size,
    }
}

/// The layout that was sent, if this app can read it and it is of its kind: one for a phone or
/// tablet there (`mobile`), a computer's here.
fn readable(sent: DashboardLayout, mobile: bool) -> Option<Layout> {
    let mut l = serde_json::from_value::<Layout>(sent.layout).ok()?;
    if l.device.is_some() != mobile {
        return None;
    }
    l.normalize();
    Some(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_sent_is_the_one_shown() {
        for (_, phone, size) in SIZES {
            let l = Layout::for_device(Device {
                phone,
                size,
                ..Default::default()
            });
            let sent = DashboardLayout {
                revision: 5,
                layout: serde_json::to_value(&l).unwrap(),
                ..Default::default()
            };
            assert_eq!(readable(sent.clone(), true), Some(l));
            assert_eq!(readable(sent, false), None, "not for a computer");
        }
        let bad = DashboardLayout {
            layout: serde_json::json!({"screens": 3}),
            ..Default::default()
        };
        assert_eq!(readable(bad, false), None);
        let own = DashboardLayout {
            layout: serde_json::to_value(Layout::default()).unwrap(),
            ..Default::default()
        };
        assert!(readable(own.clone(), false).is_some());
        assert_eq!(readable(own, true), None, "not for a phone");
    }
}
