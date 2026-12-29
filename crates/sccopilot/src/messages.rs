//! The messages of the displays (missile, terrain, hull...): ScMon finds them, and its settings
//! say which are shown and spoken; they come complete (`vehicle/messages`), and are only shown and
//! said here.
//!
//! They come by a stream of their own, so a phone, a tablet or a second computer can say them
//! whatever page is shown and while the window is minimized; on ScMon's computer it speaks
//! itself. A ScMon from before 0.4 does not know them ([`Messages::too_old`]).

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sc_voice::{Line, Script, Shelf, Speaker};
use scmon_client::{Client, Live, is_local};
use scmon_model::{ActiveMessage, Voice};

#[derive(Default)]
struct State {
    now: scmon_model::Messages,
    too_old: bool,
    stop: bool,
}

/// The thread that follows them; dropping this stops it.
pub struct Messages {
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Messages {
    /// Of the ScMon at `url`: said here only when this is not that one's own computer.
    pub fn start(client: &Client, url: &str, ctx: egui::Context) -> Self {
        let own = Self {
            state: Arc::default(),
        };
        let speaks = crate::platform::SOUND && (crate::MOBILE || !is_local(url));
        let (client, state) = (client.clone(), own.state.clone());
        let _ = std::thread::Builder::new()
            .name("messages".into())
            .spawn(move || watch(&client, &state, speaks, &ctx));
        own
    }

    /// The messages to show, the most urgent first.
    pub fn shown(&self) -> Vec<ActiveMessage> {
        let mut list = lock(&self.state).now.active.clone();
        list.retain(|m| !m.overlay_only);
        list
    }

    /// The message being tried out in ScMon's settings.
    pub fn test(&self) -> Option<ActiveMessage> {
        let test = lock(&self.state).now.test.clone();
        test.filter(|m| !m.overlay_only)
    }

    /// This ScMon does not send messages yet, or as the first 0.4 alphas did: there is none to
    /// show, whatever happens.
    pub fn too_old(&self) -> bool {
        lock(&self.state).too_old
    }
}

impl Drop for Messages {
    fn drop(&mut self) {
        lock(&self.state).stop = true;
    }
}

/// A line's recording as ScMon has it; `None`: the same as ours.
type Answer = (Line, Result<Option<Vec<u8>>, scmon_client::Error>);

/// Has each recording compared with ScMon's when it is first to be said: only what differs is
/// sent, and only what is said is kept, in memory.
struct Clips {
    shelf: Shelf,
    /// ScMon's recordings and the speaker these answers are for.
    of: Option<(String, Speaker)>,
    /// When each clip was asked for.
    asked: HashMap<String, Instant>,
    /// The clips that were answered, and whether well.
    known: HashMap<String, bool>,
    answers: (Sender<Answer>, Receiver<Answer>),
}

impl Clips {
    /// A line does not wait longer for its recording: then the built-in one is heard.
    const WAIT: Duration = Duration::from_millis(400);
    /// After a failure, this long until ScMon is asked again.
    const AGAIN: Duration = Duration::from_secs(30);

    fn new(shelf: Shelf) -> Self {
        Self {
            shelf,
            of: None,
            asked: HashMap::new(),
            known: HashMap::new(),
            answers: mpsc::channel(),
        }
    }

    /// Lets go of the recordings when ScMon's changed (`mark`) or someone else speaks.
    fn follow(&mut self, mark: &str, who: Speaker) {
        if !self
            .of
            .as_ref()
            .is_some_and(|(m, w)| m == mark && *w == who)
        {
            self.of = Some((mark.to_string(), who));
            self.asked.clear();
            self.known.clear();
            // An answer still on its way is for the old ones: nobody takes it.
            self.answers = mpsc::channel();
            self.shelf.clear();
        }
    }

    /// Asks for the recordings of these lines that are not known yet.
    fn ask(&mut self, client: &Client, lines: impl Iterator<Item = Line>) {
        for (line, answer) in self.answers.1.try_iter() {
            let good = match answer {
                Ok(Some(wav)) => self.shelf.put(&line, wav),
                Ok(None) => true,
                Err(_) => false,
            };
            self.known.insert(line.clip().to_string(), good);
        }
        for line in lines.filter(|l| self.shelf.wants(l)) {
            let since = self.asked.get(line.clip()).map(Instant::elapsed);
            match (self.known.get(line.clip()), since) {
                (Some(true), _) | (None, Some(_)) => {}
                (Some(false), Some(s)) if s < Self::AGAIN => {}
                _ => {
                    self.asked.insert(line.clip().to_string(), Instant::now());
                    let (client, tx) = (client.clone(), self.answers.0.clone());
                    let asking = std::thread::Builder::new().name("clip".into());
                    let _ = asking.spawn(move || {
                        let answer = fetch(&client, &line);
                        let _ = tx.send((line, answer));
                    });
                }
            }
        }
    }

