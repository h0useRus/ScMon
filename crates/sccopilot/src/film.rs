//! Debug builds only: with `SCCOPILOT_FILM=folder` the dashboard records its MFD panel for each
//! vehicle of `FILM_SHIPS` (lines of tools/promo/ships.txt joined with `;`), for
//! tools/promo/make.ps1. The telemetry is that of the start; a gentle flight is put over it, the
//! same at its end as at its start, so that the picture loops.
//!
//! For each skin: `<skin>.rgb` (frames at half size), `<skin>.txt` (their times in seconds) and
//! `<skin>.color` (the skin's glow, for the title card).

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::app::{CoPilot, MfdPage};

const FRAME_S: f32 = 1.0 / 12.0;
/// The loop's length; `P` in promo.py.
const LOOP_S: f32 = 9.0;
/// After the first telemetry, for the rest of it to arrive.
const WARM_UP: Duration = Duration::from_secs(4);
/// Without telemetry for so long: gives up.
const TIMEOUT: Duration = Duration::from_secs(30);
/// For the skin's fade.
const SETTLE: Duration = Duration::from_millis(650);

/// A line of ships.txt: skin|class name|name|manufacturer|caption|event.
struct Ship {
    skin: String,
    class: String,
    name: String,
    maker: String,
    /// `missile`, `prox`, `thr`, `ground` (a drive, not a flight) or nothing.
    event: String,
}

type Shot = (String, f32, Arc<egui::ColorImage>);

pub struct Film {
    ships: Vec<Ship>,
    /// This recorder's number: other headings and heights than the others'.
    offset: f32,
    at: usize,
    /// The telemetry has arrived.
    ready: bool,
    /// When the vehicle's recording starts (before `ready`: when the wait ends).
    start: Instant,
    next: f32,
    /// The telemetry of the start, under every vehicle.
    kept: Option<HashMap<String, Value>>,
    asked: Option<(f32, Receiver<Arc<egui::ColorImage>>)>,
    out: Option<Sender<Shot>>,
    writer: Option<std::thread::JoinHandle<()>>,
}

impl Film {
    pub fn from_env() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("SCCOPILOT_FILM")?);
        std::fs::create_dir_all(&dir).ok()?;
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        let ships = var("FILM_SHIPS")
            .split(';')
            .filter_map(|line| {
                let mut f = line.split('|').map(|f| f.trim().to_string());
                let (skin, class, name, maker) = (f.next()?, f.next()?, f.next()?, f.next()?);
                Some(Ship {
                    skin,
                    class,
                    name,
                    maker,
                    event: f.nth(1).unwrap_or_default(),
                })
            })
            .collect();
        // The panel in the window: x, y, width, height.
        let crop: Vec<usize> = var("FILM_CROP")
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        let crop: [usize; 4] = crop.try_into().ok()?;
        let (out, shots) = channel::<Shot>();
        let writer = std::thread::spawn(move || {
            for shot in shots {
                if let Err(e) = write(&dir, crop, &shot) {
                    fail(&format!("{}: {e}", shot.0));
                }
            }
        });
        Some(Self {
            ships,
            offset: var("FILM_OFFSET").parse().unwrap_or(0.0),
            at: 0,
            ready: false,
            start: Instant::now() + TIMEOUT,
            next: 0.0,
            kept: None,
            asked: None,
            out: Some(out),
            writer: Some(writer),
        })
    }

    pub fn step(&mut self, app: &mut CoPilot, ctx: &egui::Context) {
        let Some(ship) = self.ships.get(self.at) else {
            self.out = None;
            if let Some(w) = self.writer.take() {
                let _ = w.join();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if !self.ready {
            let has = |k: &str| {
                app.live
                    .values
                    .get(k)
                    .is_some_and(|v| v["data"].is_object())
            };
            let linked = app
                .live
                .data::<scmon_model::SystemStatus>("system/status")
                .is_some_and(|s| s.telemetry_connected);
            if linked && has("vehicle") && has("vehicle/flight") {
                self.ready = true;
                self.start = Instant::now() + WARM_UP;
            } else if Instant::now() >= self.start {
                fail("no telemetry (is another debug ScMon running?)");
            }
            return;
        }
        // The crop is in pixels of an unscaled window.
        if (ctx.pixels_per_point() - 1.0).abs() > 0.01 {
            fail("the screen is scaled: record on one at 100 %");
        }
        // Forced, so that the default skin can be shown on a ship with an image.
        app.settings.skin.clone_from(&ship.skin);
        let now = Instant::now();
        if now + SETTLE >= self.start {
            let kept = self.kept.get_or_insert_with(|| app.live.values.clone());
            app.live.values = kept.clone();
        }
        let t = if now >= self.start {
            (now - self.start).as_secs_f32()
        } else {
            -(self.start - now).as_secs_f32()
        };
        // The SHIP page in the second half; seen before the start too, so that its images are there.
        let card = t > LOOP_S * 0.55 || t < -0.3;
        let second = if card { MfdPage::Ship } else { MfdPage::Status };
        for (mfd, page) in app
            .shown_mfds()
            .into_iter()
            .zip([MfdPage::Navigation, second])
        {
            app.mfd_pages.insert(mfd, page);
        }
        fly(&mut app.live.values, ship, self.offset + self.at as f32, t);
        let got = self
            .asked
            .as_ref()
            .and_then(|(t, rx)| Some((*t, rx.try_recv().ok()?)));
        if let Some((shot_t, img)) = got {
            self.asked = None;
            if let Some(out) = &self.out {
                let _ = out.send((ship.skin.clone(), shot_t, img));
            }
            if shot_t >= LOOP_S {
                self.at += 1;
                self.next = 0.0;
                self.start = Instant::now() + SETTLE;
                return;
            }
        }
        if self.asked.is_none() && t >= self.next {
            self.next = ((t / FRAME_S).floor() + 1.0) * FRAME_S;
            let (tx, rx) = channel();
            self.asked = Some((t, rx));
            let done = egui::ScreenshotCallback::new(move |img| {
                let _ = tx.send(img);
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(done));
        }
    }
}

/// Ends the recording with an error, which make.ps1 reports.
fn fail(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1)
}

/// Adds one frame, cropped and at half size, to the skin's files.
fn write(dir: &Path, [x0, y0, cw, ch]: [usize; 4], (id, t, img): &Shot) -> std::io::Result<()> {
    let [w, h] = img.size;
    let (cw, ch) = (cw / 2, ch / 2);
    if x0 + cw * 2 > w || y0 + ch * 2 > h {
        return Err(std::io::Error::other(format!("the window is only {w}x{h}")));
    }
    let mut rgb = Vec::with_capacity(cw * ch * 3);
    for y in 0..ch {
        for x in 0..cw {
            let i = (y0 + y * 2) * w + x0 + x * 2;
            let px = [i, i + 1, i + w, i + w + 1].map(|i| img.pixels[i].to_array());
            for k in 0..3 {
                rgb.push((px.iter().map(|p| u32::from(p[k])).sum::<u32>() / 4) as u8);
            }
        }
    }
    let add = |ext: &str, data: &[u8]| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(format!("{id}.{ext}")))?
            .write_all(data)
    };
    add("rgb", &rgb)?;
    add("txt", format!("{t}\n").as_bytes())?;
    let [r, g, b, _] = sc_ui::skin::by_id(id).map_or([255; 4], |s| s.glow.to_array());
    std::fs::write(dir.join(format!("{id}.color")), format!("{r} {g} {b}"))
}

