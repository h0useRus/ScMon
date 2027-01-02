//! The screens between ScMon, which keeps them, and here ([crate::boards]): fetched whenever one
//! of them changes, saved and deleted when the player says so, and those of before given to it
//! once.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eframe::egui;
use sc_ui::col;
use scmon_client::{Client, Error};
use scmon_model::{RunAt, ScreenEntry, ScreenSource, ScreensNow};

use crate::app::CoPilot;
use crate::boards::Answer;
use crate::import::{self, Imported};
use crate::{profiles, settings};

/// The least time between two looks at the files.
const LOOK: Duration = Duration::from_secs(1);
/// So long after a failure the screens of before are offered again.
const AGAIN: Duration = Duration::from_secs(30);

/// Whether ScMon says no because of this.
fn refused(e: &Error, why: &str) -> bool {
    matches!(e, Error::Api { error, .. } if error.error == why)
}

/// Gives one screen to ScMon; the name its file has there.
fn give(client: &Client, i: &Imported) -> Result<String, Error> {
    let mut screen = i.screen.clone();
    let mut file = i.file.clone();
    let mut n = 1;
    loop {
        match client.put_screen(&file, "new", &screen) {
            Ok(e) => return Ok(e.file),
            Err(e) if refused(&e, "device_taken") && screen.device.is_some() => {
                screen.device = None;
            }
            Err(e) if refused(&e, "changed") && n < 20 => {
                // Given before, when something after it failed: it is there.
                let list = client.screens()?;
                let there = list.into_iter().find(|e| e.file == file);
                let same = there.and_then(|e| e.screen).is_some_and(|s| {
                    (s.name, s.source, s.layouts.len())
                        == (screen.name.clone(), screen.source, screen.layouts.len())
                });
                if same {
                    return Ok(file);
                }
                n += 1;
                let short: String = i.file.chars().take(55).collect();
                file = format!("{} {n}", short.trim_end());
            }
            Err(e) => return Err(e),
        }
    }
}

