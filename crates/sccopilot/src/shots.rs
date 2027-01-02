//! Debug builds only: with `SCCOPILOT_SHOTS=30|flight.png|mfds|navigation,status;...` the dashboard
//! takes the pictures of the website (tools/promo/shots.ps1) and closes: seconds after the first
//! telemetry, file, screen (`edit`: in the layout editor, `click`: the point `x,y` in place of the pages clicked, `menu`: with the right button, `settings`: the settings open; none: the one
//! shown), the pages of the two MFDs.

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
    click: Vec<f32>,
}

pub struct Shots {
    /// The next one last.
    left: Vec<Shot>,
    start: Option<Instant>,
    asked: Option<Receiver<Arc<egui::ColorImage>>>,
    /// `SCCOPILOT_DRAG=x,y,x,y`: in the editor the pointer pressed and dragged from there to there,
    /// and how far that is.
    drag: Vec<f32>,
    step: usize,
}

impl Shots {
    pub fn from_env() -> Option<Self> {
        let list = std::env::var("SCCOPILOT_SHOTS").ok()?;
        let mut left: Vec<Shot> = list
            .split(';')
            .filter_map(|line| {
                let mut f = line.split('|').map(str::trim);
                let numbers = |t: &str| t.split(',').filter_map(|n| n.parse().ok()).collect();
                Some(Shot {
                    click: numbers(line.rsplit('|').next()?),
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
            drag: std::env::var("SCCOPILOT_DRAG")
                .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect())
                .unwrap_or_default(),
            step: 0,
        })
    }

    pub fn drag(&mut self) -> Vec<egui::Event> {
        let Some(shot) = self.left.last() else {
            return Vec::new();
        };
        let way = match shot.click[..] {
            [x, y] => vec![x, y, x, y],
            _ => self.drag.clone(),
        };
        let Ok([x, y, to_x, to_y]) = <[f32; 4]>::try_from(way) else {
            return Vec::new();
        };
        let shown = self
            .start
            .is_some_and(|s| s.elapsed() + SETTLE / 2 > shot.at);
        if !matches!(shot.screen.as_str(), "edit" | "click" | "menu") || !shown {
            return Vec::new();
        }
        let button = match shot.screen.as_str() {
            "menu" => egui::PointerButton::Secondary,
            _ => egui::PointerButton::Primary,
        };
        self.step += 1;
        let k = (self.step as f32 / 20.0).min(1.0);
        let pos = egui::pos2(x + (to_x - x) * k, y + (to_y - y) * k);
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if self.step == 1 {
            events.push(egui::Event::PointerButton {
                pos,
                button,
                pressed: true,
                modifiers: Default::default(),
            });
        }
        // `click`: let go at once.
        if self.step == 2 && self.left.last().is_some_and(|s| s.screen != "edit") {
            events.push(egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers: Default::default(),
            });
        }
        events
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
        let name = app.tr(&format!("page-{}", shot.screen));
        if let Some(b) = app.boards.list.iter().find(|b| b.body.name == name) {
            app.settings.page = b.key.clone();
        }
        let edit = shot.screen == "edit";
        if !matches!(shot.screen.as_str(), "click" | "menu") && app.editing != edit {
            match edit {
                true => app.start_editing(),
                false => app.left_editor(crate::editor::Leave::Done),
            }
        }
        if shot.screen != "settings" {
            app.show_settings = false;
        } else if !app.show_settings {
            app.open_settings();
        }
        for (mfd, page) in app.shown_mfds().into_iter().zip(&shot.pages) {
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
            self.step = 0;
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
