//! The messages of the displays (missile, terrain, hull...): ScMon finds them, and its settings
//! say which are shown and where they begin (`vehicle/messages`).
//!
//! They come by a stream of their own, so a phone, a tablet or a second computer can say them
//! whatever page is shown and while the window is minimized; on ScMon's computer it speaks
//! itself. A ScMon from before 0.4 does not know them ([`Messages::too_old`]).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sc_voice::{Script, Speaker};
use scmon_client::{Client, Live, is_local};
use scmon_model::{Message, Vehicle, Voice};

use crate::settings::Settings;

/// A message in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub message: Message,
    pub flashing: bool,
}

#[derive(Default)]
struct State {
    now: scmon_model::Messages,
    too_old: bool,
    /// Said here.
    sound: bool,
    voice: Voice,
    /// To say once.
    say: Option<(Message, Speaker)>,
    stop: bool,
}

/// The thread that follows them; dropping this stops it.
pub struct Messages {
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether this device can say what the ScMon at `url` finds: not on that one's own computer.
pub fn can_speak(url: &str) -> bool {
    crate::platform::SOUND && (crate::MOBILE || !is_local(url))
}

impl Messages {
    pub fn start(client: &Client, settings: &Settings, ctx: egui::Context) -> Self {
        let own = Self {
            state: Arc::default(),
        };
        own.apply(settings);
        let (client, state) = (client.clone(), own.state.clone());
        let _ = std::thread::Builder::new()
            .name("messages".into())
            .spawn(move || watch(&client, &state, &ctx));
        own
    }

    /// Takes over the user's choice.
    pub fn apply(&self, s: &Settings) {
        let mut state = lock(&self.state);
        state.sound = s.sound && can_speak(&s.url);
        state.voice = s.voice;
    }

    /// The messages to show, the most urgent first.
    pub fn shown(&self) -> Vec<Shown> {
        let s = lock(&self.state);
        let shown = |m: &scmon_model::ActiveMessage| Shown {
            message: m.message,
            flashing: m.flashing,
        };
        s.now.active.iter().map(shown).collect()
    }

    /// The message being tried out in ScMon's settings.
    pub fn test(&self) -> Option<Message> {
        lock(&self.state).now.test
    }

    /// This ScMon does not find messages yet: there is none to show, whatever happens.
    pub fn too_old(&self) -> bool {
        lock(&self.state).too_old
    }

    /// Says one message, to hear the voice.
    pub fn say(&self, voice: Voice) {
        let male = voice == Voice::Male;
        let who = Speaker { male, alien: false };
        lock(&self.state).say = Some((Message::HullLow, who));
    }
}

impl Drop for Messages {
    fn drop(&mut self) {
        lock(&self.state).stop = true;
    }
}

fn watch(client: &Client, state: &Mutex<State>, ctx: &egui::Context) {
    let dirs = crate::settings::sound_dirs();
    let speaker = sc_voice::speaker(dirs.clone(), crate::platform::Player::default);
    let mut live = Live::start(client, &["vehicle/messages", "vehicle"], 20.0, || {});
    let start = Instant::now();
    let mut script = Script::new(dirs.clone());
    loop {
        std::thread::sleep(Duration::from_millis(50));
        live.drain();
        let now: scmon_model::Messages = live.data("vehicle/messages").unwrap_or_default();
        // It refuses a stream of a resource it does not know.
        let too_old = live.refused == Some(400);
        let (sound, voice, say, tested, changed) = {
            let mut s = lock(state);
            if s.stop {
                return;
            }
            let tested = now.test.filter(|_| s.now.test != now.test);
            let changed = s.now != now || s.too_old != too_old;
            s.now = now.clone();
            s.too_old = too_old;
            (s.sound, s.voice, s.say.take(), tested, changed)
        };
        if changed {
            ctx.request_repaint();
        }
        if let Some(line) = say {
            let _ = speaker.send(line);
        }
        if !sound {
            script = Script::new(dirs.clone());
            continue;
        }
        let male = voice == Voice::Male;
        if let Some(m) = tested {
            let _ = speaker.send((m, Speaker { male, alien: false }));
        }
        let alien = live
            .data::<Vehicle>("vehicle")
            .is_some_and(|v| crate::skin::alien(&v.manufacturer, &v.class_name));
        let spoken: Vec<Message> = now
            .active
            .iter()
            .filter(|m| m.spoken)
            .map(|m| m.message)
            .collect();
        let who = Speaker { male, alien };
        if let Some(m) = script.next(start.elapsed().as_secs_f64(), &spoken, who) {
            let _ = speaker.send((m, who));
        }
    }
}