impl CoPilot {
    /// Runs `f` on a thread of its own; its answer comes with [`Self::poll_boards`].
    fn ask_scmon(&self, f: impl FnOnce(&Client) -> Answer + Send + 'static) {
        let (client, ctx) = (self.client.clone(), self.cmd.ctx.clone());
        let tx = self.boards.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(&client));
            ctx.request_repaint();
        });
    }

    /// The answers of ScMon, what it shows now, and the next question.
    pub(crate) fn poll_boards(&mut self) {
        while let Ok(a) = self.boards.rx.try_recv() {
            self.answered(a);
        }
        let now = Instant::now();
        self.boards.here = !crate::MOBILE && scmon_client::is_local(&self.settings.url);
        let connected = self.live.connected;
        let told = self.live.data::<ScreensNow>("system/screens");
        let told = told.filter(|_| connected);
        let known = told.is_some();
        self.boards.hear(told, now);
        if !known {
            return;
        }
        let b = &self.boards;
        let old = b.have.as_deref() != Some(b.revision());
        if old && !b.asking && b.asked.is_none_or(|t| now.duration_since(t) > LOOK) {
            let first = b.have.is_none();
            let revision = b.revision().to_string();
            if crate::MOBILE {
                self.name_device();
            }
            let own = self.settings.device_id.clone();
            self.ask_scmon(move |c| {
                let list = match crate::MOBILE {
                    true => c.device_screen(&own).map(|e| vec![e]),
                    false => c.screens(),
                };
                Answer::List(revision, list)
            });
            if first && !crate::MOBILE {
                self.ask_scmon(|c| Answer::Groups(c.game_states()));
            }
            self.boards.asking = true;
            self.boards.asked = Some(now);
        }
        self.import_old(now);
    }

    fn answered(&mut self, a: Answer) {
        match a {
            Answer::List(revision, Ok(mut list)) => {
                self.name_built_in(&mut list);
                self.boards.asking = false;
                self.boards.have = Some(revision);
                let gone = self.boards.take(list);
                for id in &gone.layers {
                    self.forget_pages(id);
                }
                // A step back would bring the file's version of before.
                for key in &gone.boards {
                    self.changes.forget(key);
                }
                if self.editing && self.edited_at().is_none() {
                    self.editor.let_go();
                    self.edit_first();
                }
            }
            Answer::List(_, Err(e)) => {
                self.boards.asking = false;
                // A phone is known only once it has said hello.
                let waits = matches!(e, Error::Api { status: 404, .. });
                if !waits {
                    self.say_error(&e);
                }
            }
            Answer::Groups(Ok(g)) => self.boards.groups = g,
            Answer::Groups(Err(_)) => {}
            Answer::Saved(key, body, Ok(e)) => {
                self.boards.saving = false;
                self.keep_saved(&key, *body, &e);
            }
            Answer::Saved(key, _, Err(e)) => {
                self.boards.saving = false;
                self.stay();
                let new = self.boards.find(&key);
                let new = new.is_none_or(|b| self.boards.list[b].file.is_empty());
                if refused(&e, "changed") {
                    let text = match new {
                        true => "screen-name-taken",
                        false => "screen-changed",
                    };
                    self.toast = Some((self.tr(text), col::warn(), Instant::now()));
                    if let Some(b) = self.boards.find(&key) {
                        self.boards.list[b].warned = true;
                    }
                } else if refused(&e, "device_taken") {
                    self.toast = Some((self.tr("device-taken"), col::warn(), Instant::now()));
                } else {
                    self.say_error(&e);
                }
            }
            Answer::Deleted(key, r) => {
                // Gone already is as well.
                let gone = matches!(&r, Ok(()) | Err(Error::Api { status: 404, .. }));
                match r {
                    Err(e) if !gone => self.say_error(&e),
                    _ => self.drop_board(&key),
                }
            }
            Answer::Told(Err(e)) => self.say_error(&e),
            Answer::Told(Ok(())) => {}
            Answer::Imported(Ok((places, tab, left))) => {
                self.boards.importing = false;
                for (file, rect) in places {
                    self.settings.windows.entry(file).or_default().rect = Some(rect);
                }
                self.settings.imported = true;
                // It is in no file of its own.
                if left.is_empty() {
                    self.settings.layout = None;
                }
                self.settings.page = tab;
                settings::save(&self.settings);
                if !left.is_empty() {
                    let args = [("names", left.join(", ").into())];
                    let text = self.i18n.trf("screens-left", &args);
                    self.toast = Some((text, col::warn(), Instant::now()));
                }
            }
            Answer::Imported(Err(e)) => {
                self.boards.importing = false;
                self.import_at = Some(Instant::now());
                self.say_error(&e);
            }
        }
    }

    /// Those that come with ScMon have names in the player's language.
    fn name_built_in(&self, list: &mut [ScreenEntry]) {
        for e in list.iter_mut().filter(|e| e.built_in) {
            let Some(s) = &mut e.screen else {
                continue;
            };
            s.name = match e.file.as_str() {
                "@phone" => self.tr("device-phone"),
                "@tablet" => self.tr("device-tablet"),
                "@telemetry" => self.tr("page-telemetry"),
                _ => continue,
            };
            for l in &mut s.layouts {
                l.name = match l.name.as_str() {
                    "Ship" => self.tr("layer-vehicle"),
                    "On foot" => self.tr("state-on-foot"),
                    "Telemetry" => self.tr("page-telemetry"),
                    _ => continue,
                };
            }
        }
    }

    fn say_error(&mut self, e: &Error) {
        let out = matches!(e, Error::Api { status: 401, .. });
        let access = out || refused(e, "insufficient_scope");
        if access {
            self.refused = self.needs_token(out);
        }
        let text = match access {
            true => self.tr("toast-no-access"),
            false => e.to_string(),
        };
        self.toast = Some((text, col::bad(), Instant::now()));
    }

    /// The player opens or closes a screen.
    pub(crate) fn open_board(&mut self, b: usize, open: bool) {
        let Some(file) = self.boards.list.get(b).map(|b| b.file.clone()) else {
            return;
        };
        if file.is_empty() || !self.boards.here {
            return;
        }
        if !open {
            self.boards.shut(&file, Instant::now());
        }
        self.ask_scmon(move |c| Answer::Told(c.open_screen(&file, open)));
    }

    /// Saves a screen; `file`: the name of a new one.
    pub(crate) fn save_board(&mut self, key: &str, file: Option<String>) {
        let Some(b) = self.boards.find(key).filter(|_| !self.boards.saving) else {
            return;
        };
        let b = &self.boards.list[b];
        let (file, revision) = match file {
            Some(f) => (f, "new".to_string()),
            None => {
                // The player knows that it was changed elsewhere, and saves this one.
                let theirs = b.theirs.clone().filter(|_| b.warned);
                (b.file.clone(), theirs.unwrap_or(b.revision.clone()))
            }
        };
        let (key, body) = (b.key.clone(), Box::new(b.body.clone()));
        self.boards.saving = true;
        self.ask_scmon(move |c| {
            let r = c.put_screen(&file, &revision, &body.profile());
            Answer::Saved(key, body, r)
        });
    }

    fn keep_saved(&mut self, key: &str, body: crate::boards::Body, e: &ScreenEntry) {
        if let Some(b) = self.boards.find(key) {
            self.place_again(b, &body);
        }
        self.boards.saved(key, body, e);
        self.dialog = None;
        let text = self
            .i18n
            .trf("screen-saved", &[("name", e.file.clone().into())]);
        self.toast = Some((text, col::ok(), Instant::now()));
        self.go_on_leaving();
    }

    pub(crate) fn delete_board(&mut self, key: &str) {
        let Some(b) = self.boards.find(key) else {
            return;
        };
        let file = self.boards.list[b].file.clone();
        if file.is_empty() {
            self.drop_board(key);
            return;
        }
        let key = key.to_string();
        self.ask_scmon(move |c| Answer::Deleted(key, c.delete_screen(&file)));
    }

    /// A screen is gone.
    fn drop_board(&mut self, key: &str) {
        let Some(b) = self.boards.find(key) else {
            return;
        };
        let gone = self.boards.list.remove(b);
        for l in &gone.body.layers {
            self.forget_pages(&l.id);
        }
        if self.settings.windows.remove(&gone.file).is_some() {
            settings::save(&self.settings);
        }
        self.changes.forget(key);
        self.editor.let_go();
        if self.editing && self.edited_at().is_none() {
            self.edit_first();
        }
    }

    /// The screens kept here before go to ScMon, once. On a fresh computer these are the ones that
    /// come with the app.
    fn import_old(&mut self, now: Instant) {
        let waits = self
            .import_at
            .is_some_and(|t| now.duration_since(t) < AGAIN);
        if cfg!(test)
            || self.settings.imported
            || !self.boards.here
            || self.boards.have.is_none()
            || self.boards.importing
            || waits
        {
            return;
        }
        let mut old = profiles::folder()
            .map(|d| profiles::all(&d))
            .unwrap_or_default();
        let mut active = self.settings.profile.clone();
        if let Some(l) = self.settings.layout.clone().filter(|_| active.is_empty()) {
            active = "My layout".into();
            old.insert(0, (active.clone(), l));
        }
        let own = self.boards.list.iter().any(|b| !b.built_in);
        if old.is_empty() {
            if own {
                self.settings.imported = true;
                settings::save(&self.settings);
                return;
            }
            old.push((profiles::STANDARD.into(), Default::default()));
        }
        if !old.iter().any(|(n, _)| *n == active) {
            let computer = old.iter().filter(|(_, l)| l.device.is_none());
            let first = computer.clone().find(|(n, _)| n == profiles::STANDARD);
            let first = first.or_else(|| computer.clone().next());
            active = first.map(|(n, _)| n.clone()).unwrap_or_default();
        }
        // The names as they are shown now.
        let keys = [
            "page-mfds",
            "page-interaction",
            "page-telemetry",
            "screen-new",
            "device-phone",
            "device-tablet",
        ];
        let names: BTreeMap<&str, String> = keys.iter().map(|k| (*k, self.tr(k))).collect();
        self.boards.importing = true;
        self.ask_scmon(move |c| {
            let come: Vec<_> = profiles::predefined().into_iter().map(|(_, l)| l).collect();
            let name = |k: &str| names.get(k).cloned().unwrap_or_else(|| k.to_string());
            let all = import::all(&old, &active, &come, name);
            let (mut places, mut left) = (Vec::new(), Vec::new());
            // The first one of the profile that was in use.
            let mut tab = String::new();
            for i in &all {
                match give(c, i) {
                    Ok(file) => {
                        let s = &i.screen;
                        let opens = s.source == ScreenSource::Tab && s.run_at != RunAt::Manual;
                        if opens && tab.is_empty() {
                            tab.clone_from(&file);
                        }
                        places.extend(i.window.map(|w| (file, w)));
                    }
                    // One that ScMon does not take keeps none of the others back.
                    Err(Error::Api { status: 400, .. }) => left.push(i.file.clone()),
                    Err(e) => return Answer::Imported(Err(e)),
                }
            }
            Answer::Imported(Ok((places, tab, left)))
        });
    }

    /// Who closes or leaves the editor is asked about what is not saved.
    pub(crate) fn go_on_leaving(&mut self) {
        let Some(what) = self.leave else {
            return;
        };
        let next = self.boards.list.iter().find(|b| b.dirty());
        match next.map(|b| (b.key.clone(), b.file.is_empty())) {
            Some((key, true)) => self.ask_file(&key),
            Some((key, false)) => self.save_board(&key, None),
            None => {
                self.leave = None;
                self.left_editor(what);
            }
        }
    }
}

/// Repaints while something is on its way.
pub fn waits(app: &CoPilot, ctx: &egui::Context) {
    if app.boards.saving || app.boards.importing {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}
