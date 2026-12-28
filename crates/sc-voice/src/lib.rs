//! The spoken messages: ready-made clips in a female and a male voice (assets, made by
//! tools/voice), clean in a human ship and half synthetic in an alien one, or the user's own
//! from a `sounds` folder. One line at a time, the most urgent. ScMon speaks on its computer,
//! ScCoPilot on another one or a phone.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use scmon_model::Message;

mod platform;

pub use platform::{Player, SOUND};

/// Who speaks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Speaker {
    pub male: bool,
    /// The computer of an alien ship.
    pub alien: bool,
}

macro_rules! clip {
    ($name:literal) => {
        [
            clip!("female/human/", $name),
            clip!("female/alien/", $name),
            clip!("male/human/", $name),
            clip!("male/alien/", $name),
        ]
    };
    ($dir:literal, $name:literal) => {
        include_bytes!(concat!("../assets/", $dir, $name, ".wav")).as_slice()
    };
}

/// Said over whatever else is being said.
fn cuts_in(m: Message) -> bool {
    matches!(m, Message::PullUp | Message::Missile)
}

/// Seconds from one callout to the next while it lasts; `None`: said once.
fn repeat_s(m: Message) -> Option<f64> {
    match m {
        Message::PullUp => Some(1.9),
        Message::Missile => Some(5.0),
        Message::Terrain | Message::TooLowTerrain => Some(4.0),
        Message::HullCritical | Message::ShieldsCritical => Some(15.0),
        Message::HullLow | Message::ShieldsLow | Message::Proximity => None,
    }
}

/// A message that goes and comes back is not said again sooner than this: shields come and go
/// in a fight.
fn quiet_s(m: Message) -> f64 {
    match m {
        Message::PullUp | Message::Missile | Message::Terrain | Message::TooLowTerrain => 0.0,
        _ => 10.0,
    }
}

/// The built-in clips: female, then male, each human and alien.
fn clips(m: Message) -> [&'static [u8]; 4] {
    match m {
        Message::PullUp => clip!("pull_up"),
        Message::Missile => clip!("missile"),
        Message::Terrain => clip!("terrain"),
        Message::TooLowTerrain => clip!("too_low_terrain"),
        Message::HullCritical => clip!("hull_critical"),
        Message::ShieldsCritical => clip!("shields_critical"),
        Message::HullLow => clip!("hull_low"),
        Message::ShieldsLow => clip!("shields_low"),
        Message::Proximity => clip!("proximity"),
    }
}

fn built_in(m: Message, who: Speaker) -> &'static [u8] {
    clips(m)[usize::from(who.male) * 2 + usize::from(who.alien)]
}

/// How long it takes to say, s.
fn seconds(m: Message, who: Speaker) -> f64 {
    pcm(built_in(m, who)).map_or(1.5, |(rate, data)| {
        data.len() as f64 / 2.0 / f64::from(rate)
    })
}

/// Sample rate and samples of one of our clips (16-bit mono).
pub fn pcm(wav: &[u8]) -> Option<(u32, &[u8])> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(wav.get(at..at + 4)?.try_into().ok()?));
    let mut at = 12;
    let mut rate = None;
    loop {
        let len = u32_at(at + 4)? as usize;
        match wav.get(at..at + 4)? {
            b"fmt " => rate = u32_at(at + 12),
            b"data" => return Some((rate?, wav.get(at + 8..at + 8 + len)?)),
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
}

/// How long any wav file plays, s.
fn wav_seconds(wav: &[u8]) -> Option<f64> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(wav.get(at..at + 4)?.try_into().ok()?));
    let mut at = 12;
    let mut bytes_per_s = None;
    loop {
        let len = u32_at(at + 4)? as usize;
        match wav.get(at..at + 4)? {
            b"fmt " => bytes_per_s = u32_at(at + 16).filter(|b| *b > 0),
            b"data" => {
                // Some writers leave the length open.
                let len = len.min(wav.len() - at - 8);
                return Some(len as f64 / f64::from(bytes_per_s?));
            }
            _ => {}
        }
        at = at.checked_add(8 + len + (len & 1))?;
    }
}

/// The user's own clip of a message, if there is one.
fn own_clip(dirs: &[PathBuf], m: Message) -> Option<PathBuf> {
    let name = format!("{}.wav", m.id());
    dirs.iter().map(|d| d.join(&name)).find(|p| p.is_file())
}

