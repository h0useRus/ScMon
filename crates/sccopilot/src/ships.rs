//! What ScMon knows of the ships and their views (`/vehicle/model`): asked for when a page first
//! shows the ship, fetched and decoded on threads of their own. Nothing of it is ScCoPilot's; on a
//! phone or tablet the images are kept in the app's cache, by ScMon's tag, so each comes over the
//! network once and a changed one comes anew.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, TextureHandle};
use scmon_client::{Client, Error};
use scmon_model::{Vehicle, VehicleModel};

/// After a failure, this long until ScMon is asked again.
const AGAIN: Duration = Duration::from_secs(5);
/// An image is some 10 KB.
const MAX_FILE: u64 = 1024 * 1024;
/// A sane image; ScMon's are at most 512 px.
const MAX_SIDE: u32 = 2048;
/// Textures kept, some 1 MB each: those of the last few ships.
const MAX_TEXTURES: usize = 12;
/// What the cache may take on the device; all of today's images are 6 MB.
const MAX_CACHE: u64 = 24 * 1024 * 1024;

/// One view of a ship.
#[derive(Clone, Default)]
pub enum Picture {
    /// On its way.
    #[default]
    Waiting,
    Ready(TextureHandle),
    /// ScMon has none.
    Missing,
}

/// A ship as the pages draw it.
#[derive(Default)]
pub struct Look {
    pub model: Option<VehicleModel>,
    pub top: Picture,
    pub side: Picture,
    pub front: Picture,
}

/// Something asked of ScMon.
enum Asked<T> {
    Waiting,
    Known(T),
    /// When it may be asked again.
    Failed(Instant),
}

impl<T> Asked<T> {
    fn due(this: Option<&Self>) -> bool {
        match this {
            None => true,
            Some(Asked::Failed(at)) => Instant::now() >= *at,
            Some(_) => false,
        }
    }
}

/// Class and display name.
type Key = (String, String);

enum Answer {
    Model(Key, Result<Option<VehicleModel>, Error>),
    Picture(String, Option<ColorImage>),
}

pub struct Ships {
    models: HashMap<Key, Asked<Option<VehicleModel>>>,
    /// By tag, with the time it was last drawn.
    pictures: HashMap<String, (Asked<TextureHandle>, Instant)>,
    answers: (Sender<Answer>, Receiver<Answer>),
    connected: bool,
}

impl Default for Ships {
    fn default() -> Self {
        Self {
            models: HashMap::new(),
            pictures: HashMap::new(),
            answers: channel(),
            connected: false,
        }
    }
}

impl Ships {
    /// Takes in the answers, once a frame. After a lost connection ScMon may be another version:
    /// the models are asked for again.
    pub fn update(&mut self, ctx: &egui::Context, connected: bool) {
        if connected && !self.connected {
            self.models.clear();
        }
        self.connected = connected;
        while let Ok(answer) = self.answers.1.try_recv() {
            let again = Instant::now() + AGAIN;
            match answer {
                Answer::Model(key, model) => {
                    let known = match model {
                        Ok(m) => Asked::Known(m),
                        Err(_) => Asked::Failed(again),
                    };
                    self.models.insert(key, known);
                }
                Answer::Picture(tag, image) => {
                    let known = match image {
                        Some(i) => Asked::Known(ctx.load_texture(
                            format!("ship-{tag}"),
                            i,
                            egui::TextureOptions {
                                mipmap_mode: Some(egui::TextureFilter::Linear),
                                ..egui::TextureOptions::LINEAR
                            },
                        )),
                        None => Asked::Failed(again),
                    };
                    self.pictures.insert(tag, (known, Instant::now()));
                }
            }
        }
        while self.pictures.len() > MAX_TEXTURES {
            let oldest = self.pictures.iter().min_by_key(|(_, (_, used))| *used);
            let Some(tag) = oldest.map(|(t, _)| t.clone()) else {
                break;
            };
            self.pictures.remove(&tag);
        }
    }

    /// The vehicle's model and its top view, with `all` the other views too.
    pub fn look(
        &mut self,
        client: &Client,
        ctx: &egui::Context,
        vehicle: Option<&Vehicle>,
        all: bool,
    ) -> Look {
        let Some(v) = vehicle else {
            return Look {
                top: Picture::Missing,
                ..Look::default()
            };
        };
        let key = (v.class_name.clone(), v.name.clone());
        if Asked::due(self.models.get(&key)) {
            self.models.insert(key.clone(), Asked::Waiting);
            let (key, client) = (key.clone(), client.clone());
            self.spawn(ctx, move || {
                let model = ask(&client, &key);
                Answer::Model(key, model)
            });
        }
        let model = match self.models.get(&key) {
            Some(Asked::Known(m)) => m.clone(),
            _ => return Look::default(),
        };
        let Some(model) = model else {
            return Look {
                top: Picture::Missing,
                ..Look::default()
            };
        };
        let i = model.images.clone();
        let mut view = |name, tag, wanted: bool| {
            if wanted {
                self.picture(client, ctx, &model.id, name, tag)
            } else {
                Picture::Waiting
            }
        };
        Look {
            top: view("top", i.top, true),
            side: view("side", i.side, all),
            front: view("front", i.front, all),
            model: Some(model),
        }
    }

