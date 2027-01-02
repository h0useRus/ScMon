//! The spoken messages: ready-made clips in a female and a male voice (assets, made by
//! tools/voice), clean in a human ship and half synthetic in an alien one, or the user's own
//! from a `sounds` folder. One line at a time, the most urgent. ScMon speaks on its computer,
//! ScCoPilot on another one or a phone. What is said when comes with each message (`Speech`):
//! only the clips are here, and tones for a message that has none.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use scmon_model::{ActiveMessage, MessageStyle, Speech};

mod platform;
mod shelf;

pub use platform::{Player, SOUND};
pub use shelf::{MAX_CLIP, Shelf, built_in_tag, offered, own_mark, tag};

/// Who speaks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Speaker {
    pub male: bool,
    /// The computer of an alien ship.
    pub alien: bool,
}

macro_rules! clip {
    // On foot no ship speaks: the human voice, whatever ship was left.
    (human $name:literal) => {
        [
            clip!("female/human/", $name),
            clip!("female/human/", $name),
            clip!("male/human/", $name),
            clip!("male/human/", $name),
        ]
    };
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

/// One thing to say.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Line {
    clip: String,
    style: MessageStyle,
    who: Speaker,
    /// Percent, 100: as recorded.
    volume: u8,
}

impl Line {
    /// The same, as loud as told (percent, 100: as recorded).
    pub fn at_volume(self, volume: u8) -> Self {
        Self { volume, ..self }
    }

    pub fn who(&self) -> Speaker {
        self.who
    }

    /// Its recording's name.
    pub fn clip(&self) -> &str {
        &self.clip
    }

    /// How `who` says a message; `None` for one that is only shown.
    pub fn of(m: &ActiveMessage, who: Speaker) -> Option<Self> {
        Some(Self {
            clip: m.speech.as_ref()?.clip.clone(),
            style: m.style,
            who,
            volume: 100,
        })
    }
}

/// The built-in clips of a name: female, then male, each human and alien.
fn clips(name: &str) -> Option<[&'static [u8]; 4]> {
    Some(match name {
        "pull_up" => clip!("pull_up"),
        "missile" => clip!("missile"),
        "terrain" => clip!("terrain"),
        "too_low_terrain" => clip!("too_low_terrain"),
        "hull_critical" => clip!("hull_critical"),
        "shields_critical" => clip!("shields_critical"),
        "hit" => clip!("hit"),
        "fuel_critical" => clip!("fuel_critical"),
        "hull_low" => clip!("hull_low"),
        "shields_low" => clip!("shields_low"),
        "proximity" => clip!("proximity"),
        "power" => clip!("power"),
        "thrusters" => clip!("thrusters"),
        "shield_generator" => clip!("shield_generator"),
        "weapons" => clip!("weapons"),
        "cooling" => clip!("cooling"),
        "radar" => clip!("radar"),
        "quantum_drive" => clip!("quantum_drive"),
        "fuel_low" => clip!("fuel_low"),
        "boost_low" => clip!("boost_low"),
        "quantum_interrupted" => clip!("quantum_interrupted"),
        "quantum_arrived" => clip!("quantum_arrived"),
        "contract" => clip!("contract"),
        "objective" => clip!("objective"),
        "health_low" => clip!(human "health_low"),
        "health_critical" => clip!(human "health_critical"),
        "bleeding" => clip!(human "bleeding"),
        "hydration_low" => clip!(human "hydration_low"),
        "hydration_critical" => clip!(human "hydration_critical"),
        "nutrition_low" => clip!(human "nutrition_low"),
        "nutrition_critical" => clip!(human "nutrition_critical"),
        "radiation" => clip!(human "radiation"),
        // Only a sound: what the air is like is to be read.
        "air_bad" | "air_ok" => [clip!("tones/", "notice"); 4],
        _ => return None,
    })
}

/// What is said without a clip of the user's: ours, or the tones of the style.
fn built_in(l: &Line) -> &'static [u8] {
    match clips(&l.clip) {
        Some(c) => shelf::pick(c, l.who),
        None => match l.style {
            MessageStyle::Warning => clip!("tones/", "warning"),
            MessageStyle::Caution => clip!("tones/", "caution"),
            MessageStyle::Notice => clip!("tones/", "notice"),
        },
    }
}