    /// Whether a line can be said now: its recording is known, or was waited for long enough.
    /// One that failed is asked for again without waiting.
    fn ready(&self, line: &Line) -> bool {
        !self.shelf.wants(line)
            || self.known.contains_key(line.clip())
            || self
                .asked
                .get(line.clip())
                .is_none_or(|at| at.elapsed() > Self::WAIT)
    }
}

/// ScMon's recording of a line, when it is another one than ours.
fn fetch(client: &Client, line: &Line) -> Result<Option<Vec<u8>>, scmon_client::Error> {
    let who = line.who();
    let voice = if who.male { "male" } else { "female" };
    let clip = line.clip();
    let path = format!(
        "vehicle/messages/clips/{clip}?voice={voice}&alien={}",
        who.alien
    );
    let have = sc_voice::built_in_tag(line);
    client.file(&path, have.as_deref(), sc_voice::MAX_CLIP)
}

fn watch(client: &Client, state: &Mutex<State>, speaks: bool, ctx: &egui::Context) {
    const NAME: &str = "vehicle/messages";
    let shelf = Shelf::new(crate::settings::sound_dirs());
    let mut clips = Clips::new(shelf.clone());
    // A message tried out, until it is said.
    let mut trial = None;
    let speaker = sc_voice::speaker(shelf.clone(), crate::platform::Player::default);
    let mut live = Live::start(client, &[NAME], 20.0, || {});
    let start = Instant::now();
    let mut script = Script::new(shelf.clone());
    loop {
        std::thread::sleep(Duration::from_millis(50));
        live.drain();
        let sent: Option<scmon_model::Messages> = live.data(NAME);
        // It refuses a stream of a resource it does not know.
        let too_old = live.refused == Some(400)
            || sent.is_none() && live.data::<serde_json::Value>(NAME).is_some();
        let now = sent.unwrap_or_default();
        let (tested, changed) = {
            let mut s = lock(state);
            if s.stop {
                return;
            }
            let tested = now.test.clone().filter(|_| s.now.test != now.test);
            let changed = s.now != now || s.too_old != too_old;
            s.now = now.clone();
            s.too_old = too_old;
            (tested, changed)
        };
        if changed {
            ctx.request_repaint();
        }
        let Some(how) = now.speaking.as_ref().filter(|_| speaks) else {
            script = Script::new(shelf.clone());
            continue;
        };
        let male = how.voice == Voice::Male;
        let who = Speaker {
            male,
            alien: how.alien,
        };
        clips.follow(&how.clips, who);
        trial = tested.and_then(|m| Line::of(&m, who)).or(trial);
        let lines = now.active.iter().filter_map(|m| Line::of(m, who));
        // An older ScMon has none to give.
        if !how.clips.is_empty() {
            clips.ask(client, lines.chain(trial.clone()));
        }
        if let Some(line) = trial.take_if(|l| clips.ready(l)) {
            let _ = speaker.send(line);
        }
        // Only the line that is next waits for its recording, not PULL UP for another one's.
        let mut then = script.clone();
        let line = then.next(start.elapsed().as_secs_f64(), &now.active, who);
        if line.as_ref().is_none_or(|l| clips.ready(l)) {
            script = then;
            if let Some(line) = line {
                let _ = speaker.send(line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scmon_model::Message;

    #[test]
    fn a_line_waits_only_for_its_own_recording() {
        let who = Speaker::default();
        let line = |m| Line::of(&ActiveMessage::new(m), who).unwrap();
        let (hit, pull_up) = (line(Message::Hit), line(Message::PullUp));
        let mut clips = Clips::new(Shelf::default());
        clips.follow("a", who);
        clips.known.insert("pull_up".into(), true);
        clips.asked.insert("hit".into(), Instant::now());
        assert!(clips.ready(&pull_up) && !clips.ready(&hit));
        // It failed: the built-in one, also while it is asked for again.
        clips.known.insert("hit".into(), false);
        assert!(clips.ready(&hit));
    }

    /// Against a running ScMon with a `hit.wav` of its own: `SCMON_URL=http://127.0.0.1:8740
    /// cargo test -p sccopilot recordings_of_a_running -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a running ScMon"]
    fn recordings_of_a_running_scmon() {
        let url = std::env::var("SCMON_URL").expect("SCMON_URL");
        let client = Client::new(&url, None, None);
        let shelf = Shelf::default();
        let mut clips = Clips::new(shelf.clone());
        let who = Speaker::default();
        clips.follow("a", who);
        for m in [Message::Hit, Message::PullUp] {
            let line = Line::of(&ActiveMessage::new(m), who).unwrap();
            let t = Instant::now();
            clips.ask(&client, std::iter::once(line.clone()));
            while !clips.ready(&line) {
                clips.ask(&client, std::iter::once(line.clone()));
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(t.elapsed() < Clips::WAIT);
            println!("{}: {:?}, sent {}", m.id(), t.elapsed(), shelf.bytes());
        }
        assert!(shelf.bytes() > 0);
        let none = client.file("vehicle/messages/clips/none", None, 9);
        assert!(matches!(
            none,
            Err(scmon_client::Error::Api { status: 404, .. })
        ));
        assert!(client.file("vehicle/messages/clips/hit", None, 9).is_err());
        clips.follow("b", who);
        assert_eq!(shelf.bytes(), 0);
    }
}
