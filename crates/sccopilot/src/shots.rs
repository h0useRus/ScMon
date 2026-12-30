//! Debug builds only: with `SCCOPILOT_SHOTS=30|flight.png|mfds|navigation,status;...` the dashboard
//! takes the pictures of the website (tools/promo/shots.ps1) and closes: seconds after the first
//! telemetry, file, screen, the pages of the two MFDs.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::app::{CoPilot, MfdPage};

/// The screen and the pages are shown for so long before the picture.
const SETTLE: Duration = Duration::from_millis(1500);

struct Shot {
    at: Duration,
    file: String,
    screen: String,
    pages: Vec<MfdPage>,
}

pub struct Shots {
    /// The next one last.
    left: Vec<Shot>,
    start: Option<Instant>,
    asked: Option<Receiver<Arc<egui::ColorImage>>>,
}

impl Shots {
    pub fn from_env() -> Option<Self> {
        let list = std::env::var("SCCOPILOT_SHOTS").ok()?;
        let mut left: Vec<Shot> = list
            .split(';')
            .filter_map(|line| {
                let mut f = line.split('|').map(str::trim);
                Some(Shot {
                    at: Duration::from_secs_f32(f.next()?.parse().ok()?),
                    file: f.next()?.into(),
                    screen: f.next()?.into(),
                    pages: f
                        .next()
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|p| {
                            MfdPage::ALL
                                .into_iter()
                                .find(|m| m.label().eq_ignore_ascii_case(p))
                        })
                        .collect(),
                })
            })
            .collect();
        left.sort_by_key(|s| std::cmp::Reverse(s.at));
        Some(Self {
            left,
            start: None,
            asked: None,
        })
    }

    pub fn step(&mut self, app: &mut CoPilot, ctx: &egui::Context) {
        let Some(shot) = self.left.last() else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if self.start.is_none() && app.live.data::<scmon_model::Player>("player").is_some() {
            self.start = Some(Instant::now());
        }
        let Some(since) = self.start.map(|s| s.elapsed()) else {
            return;
        };
        if since + SETTLE < shot.at {
            return;
        }
        let screens = &app.settings.layout.screens;
        if let Some(i) = screens.iter().position(|s| s.id == shot.screen) {
            app.screen = i;
        }
        for (mfd, page) in crate::actions::MFDS.iter().zip(&shot.pages) {
            app.mfd_pages.insert(mfd, *page);
        }
        if let Some(img) = self.asked.as_ref().and_then(|rx| rx.try_recv().ok()) {
            let rgb: Vec<u8> = img
                .pixels
                .iter()
                .flat_map(|p| [p.r(), p.g(), p.b()])
                .collect();
            let [w, h] = img.size.map(|v| v as u32);
            let kind = image::ExtendedColorType::Rgb8;
            if let Err(e) = image::save_buffer(&shot.file, &rgb, w, h, kind) {
                eprintln!("{}: {e}", shot.file);
            }
            self.asked = None;
            self.left.pop();
        } else if self.asked.is_none() && since >= shot.at {
            let (tx, rx) = channel();
            self.asked = Some(rx);
            let done = egui::ScreenshotCallback::new(move |img| {
                let _ = tx.send(img);
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(done));
        }
    }
}
