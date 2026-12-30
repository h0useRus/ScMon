//! Which recording a line is said with, and handing ScMon's over to the other devices: there a
//! clip that was changed, or came with a newer ScMon, is heard without a new version of the app.
//! Only what differs and is said is ever sent, and it is kept in memory, never in a file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use scmon_model::{Message, Voice};
use sha2::{Digest, Sha256};

use crate::{Line, Speaker, built_in, clips, own_clip, pcm};

/// The largest clip that is handed over: some 20 s.
pub const MAX_CLIP: u64 = 2 * 1024 * 1024;
/// A larger file of the player's is not even read for it.
const MAX_FILE: u64 = 16 * 1024 * 1024;
/// What every player takes.
const RATES: std::ops::RangeInclusive<u32> = 4_000..=192_000;

/// By clip and speaker.
type Sent = HashMap<(String, Speaker), Arc<[u8]>>;

/// The recordings: the player's own on this device, then those ScMon sent, then the built-in
/// ones. Clones share what was sent.
#[derive(Debug, Clone, Default)]
pub struct Shelf {
    dirs: Vec<PathBuf>,
    sent: Arc<Mutex<Sent>>,
}

impl Shelf {
    /// `dirs`: where the player's own clips may be.
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self {
            dirs,
            ..Self::default()
        }
    }

    fn sent(&self) -> MutexGuard<'_, Sent> {
        self.sent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn own(&self, l: &Line) -> Option<PathBuf> {
        own_clip(&self.dirs, &l.clip)
    }

    /// The recording when there is no own one.
    pub(crate) fn wav(&self, l: &Line) -> Arc<[u8]> {
        match self.sent().get(&(l.clip.clone(), l.who)) {
            Some(wav) => wav.clone(),
            None => built_in(l).into(),
        }
    }

    /// Whether ScMon's recording of a line would be heard, not one of the player's here.
    pub fn wants(&self, l: &Line) -> bool {
        self.own(l).is_none()
    }

    /// Keeps the recording ScMon sent for a line; `false` when it cannot be played.
    pub fn put(&self, l: &Line, wav: Vec<u8>) -> bool {
        let good = playable(&wav);
        if good {
            self.sent().insert((l.clip.clone(), l.who), wav.into());
        }
        good
    }

    /// Lets go of what was sent.
    pub fn clear(&self) {
        *self.sent() = HashMap::new();
    }

    /// How much was sent and is kept.
    pub fn bytes(&self) -> usize {
        self.sent().values().map(|w| w.len()).sum()
    }
}

