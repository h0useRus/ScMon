//! Debug builds only: with `SCCOPILOT_PREVIEW=folder` the dashboard goes through every skin,
//! saves its window as `<skin>-<shot>.png` and closes. The vehicle's name and manufacturer are
//! replaced on the way in, so the skins are found as in a real flight.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::app::{CoPilot, MfdPage};

/// Class name, name and manufacturer as ScMon gives them; the first has no known manufacturer.
const SHIPS: &[(&str, &str, &str)] = &[
    ("MOCK_Ship", "Unknown ship", ""),
    ("AEGS_Gladius", "Gladius", "Aegis Dynamics"),
    ("ANVL_Carrack", "Carrack", "Anvil Aerospace"),
    ("DRAK_Corsair", "Corsair", "Drake Interplanetary"),
    ("ORIG_300i", "300i", "Origin Jumpworks"),
    ("RSI_Zeus", "Zeus", "Roberts Space Industries"),
    ("CRUS_Star_Runner", "Star Runner", "Crusader Industries"),
    ("MISC_Freelancer", "Freelancer", "MISC"),
    ("MRAI_Guardian", "Guardian", "Mirai"),
    ("ARGO_MOLE", "MOLE", "Argo Astronautics"),
    ("CNOU_Nomad", "Nomad", "Consolidated Outland"),
    ("TMBL_Cyclone", "Cyclone", "Tumbril Land Systems"),
    ("GRIN_ROC", "ROC", "Greycat Industrial"),
    ("KRIG_P52_Merlin", "P52 Merlin", "Kruger Intergalactic"),
    ("ESPR_Prowler", "Prowler", "Esperia"),
    ("VNCL_Glaive", "Glaive", "Vanduul"),
    ("XIAN_Scout", "Khartu-al", "Aopoa"),
    ("GAMA_Railen", "Railen", "Gatac Manufacture"),
    ("BANU_Defender", "Defender", "Banu"),
    ("GLSN_Shiv", "Shiv", "Grey's Market"),
];

/// The pages of the two MFDs in each shot.
const SHOTS: [[MfdPage; 2]; 2] = [
    [MfdPage::Navigation, MfdPage::Status],
    [MfdPage::Weapons, MfdPage::Status],
];

/// Long enough for the skin's fade.
const SETTLE: Duration = Duration::from_millis(650);
/// For the telemetry to arrive at the start.
const WARM_UP: Duration = Duration::from_secs(6);

pub struct Preview {
    dir: PathBuf,
    /// The ships to show: all, or those of the skins in `SCCOPILOT_PREVIEW_ONLY=drake,anvil`.
    ships: Vec<&'static (&'static str, &'static str, &'static str)>,
    at: usize,
    ready: Instant,
    /// The telemetry of the first shot, kept for all of them.
    values: Option<std::collections::HashMap<String, serde_json::Value>>,
    /// The screenshot asked for.
    asked: Option<Receiver<std::sync::Arc<egui::ColorImage>>>,
}

impl Preview {
    pub fn from_env() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("SCCOPILOT_PREVIEW")?);
        std::fs::create_dir_all(&dir).ok()?;
        let only = std::env::var("SCCOPILOT_PREVIEW_ONLY").unwrap_or_default();
        let ships = SHIPS
            .iter()
            .filter(|(class, _, maker)| {
                let id = crate::skin::of_vehicle(maker, class).id;
                only.is_empty() || only.split(',').any(|o| o.trim() == id)
            })
            .collect();
        Some(Self {
            dir,
            ships,
            at: 0,
            ready: Instant::now() + WARM_UP,
            values: None,
            asked: None,
        })
    }

    pub fn step(&mut self, app: &mut CoPilot, ctx: &egui::Context) {
        let Some((class, name, maker)) = self.ships.get(self.at / SHOTS.len()).copied() else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if Instant::now() + SETTLE >= self.ready {
            let values = self.values.get_or_insert_with(|| app.live.values.clone());
            app.live.values = values.clone();
        }
        let shot = self.at % SHOTS.len();
        for (mfd, page) in crate::actions::MFDS.iter().zip(SHOTS[shot]) {
            app.mfd_pages.insert(mfd, page);
        }
        if let Some(v) = app
            .live
            .values
            .get_mut("vehicle")
            .and_then(|v| v.get_mut("data"))
            .filter(|d| d.is_object())
        {
            v["class_name"] = json!(class);
            v["name"] = json!(name);
            v["manufacturer"] = json!(maker);
        }
        let image = self.asked.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(img) = image {
            let id = crate::skin::of_vehicle(maker, class).id;
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
            let path = self.dir.join(format!("{id}-{}.png", shot + 1));
            if let Err(e) = image::save_buffer(
                &path,
                &bytes,
                w as u32,
                h as u32,
                image::ExtendedColorType::Rgba8,
            ) {
                eprintln!("{}: {e}", path.display());
            }
            self.at += 1;
            self.asked = None;
            self.ready = Instant::now() + SETTLE;
        } else if self.asked.is_none() && Instant::now() >= self.ready {
            let (tx, rx) = channel();
            self.asked = Some(rx);
            let done = egui::ScreenshotCallback::new(move |img| {
                let _ = tx.send(img);
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(done));
        }
    }
}
