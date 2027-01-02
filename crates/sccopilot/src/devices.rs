//! The dashboards that ScMon knows. This one tells it every few seconds that it is there, and how
//! large it is: a phone or tablet gets the screen that is made for it ([crate::sync]), and ScMon
//! opens the computer's screens with the main window. The editor asks for the phones and tablets,
//! to make a screen for one.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, vec2};
use scmon_client::Error;
use scmon_model::{COPILOT, Dashboard, DashboardHello, DashboardKind};

use crate::app::CoPilot;

/// How often the computer asks for the devices while it shows them.
const LIST: Duration = Duration::from_secs(2);
/// How often ScMon is told that this one is there.
const HELLO: Duration = Duration::from_secs(4);
/// The least time between two such words.
const AT_ONCE: Duration = Duration::from_millis(300);

/// Common sizes, for a device that is not at hand: the text, a phone, the room on it as
/// app.rs `fit_zoom` makes it.
const SIZES: [(&str, bool, [f32; 2]); 4] = [
    ("20:9", true, [1281.0, 572.0]),
    ("16:9", true, [1072.0, 599.0]),
    ("16:10", false, [1172.0, 729.0]),
    ("4:3", false, [1172.0, 877.0]),
];

#[derive(Default)]
pub struct Devices {
    list: Vec<Dashboard>,
    asked: Option<Instant>,
    asking: Option<Receiver<Result<Vec<Dashboard>, Error>>>,
    /// When ScMon was told last, and that the main window is there.
    told: Option<(Instant, bool)>,
    telling: Option<Receiver<Result<Dashboard, Error>>>,
    /// On a phone or tablet: the controls are open over the screen.
    pub controls: bool,
}

impl Devices {
    /// The phones and tablets: id, name, size.
    pub fn mobiles(&self) -> Vec<(String, String, [f32; 2])> {
        let all = self.list.iter().filter(|d| is_mobile(d));
        all.map(|d| (d.id.clone(), d.name.clone(), d.size))
            .collect()
    }
}

/// What a new screen for a phone or tablet can be made for: the name, a phone, the size.
pub fn templates(app: &CoPilot) -> Vec<(String, bool, [f32; 2])> {
    let known = app.devices.list.iter().filter(|d| is_mobile(d));
    let known = known.map(|d| (d.name.clone(), d.kind == DashboardKind::Phone, d.size));
    let common = SIZES.iter().map(|(text, phone, size)| {
        let key = if *phone {
            "device-phone"
        } else {
            "device-tablet"
        };
        (format!("{} {text}", app.tr(key)), *phone, *size)
    });
    known.chain(common).collect()
}

fn is_mobile(d: &Dashboard) -> bool {
    d.app == COPILOT && matches!(d.kind, DashboardKind::Phone | DashboardKind::Tablet)
}

impl CoPilot {
    /// The answers of ScMon, and the next question while the editor is open.
    pub(crate) fn poll_devices(&mut self, ctx: &egui::Context) {
        self.say_hello(ctx);
        if let Some(rx) = &self.devices.asking {
            match rx.try_recv() {
                Ok(answer) => {
                    if let Ok(list) = answer {
                        self.devices.list = list;
                    }
                    self.devices.asking = None;
                }
                Err(TryRecvError::Disconnected) => self.devices.asking = None,
                Err(TryRecvError::Empty) => return,
            }
        }
        let wanted = self.editing && !crate::MOBILE && self.live.connected;
        if !wanted || self.devices.asked.is_some_and(|t| t.elapsed() < LIST) {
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

    fn say_hello(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.devices.telling {
            if matches!(rx.try_recv(), Err(TryRecvError::Empty)) {
                return;
            }
            self.devices.telling = None;
        }
        if !self.live.connected {
            // Connected again: at once.
            self.devices.told = None;
            return;
        }
        let window = !crate::MOBILE && !self.presence.hidden && self.presence.ends.is_none();
        if let Some((at, was)) = self.devices.told {
            let pause = if was == window { HELLO } else { AT_ONCE };
            if at.elapsed() < pause {
                return;
            }
        }
        // The page's margins (app.rs) are no room for a layout.
        let room = ctx.content_rect().size() - vec2(8.0, 8.0);
        if crate::MOBILE && room.x < room.y || room.min_elem() < 100.0 {
            // On its way to landscape.
            return;
        }
        self.devices.told = Some((Instant::now(), window));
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
            window,
        };
        let id = self.settings.device_id.clone();
        let (tx, rx) = mpsc::channel();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let _ = tx.send(client.hello(&id, &hello));
        });
        self.devices.telling = Some(rx);
    }
}