pub(crate) fn pick(all: [&'static [u8]; 4], who: Speaker) -> &'static [u8] {
    all[usize::from(who.male) * 2 + usize::from(who.alien)]
}

/// Short enough to be handed over, too.
fn playable(wav: &[u8]) -> bool {
    wav.len() as u64 <= MAX_CLIP && sound(wav)
}

fn sound(wav: &[u8]) -> bool {
    pcm(wav).is_some_and(|(rate, data)| {
        RATES.contains(&rate) && !data.is_empty() && data.len().is_multiple_of(2)
    })
}

/// Tells two recordings apart.
pub fn tag(wav: &[u8]) -> String {
    let hash = Sha256::digest(wav);
    hash.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The [`tag`] of the built-in recording of a line, if it has one.
pub fn built_in_tag(l: &Line) -> Option<String> {
    clips(&l.clip).map(|all| tag(pick(all, l.who)))
}

/// A recording of the player's as 16-bit mono, however long; `None` for one that cannot be made
/// that.
pub(crate) fn read_own(path: &Path) -> Option<Vec<u8>> {
    if path.metadata().ok()?.len() > MAX_FILE {
        return None;
    }
    mono16(&std::fs::read(path).ok()?).filter(|wav| sound(wav))
}

/// The recording this computer says a clip with, as every device can play it: the player's own
/// from `dirs`, else the built-in one. `None`: no such clip.
pub fn offered(dirs: &[PathBuf], clip: &str, voice: Voice, alien: bool) -> Option<Vec<u8>> {
    let all = clips(clip)?;
    let own = own_clip(dirs, clip)
        .and_then(|p| read_own(&p))
        .filter(|wav| playable(wav));
    let male = voice == Voice::Male;
    Some(own.unwrap_or_else(|| pick(all, Speaker { male, alien }).to_vec()))
}

/// Changes when one of the player's own recordings did; without any it is empty. No file is read.
pub fn own_mark(dirs: &[PathBuf]) -> String {
    let mut all = String::new();
    for m in Message::ALL {
        let Some(path) = own_clip(dirs, m.id()) else {
            continue;
        };
        let meta = path.metadata().ok();
        let len = meta.as_ref().map(std::fs::Metadata::len);
        let at = meta.and_then(|m| m.modified().ok());
        all += &format!("{} {len:?} {at:?}\n", path.display());
    }
    if all.is_empty() {
        all
    } else {
        tag(all.as_bytes())
    }
}

/// A wav file (PCM of 8 to 32 bits or float, any channels) as 16-bit mono; `None` for others.
fn mono16(wav: &[u8]) -> Option<Vec<u8>> {
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let u16_at = |at: usize| Some(u16::from_le_bytes(wav.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(wav.get(at..at + 4)?.try_into().ok()?));
    let (mut at, mut form) = (12, None);
    let data = loop {
        let len = u32_at(at + 4)? as usize;
        let body = at + 8;
        match wav.get(at..at + 4)? {
            b"fmt " => {
                // The extensible form keeps the real one further on.
                let tag = match u16_at(body)? {
                    0xFFFE => u16_at(body + 24)?,
                    tag => tag,
                };
                form = Some((
                    tag,
                    u16_at(body + 2)?,
                    u32_at(body + 4)?,
                    u16_at(body + 14)?,
                ));
            }
            // Some writers leave the length open.
            b"data" => break wav.get(body..body + len.min(wav.len() - body))?,
            _ => {}
        }
        at = body.checked_add(len)?.checked_add(len & 1)?;
    };
    let (tag, channels, rate, bits) = form?;
    let sample = |b: &[u8]| -> Option<f32> {
        Some(match (tag, bits) {
            (1, 8) => (f32::from(b[0]) - 128.0) / 128.0,
            (1, 16) => f32::from(i16::from_le_bytes(b.try_into().ok()?)) / 32768.0,
            (1, 24) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
            (1, 32) => i32::from_le_bytes(b.try_into().ok()?) as f32 / 2_147_483_648.0,
            (3, 32) => f32::from_le_bytes(b.try_into().ok()?),
            _ => return None,
        })
    };
    let wide = usize::from(bits / 8);
    let frame = wide * usize::from(channels);
    if frame == 0 {
        return None;
    }
    let frames = data.chunks_exact(frame);
    let len = u32::try_from(frames.len() * 2).ok()?;
    let mut out = Vec::with_capacity(44 + len as usize);
    out.extend(b"RIFF");
    out.extend((36 + len).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(rate.to_le_bytes());
    out.extend(rate.checked_mul(2)?.to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend(len.to_le_bytes());
    for f in frames {
        let mut sum = 0.0;
        for s in f.chunks_exact(wide) {
            sum += sample(s)?;
        }
        let v = (sum / f32::from(channels) * 32768.0).round();
        out.extend((v.clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wav file of `data`.
    fn wav(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut w = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        w.extend(tag.to_le_bytes());
        w.extend(channels.to_le_bytes());
        w.extend(rate.to_le_bytes());
        let frame = channels * bits / 8;
        w.extend((rate * u32::from(frame)).to_le_bytes());
        w.extend(frame.to_le_bytes());
        w.extend(bits.to_le_bytes());
        w.extend(b"data");
        w.extend((data.len() as u32).to_le_bytes());
        w.extend(data);
        w
    }

    fn samples(wav: &[u8]) -> Vec<i16> {
        let (_, data) = pcm(wav).unwrap();
        data.as_chunks()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect()
    }

    #[test]
    fn any_wav_becomes_16_bit_mono() {
        let ints = |v: &[i16]| v.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>();
        let stereo = mono16(&wav(1, 2, 44_100, 16, &ints(&[1000, 3000, -200, -400]))).unwrap();
        assert_eq!(pcm(&stereo).unwrap().0, 44_100);
        assert_eq!(samples(&stereo), [2000, -300]);
        assert!(playable(&stereo));
        let eight = mono16(&wav(1, 1, 8000, 8, &[128, 192])).unwrap();
        assert_eq!(samples(&eight), [0, 16384]);
        let b24 = mono16(&wav(1, 1, 8000, 24, &[0, 0, 0xC0])).unwrap();
        assert_eq!(samples(&b24), [-16384]);
        let float = [0.5f32, 9.0].map(f32::to_le_bytes).concat();
        let float = mono16(&wav(3, 1, 48_000, 32, &float)).unwrap();
        assert_eq!(samples(&float), [16384, 32767]);
        // A compressed one, no wav at all, one cut off, no channels.
        assert_eq!(mono16(&wav(2, 1, 8000, 4, &[1, 2])), None);
        assert_eq!(mono16(b"ID3 not a wav file"), None);
        assert_eq!(mono16(&wav(1, 1, 8000, 16, &[1, 2])[..30]), None);
        assert_eq!(mono16(&wav(1, 0, 8000, 16, &[1, 2])), None);
        assert!(!playable(&wav(1, 1, 8000, 16, &[])));
    }

    #[test]
    fn a_changed_recording_is_heard_elsewhere() {
        let dir = std::env::temp_dir().join(format!("sc-voice-shelf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dirs = [dir.clone()];
        let hit = scmon_model::ActiveMessage::new(Message::Hit);
        let hit = Line::of(&hit, Speaker::default()).unwrap();
        let offer = || offered(&dirs, "hit", Voice::Female, false).unwrap();
        // Nothing of one's own: the same as the other device has.
        assert_eq!(own_mark(&dirs), "");
        assert_eq!(Some(tag(&offer())), built_in_tag(&hit));

        std::fs::write(dir.join("hit.wav"), wav(1, 2, 8000, 16, &[1, 0, 3, 0])).unwrap();
        assert_ne!(own_mark(&dirs), "");
        assert_ne!(Some(tag(&offer())), built_in_tag(&hit));
        let shelf = Shelf::default();
        assert!(shelf.clone().put(&hit, offer()));
        assert_eq!(samples(&shelf.wav(&hit)), [2]);
        assert!(shelf.wants(&hit) && !Shelf::new(dirs.to_vec()).wants(&hit));
        // What cannot be played does not take its place.
        assert!(!shelf.put(&hit, b"RIFF".to_vec()));
        assert_eq!(samples(&shelf.wav(&hit)), [2]);
        // A message newer than this program: ScMon is asked for it and it is heard.
        let mut new = scmon_model::ActiveMessage::new(Message::Hit);
        new.speech.as_mut().unwrap().clip = "tea_ready".into();
        let new = Line::of(&new, Speaker::default()).unwrap();
        assert!(shelf.wants(&new) && built_in_tag(&new).is_none());
        assert!(shelf.put(&new, offer()));
        assert_eq!(samples(&shelf.wav(&new)), [2]);
        shelf.clear();
        assert_eq!(&*shelf.wav(&hit), built_in(&hit));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(offered(&dirs, "../hit", Voice::Male, false), None);
    }
}