/// Decides what is said when.
#[derive(Debug, Default)]
pub struct Script {
    /// The messages of the last look that were said, and when each was said last.
    said: Vec<Message>,
    times: Vec<(Message, f64)>,
    /// What is being said, and until when.
    now: Option<(Message, f64)>,
    /// Where the user's own clips may be.
    dirs: Vec<PathBuf>,
}

impl Script {
    /// `dirs`: where the user's own clips may be.
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self {
            dirs,
            ..Self::default()
        }
    }

    /// The message to say now of those in force (`active`, the most urgent first). One waits for
    /// the end of another, but PULL UP and MISSILE cut into milder ones; during PULL UP nothing
    /// else is said.
    pub fn next(&mut self, t: f64, active: &[Message], who: Speaker) -> Option<Message> {
        // The milder message counts as said while the worse one lasts: getting better is no news.
        self.said
            .retain(|s| active.contains(s) || active.iter().any(|a| a.milder() == Some(*s)));
        let current = self.now.filter(|(_, end)| t < *end).map(|(m, _)| m);
        let next = active
            .iter()
            .copied()
            .filter(|m| *m == Message::PullUp || !active.contains(&Message::PullUp))
            .find(|m| self.due(t, *m, current))?;
        self.times.retain(|(m, _)| *m != next);
        self.times.push((next, t));
        for m in [Some(next), next.milder()].into_iter().flatten() {
            if !self.said.contains(&m) {
                self.said.push(m);
            }
        }
        let own = own_clip(&self.dirs, next).and_then(|p| std::fs::read(p).ok());
        let own_s = own.and_then(|wav| wav_seconds(&wav));
        self.now = Some((next, t + own_s.unwrap_or_else(|| seconds(next, who))));
        Some(next)
    }

    fn due(&self, t: f64, m: Message, current: Option<Message>) -> bool {
        let since = self
            .times
            .iter()
            .find(|(s, _)| *s == m)
            .map(|(_, at)| t - at);
        let new = !self.said.contains(&m);
        let due = if new {
            since.is_none_or(|s| s >= quiet_s(m))
        } else {
            // Not said itself: the worse one was.
            repeat_s(m).is_some_and(|r| since.is_none_or(|s| s >= r))
        };
        due && current.is_none_or(|c| new && cuts_in(m) && m.more_urgent(c))
    }
}

/// What makes the sound: at once, over the one before, without waiting for the end.
pub trait Play {
    /// A wav file of the user's; `false` when it cannot be played.
    fn file(&mut self, path: &Path) -> bool;
    /// One of the built-in clips.
    fn clip(&mut self, wav: &'static [u8]) -> bool;
}

/// The voice thread, with the player made on it: starts each line at once, over the one before.
pub fn speaker<P: Play>(
    dirs: Vec<PathBuf>,
    player: impl FnOnce() -> P + Send + 'static,
) -> Sender<(Message, Speaker)> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("voice".into())
        .spawn(move || speak(rx, &dirs, player()));
    tx
}