/// Puts the vehicle and its flight at `t` over the telemetry; `k` makes it differ from the others.
fn fly(values: &mut HashMap<String, Value>, ship: &Ship, k: f32, t: f32) {
    use std::f32::consts::TAU;
    let mut data = |name: &str, f: &dyn Fn(&mut Value)| {
        if let Some(v) = values.get_mut(name).and_then(|v| v.get_mut("data"))
            && v.is_object()
        {
            f(v);
        }
    };
    let event = ship.event.as_str();
    let ground = event == "ground";
    data("vehicle", &|v| {
        v["class_name"] = json!(ship.class);
        v["name"] = json!(ship.name);
        v["manufacturer"] = json!(ship.maker);
        v["health_ratio"] = json!(1.0);
        if ground {
            v["kind"] = json!("ground");
        }
    });
    let a = TAU * t / LOOP_S + k;
    let base = if ground {
        22.0
    } else {
        150.0 + (k * 37.0) % 90.0
    };
    let alt = 600.0 + (k * 613.0) % 3200.0 - base * 0.12 * LOOP_S / TAU * a.cos();
    data("vehicle/flight", &|v| {
        v["speed_mps"] = json!(base * (1.0 + 0.12 * (a + 1.0).sin()));
        v["vertical_speed_mps"] = json!(base * 0.12 * a.sin());
        v["altitude_m"] = json!(alt);
        v["radar_altitude_m"] = json!(if ground { 0.5 } else { alt - 120.0 });
        v["heading_deg"] = json!((k * 47.0 + 14.0 * (a + 2.0).sin()).rem_euclid(360.0));
        v["g_load"] = json!(1.6 + 0.8 * (a + 0.5).cos());
    });
    let on = (2.5..6.0).contains(&t);
    data("vehicle/warnings", &|v| match event {
        "missile" if on => v["misl"] = json!("major_flashing"),
        "missile" if (6.0..7.5).contains(&t) => v["hit"] = json!("major_flashing"),
        "prox" if on => v["prox"] = json!("major_flashing"),
        "thr" if on => v["thr"] = json!("minor"),
        _ => {}
    });
    let rear = if event == "missile" && t >= 6.0 {
        0.42 + 0.04 * (t - 6.0)
    } else {
        1.0
    };
    data("vehicle/shields", &|v| {
        v["faces"] = json!([1.0, rear, 1.0, 1.0]);
        v["level_ratio"] = json!((3.0 + rear) / 4.0);
    });
}