    fn picture(
        &mut self,
        client: &Client,
        ctx: &egui::Context,
        id: &str,
        view: &'static str,
        tag: Option<String>,
    ) -> Picture {
        // It becomes a file name.
        let Some(tag) = tag.filter(|t| is_tag(t)) else {
            return Picture::Missing;
        };
        let now = Instant::now();
        if Asked::due(self.pictures.get(&tag).map(|(p, _)| p)) {
            self.pictures.insert(tag.clone(), (Asked::Waiting, now));
            let (client, id, tag) = (client.clone(), id.to_string(), tag.clone());
            self.spawn(ctx, move || {
                let image = load(&client, &id, view, &tag, cache_dir().as_deref());
                Answer::Picture(tag, image)
            });
        }
        match self.pictures.get_mut(&tag) {
            Some((Asked::Known(t), used)) => {
                *used = now;
                Picture::Ready(t.clone())
            }
            _ => Picture::Waiting,
        }
    }

    fn spawn(&self, ctx: &egui::Context, work: impl FnOnce() -> Answer + Send + 'static) {
        let (tx, ctx) = (self.answers.0.clone(), ctx.clone());
        let _ = std::thread::Builder::new()
            .name("ship".into())
            .spawn(move || {
                let _ = tx.send(work());
                ctx.request_repaint();
            });
    }
}

/// `None`: ScMon does not know the ship, or (an older one) none at all.
fn ask(client: &Client, (class, name): &Key) -> Result<Option<VehicleModel>, Error> {
    let path = format!(
        "vehicle/model?class={}&name={}",
        encoded(class),
        encoded(name)
    );
    match client.get(&path) {
        Ok(m) => Ok(Some(m)),
        Err(Error::Api { status, .. }) if (400..500).contains(&status) => Ok(None),
        Err(e) => Err(e),
    }
}

fn encoded(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' | b'.' => char::from(b).into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn is_tag(tag: &str) -> bool {
    (16..=64).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The image from the cache, else from ScMon, which then goes into the cache.
fn load(
    client: &Client,
    id: &str,
    view: &str,
    tag: &str,
    cache: Option<&Path>,
) -> Option<ColorImage> {
    let kept = cache.map(|dir| dir.join(format!("{tag}.webp")));
    if let Some(image) = kept
        .as_ref()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|f| decode(&f))
    {
        return Some(image);
    }
    let path = format!("vehicle/model/images/{}/{view}", encoded(id));
    let file = client.file(&path, None, MAX_FILE).ok()??;
    let image = decode(&file)?;
    if let (Some(dir), Some(path)) = (cache, &kept) {
        keep(dir, path, &file);
    }
    Some(image)
}

/// Android's cache folder of the app: the system may empty it when it needs the room. A computer
/// has ScMon near.
fn cache_dir() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    return Some(crate::android::data_dir()?.parent()?.join("cache/ships"));
    #[cfg(not(target_os = "android"))]
    None
}

/// Writes a file into the cache, and lets go of the oldest ones when there is too much. A cache
/// that cannot be written only means asking ScMon again.
fn keep(dir: &Path, path: &Path, file: &[u8]) {
    let _ = std::fs::create_dir_all(dir);
    // Another name first: a half written file is never taken for an image.
    let part = path.with_extension("part");
    if std::fs::write(&part, file).is_err() || std::fs::rename(&part, path).is_err() {
        let _ = std::fs::remove_file(&part);
        return;
    }
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    all.sort();
    let mut total: u64 = all.iter().map(|(_, len, _)| len).sum();
    for (_, len, old) in all {
        if total <= MAX_CACHE {
            break;
        }
        if old != path && std::fs::remove_file(old).is_ok() {
            total -= len;
        }
    }
}

/// White with the image's brightness as alpha, so the painter tints it.
fn decode(file: &[u8]) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(file));
    reader.set_format(image::ImageFormat::WebP);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let grey = reader.decode().ok()?.to_luma8();
    let size = [grey.width() as usize, grey.height() as usize];
    let pixels = grey.pixels().map(|p| Color32::from_white_alpha(p.0[0]));
    Some(ColorImage::new(size, pixels.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn webp() -> Vec<u8> {
        let mut file = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(4, 2)
            .write_to(&mut file, image::ImageFormat::WebP)
            .unwrap();
        file.into_inner()
    }

    #[test]
    fn the_cache_saves_asking() {
        let dir = std::env::temp_dir().join(format!("sccopilot-ships-{}", std::process::id()));
        // Nobody answers there.
        let client = Client::new("http://127.0.0.1:9", None, None);
        let tag = "0123456789abcdef";
        let get = || load(&client, "x", "top", tag, Some(&dir)).map(|i| i.size);
        assert_eq!(get(), None);
        let path = dir.join(format!("{tag}.webp"));
        keep(&dir, &path, b"broken");
        assert_eq!(get(), None);
        keep(&dir, &path, &webp());
        assert_eq!(get(), Some([4, 2]));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_a_tag_becomes_a_file_name() {
        assert!(is_tag("00ff00ff00ff00ff00ff00ff00ff00ff"));
        for bad in ["", "abc", "../../../../settings", "00ff00ff00ff00ff/"] {
            assert!(!is_tag(bad), "{bad}");
        }
        assert_eq!(encoded("Mk II & Co/é"), "Mk%20II%20%26%20Co%2F%C3%A9");
    }
}