fn speak(rx: Receiver<(Message, Speaker)>, dirs: &[PathBuf], mut player: impl Play) {
    while let Ok((message, who)) = rx.recv() {
        let own = own_clip(dirs, message);
        if !own.is_some_and(|p| player.file(&p)) {
            let _ = player.clip(built_in(message, who));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_are_whole_and_short() {
        for l in Message::ALL {
            for (male, alien) in [(false, false), (false, true), (true, false), (true, true)] {
                let who = Speaker { male, alien };
                let (rate, data) = pcm(built_in(l, who)).expect("a wav file");
                assert_eq!(rate, 24000);
                assert_eq!(data.len() % 2, 0);
                let s = seconds(l, who);
                assert_eq!(wav_seconds(built_in(l, who)), Some(s));
                assert!((0.8..3.2).contains(&s), "{l:?}: {s} s");
                if l == Message::PullUp {
                    assert!(Some(s) < repeat_s(l), "{s} s");
                }
            }
        }
        assert_eq!(pcm(b"RIFF"), None);
    }

    const WHO: Speaker = Speaker {
        male: false,
        alien: false,
    };

    /// Heard on this computer: `cargo test -p sc-voice voice_is_heard -- --ignored`.
    #[test]
    #[ignore = "makes sound"]
    #[cfg(windows)]
    fn voice_is_heard() {
        let mut player = Player;
        for alien in [false, true] {
            let who = Speaker { male: false, alien };
            let line = Message::HullLow;
            assert!(player.clip(built_in(line, who)));
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds(line, who)));
        }
    }

    /// What is said in `secs` from `from`, with the times.
    fn run(s: &mut Script, from: f64, secs: f64, active: &[Message]) -> Vec<(f64, Message)> {
        (0..(secs * 10.0) as u32)
            .map(|i| from + f64::from(i) / 10.0)
            .filter_map(|t| s.next(t, active, WHO).map(|m| (t, m)))
            .collect()
    }

    #[test]
    fn low_once_critical_again() {
        use Message::{HullCritical, HullLow};
        let mut s = Script::default();
        assert_eq!(run(&mut s, 0.0, 60.0, &[HullLow]), [(0.0, HullLow)]);
        assert_eq!(run(&mut s, 60.0, 31.0, &[HullCritical]).len(), 3);
        // Getting better is no news; falling again later is.
        assert_eq!(run(&mut s, 91.0, 5.0, &[HullLow]), []);
        assert_eq!(run(&mut s, 96.0, 1.0, &[]), []);
        assert_eq!(run(&mut s, 97.0, 5.0, &[HullLow]), [(97.0, HullLow)]);
    }

    #[test]
    fn shields_that_come_and_go_do_not_chatter() {
        let mut s = Script::default();
        let mut said = 0;
        for i in 0..20 {
            let t = f64::from(i);
            said += run(&mut s, t, 0.5, &[Message::ShieldsLow]).len();
            said += run(&mut s, t + 0.5, 0.5, &[]).len();
        }
        assert_eq!(said, 2);
    }

    #[test]
    fn pull_up_cuts_in_and_the_rest_waits() {
        use Message::{HullCritical, PullUp};
        let mut s = Script::default();
        assert_eq!(s.next(0.0, &[HullCritical], WHO), Some(HullCritical));
        let said = run(&mut s, 0.5, 20.0, &[PullUp, HullCritical]);
        assert_eq!(said[0], (0.5, PullUp));
        assert!(said.len() > 10 && said.iter().all(|(_, m)| *m == PullUp));
        // The ground is away: the hull again.
        let after = run(&mut s, 20.5, 3.0, &[HullCritical]);
        assert_eq!(after.len(), 1);
    }

    #[test]
    fn pull_up_cuts_into_missile_and_not_the_other_way() {
        use Message::{Missile, PullUp, Terrain};
        let mut s = Script::default();
        assert_eq!(s.next(0.0, &[Terrain], WHO), Some(Terrain));
        assert_eq!(s.next(0.2, &[Missile, Terrain], WHO), Some(Missile));
        assert_eq!(s.next(0.4, &[PullUp, Missile], WHO), Some(PullUp));
        let said = run(&mut s, 0.5, 10.0, &[PullUp, Missile]);
        assert!(said.iter().all(|(_, m)| *m == PullUp));
        assert_eq!(run(&mut s, 10.5, 2.0, &[Missile]).len(), 1);
    }

    #[test]
    fn a_long_clip_of_ones_own_is_heard_to_its_end() {
        let dir = std::env::temp_dir().join(format!("sccopilot-voice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 3 s of 8-bit mono silence at 8 kHz.
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        for n in [8000u32, 8000] {
            wav.extend(n.to_le_bytes());
        }
        wav.extend(b"\x01\0\x08\0data");
        wav.extend(24000u32.to_le_bytes());
        wav.resize(wav.len() + 24000, 128);
        std::fs::write(dir.join("pull_up.wav"), &wav).unwrap();
        let mut s = Script {
            dirs: vec![dir.clone()],
            ..Script::default()
        };
        let said = run(&mut s, 0.0, 7.0, &[Message::PullUp]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(wav_seconds(&wav), Some(3.0));
        assert_eq!(said.len(), 3, "{said:?}");
    }

    #[test]
    fn one_after_another() {
        use Message::{HullLow, ShieldsCritical, Terrain};
        let mut s = Script::default();
        let said = run(&mut s, 0.0, 10.0, &[Terrain, ShieldsCritical, HullLow]);
        for pair in said.windows(2) {
            assert!(pair[1].0 >= pair[0].0 + seconds(pair[0].1, WHO), "{pair:?}");
        }
        for m in [Terrain, ShieldsCritical, HullLow] {
            assert!(said.iter().any(|(_, s)| *s == m), "{m:?} in {said:?}");
        }
    }
}