/// How long a clip of ours or ScMon's plays, s.
fn seconds(wav: &[u8]) -> f64 {
    pcm(wav).map_or(1.5, |(rate, data)| {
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

/// The user's own clip of that name, if there is one. The name may come over the network: only a
/// plain one is looked for.
fn own_clip(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    if name.is_empty() || !name.chars().all(plain) {
        return None;
    }
    let name = format!("{name}.wav");
    dirs.iter().map(|d| d.join(&name)).find(|p| p.is_file())
}

/// Decides what is said when. A copy tells what would be said.
#[derive(Debug, Clone, Default)]
pub struct Script {
    /// The messages (their ids) of the last look that were said, and when each was said last.
    said: Vec<String>,
    times: Vec<(String, f64)>,
    /// How much worse (`ActiveMessage::worse`) each was when it was said last.
    worse: Vec<(String, u32)>,
    /// How urgent what is being said is, and until when.
    now: Option<(u8, f64)>,
    shelf: Shelf,
}

impl Script {
    pub fn new(shelf: Shelf) -> Self {
        Self {
            shelf,
            ..Self::default()
        }
    }

    /// What to say now of the messages in force (`active`, the most urgent first). One waits for
    /// the end of another, but some cut into milder ones, and while one that is said alone lasts
    /// (PULL UP) nothing else is.
    pub fn next(&mut self, t: f64, active: &[ActiveMessage], who: Speaker) -> Option<Line> {
        let spoken: Vec<(&ActiveMessage, &Speech)> = active
            .iter()
            .filter_map(|m| Some((m, m.speech.as_ref()?)))
            .collect();
        // The milder message counts as said while the worse one lasts: getting better is no news.
        self.said.retain(|s| {
            spoken
                .iter()
                .any(|(m, how)| m.id == *s || how.covers.as_ref() == Some(s))
        });
        let current = self.now.filter(|(_, end)| t < *end).map(|(u, _)| u);
        let alone = spoken.iter().any(|(_, how)| how.alone);
        let (next, how) = *spoken
            .iter()
            .filter(|(_, how)| how.alone || !alone)
            .find(|(m, how)| self.due(t, m, how, current))?;
        self.times.retain(|(id, _)| *id != next.id);
        self.times.push((next.id.clone(), t));
        self.worse.retain(|(id, _)| *id != next.id);
        self.worse.push((next.id.clone(), next.worse));
        for id in [Some(&next.id), how.covers.as_ref()].into_iter().flatten() {
            if !self.said.contains(id) {
                self.said.push(id.clone());
            }
        }
        let line = Line::of(next, who)?;
        let own = self.shelf.own(&line).and_then(|p| std::fs::read(p).ok());
        let own_s = own.and_then(|wav| wav_seconds(&wav));
        self.now = Some((
            next.urgency,
            t + own_s.unwrap_or_else(|| seconds(&self.shelf.wav(&line))),
        ));
        Some(line)
    }

    fn due(&self, t: f64, m: &ActiveMessage, how: &Speech, current: Option<u8>) -> bool {
        let since = self
            .times
            .iter()
            .find(|(id, _)| *id == m.id)
            .map(|(_, at)| t - at);
        let new = !self.said.contains(&m.id);
        let due = if new {
            since.is_none_or(|s| s >= how.quiet_s)
        } else {
            let said = self.worse.iter().find(|(id, _)| *id == m.id);
            // Not said itself: the worse one was.
            how.repeat_s
                .is_some_and(|r| since.is_none_or(|s| s >= r.max(1.0)))
                || said.is_some_and(|(_, worse)| m.worse > *worse)
        };
        due && current.is_none_or(|c| new && how.cuts_in && m.urgency < c)
    }
}

/// What makes the sound: at once, over the one before, without waiting for the end.
pub trait Play {
    /// A wav file of the user's; `false` when it cannot be played.
    fn file(&mut self, path: &Path) -> bool;
    /// A clip of ours or ScMon's: 16-bit mono.
    fn clip(&mut self, wav: Arc<[u8]>) -> bool;
}

/// The voice thread, with the player made on it: starts each line at once, over the one before.
pub fn speaker<P: Play>(shelf: Shelf, player: impl FnOnce() -> P + Send + 'static) -> Sender<Line> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("voice".into())
        .spawn(move || speak(rx, &shelf, player()));
    tx
}

fn speak(rx: Receiver<Line>, shelf: &Shelf, mut player: impl Play) {
    while let Ok(line) = rx.recv() {
        let volume = line.volume;
        let own = shelf.own(&line);
        let said = own.is_some_and(|p| {
            if volume >= 100 {
                return player.file(&p);
            }
            // One of an unknown kind cannot be made quieter: ours instead, not a loud one.
            shelf::read_own(&p).is_some_and(|wav| player.clip(quieter(&wav, volume)))
        });
        if !said {
            let wav = shelf.wav(&line);
            let _ = player.clip(if volume >= 100 {
                wav
            } else {
                quieter(&wav, volume)
            });
        }
    }
}

/// A clip (16-bit mono) at `volume` percent. Squared: half the way is heard as about half as loud.
fn quieter(wav: &[u8], volume: u8) -> Arc<[u8]> {
    let gain = (f32::from(volume.min(100)) / 100.0).powi(2);
    let mut out = wav.to_vec();
    if let Some((_, data)) = pcm(wav) {
        let start = data.as_ptr() as usize - wav.as_ptr() as usize;
        for s in out[start..start + data.len()].as_chunks_mut().0 {
            *s = ((f32::from(i16::from_le_bytes(*s)) * gain) as i16).to_le_bytes();
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use scmon_model::Message;

    fn line(m: Message, who: Speaker) -> Line {
        Line::of(&ActiveMessage::new(m), who).unwrap()
    }

    #[test]
    fn clips_are_whole_and_short() {
        for l in Message::ALL {
            for (male, alien) in [(false, false), (false, true), (true, false), (true, true)] {
                let who = Speaker { male, alien };
                let own = line(l, who);
                assert!(clips(&own.clip).is_some(), "{l:?} has no clips");
                let (rate, data) = pcm(built_in(&own)).expect("a wav file");
                assert_eq!(rate, 24000);
                assert_eq!(data.len() % 2, 0);
                let s = seconds(built_in(&own));
                assert_eq!(wav_seconds(built_in(&own)), Some(s));
                // Words take longer than a tone.
                let words = !matches!(l, Message::AirBad | Message::AirOk);
                let least = if words { 0.6 } else { 0.2 };
                assert!((least..3.2).contains(&s), "{l:?}: {s} s");
                if l == Message::PullUp {
                    assert!(s < 1.85, "{s} s");
                }
            }
        }
        assert_eq!(pcm(b"RIFF"), None);
    }

    /// Notes what it is given instead of playing it.
    #[derive(Clone, Default)]
    struct Heard(Arc<std::sync::Mutex<Vec<Arc<[u8]>>>>);

    impl Play for Heard {
        fn file(&mut self, _: &Path) -> bool {
            self.0.lock().unwrap().push(Arc::from(&b"file"[..]));
            true
        }

        fn clip(&mut self, wav: Arc<[u8]>) -> bool {
            self.0.lock().unwrap().push(wav);
            true
        }
    }

    fn peak(wav: &[u8]) -> i32 {
        let (_, data) = pcm(wav).unwrap();
        let samples = data.as_chunks().0.iter();
        let loud = samples.map(|s| i32::from(i16::from_le_bytes(*s)).abs());
        loud.max().unwrap()
    }

    #[test]
    fn as_loud_as_told() {
        let dir = std::env::temp_dir().join(format!("sc-voice-volume-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (hull, own) = (line(Message::HullLow, WHO), line(Message::Hit, WHO));
        std::fs::write(dir.join("hit.wav"), built_in(&own)).unwrap();
        // Compressed (the tag of ADPCM): nobody here can make it quieter.
        let packed = line(Message::Power, WHO);
        let mut wav = built_in(&packed).to_vec();
        wav[20] = 2;
        std::fs::write(dir.join("power.wav"), wav).unwrap();
        let heard = Heard::default();
        let (tx, rx) = mpsc::channel();
        for (l, volume) in [
            (&hull, 100),
            (&hull, 50),
            (&hull, 0),
            (&own, 100),
            (&own, 50),
            (&packed, 100),
            (&packed, 50),
        ] {
            tx.send(l.clone().at_volume(volume)).unwrap();
        }
        drop(tx);
        speak(rx, &Shelf::new(vec![dir.clone()]), heard.clone());
        let _ = std::fs::remove_dir_all(&dir);
        let heard = heard.0.lock().unwrap();
        assert_eq!(&*heard[0], built_in(&hull), "untouched");
        assert_eq!(heard[1].len(), heard[0].len());
        assert!((peak(&heard[1]) - peak(&heard[0]) / 4).abs() <= 1);
        assert_eq!(peak(&heard[2]), 0);
        // A clip of the player's is played as it is, or made quieter too.
        assert_eq!(&*heard[3], b"file");
        assert!((peak(&heard[4]) - peak(built_in(&own)) / 4).abs() <= 1);
        assert_eq!(&*heard[5], b"file");
        assert!((peak(&heard[6]) - peak(built_in(&packed)) / 4).abs() <= 1);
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
        let mut player = Player::default();
        for alien in [false, true] {
            let who = Speaker { male: false, alien };
            let line = line(Message::HullLow, who);
            assert!(player.clip(built_in(&line).into()));
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds(built_in(&line))));
        }
    }

    fn next(s: &mut Script, t: f64, active: &[Message]) -> Option<Message> {
        let list: Vec<_> = active.iter().map(|m| ActiveMessage::new(*m)).collect();
        let said = s.next(t, &list, WHO)?;
        active.iter().copied().find(|m| m.id() == said.clip)
    }

    /// What is said in `secs` from `from`, with the times.
    fn run(s: &mut Script, from: f64, secs: f64, active: &[Message]) -> Vec<(f64, Message)> {
        (0..(secs * 10.0) as u32)
            .map(|i| from + f64::from(i) / 10.0)
            .filter_map(|t| next(s, t, active).map(|m| (t, m)))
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

    /// As the FAA has it (TSO-C151b).
    #[test]
    fn terrain_is_repeated_by_the_standard() {
        use Message::{PullUp, Terrain, TooLowTerrain};
        let times = |m| -> Vec<f64> {
            let said = run(&mut Script::default(), 0.0, 20.0, &[m]);
            said.iter().map(|(t, _)| *t).collect()
        };
        for pair in times(PullUp).windows(2) {
            assert!((1.4..=2.0).contains(&(pair[1] - pair[0])), "{pair:?}");
        }
        assert_eq!(times(Terrain), [0.0, 7.0, 14.0]);
        assert_eq!(times(TooLowTerrain), [0.0]);
    }

    #[test]
    fn worse_is_said_again() {
        let mut m = ActiveMessage::new(Message::TooLowTerrain);
        let mut s = Script::default();
        let mut said = Vec::new();
        for i in 0..100 {
            let t = f64::from(i) / 10.0;
            // Worse while it is being said: after its end.
            m.worse = if t < 1.0 {
                0
            } else if t < 6.0 {
                1
            } else {
                2
            };
            if s.next(t, std::slice::from_ref(&m), WHO).is_some() {
                said.push(t);
            }
        }
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(said[1] < 4.0 && said[2] == 6.0, "{said:?}");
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
        assert_eq!(next(&mut s, 0.0, &[HullCritical]), Some(HullCritical));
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
        assert_eq!(next(&mut s, 0.0, &[Terrain]), Some(Terrain));
        assert_eq!(next(&mut s, 0.2, &[Missile, Terrain]), Some(Missile));
        assert_eq!(next(&mut s, 0.4, &[PullUp, Missile]), Some(PullUp));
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
            shelf: Shelf::new(vec![dir.clone()]),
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
            assert!(
                pair[1].0 >= pair[0].0 + seconds(built_in(&line(pair[0].1, WHO))),
                "{pair:?}"
            );
        }
        for m in [Terrain, ShieldsCritical, HullLow] {
            assert!(said.iter().any(|(_, s)| *s == m), "{m:?} in {said:?}");
        }
    }

    /// ScMon may know messages this program has no clip for.
    #[test]
    fn tones_for_a_message_without_a_clip() {
        let mut m = ActiveMessage::new(Message::Contract);
        m.id = "tea_ready".into();
        m.speech.as_mut().unwrap().clip = "tea_ready".into();
        let said = Script::default().next(0.0, &[m.clone()], WHO).unwrap();
        assert_eq!(built_in(&said), clip!("tones/", "notice"));
        assert!(pcm(built_in(&said)).is_some());
        // Shown only.
        m.speech = None;
        assert_eq!(Script::default().next(0.0, &[m], WHO), None);
    }

    #[test]
    fn the_air_is_a_sound_without_words() {
        for m in [Message::AirBad, Message::AirOk] {
            assert_eq!(built_in(&line(m, WHO)), clip!("tones/", "notice"));
        }
    }

    #[test]
    fn a_clip_name_is_no_path() {
        let dir = std::env::temp_dir().join(format!("sc-voice-name-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sounds")).unwrap();
        std::fs::write(dir.join("secret.wav"), b"x").unwrap();
        std::fs::write(dir.join("sounds/hit.wav"), b"x").unwrap();
        let dirs = [dir.join("sounds")];
        let (up, own) = (own_clip(&dirs, "../secret"), own_clip(&dirs, "hit"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(up.is_none() && own.is_some());
    }
}
