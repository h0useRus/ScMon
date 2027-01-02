//! The editor of the screens: at the left the list of them with their layers, and what belongs to
//! the one that is edited; the bar with saving under the canvas, and the questions it asks. The
//! canvas and its elements, at the right, are in [crate::canvasview].

use std::time::Instant;

use eframe::egui::{self, Align2, RichText, vec2};
use sc_ui::{col, icon};
use scmon_model::{RunAt, ScreenDevice, ScreenMode, ScreenSource, screen_file};

use crate::app::CoPilot;
use crate::boards::{At, Body, Layer, Op};
use crate::canvas::{BUILT_IN, Canvas, Edit, is_emergency};
use crate::canvasview::heading;

/// What comes after the question about unsaved screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    /// The dashboard again.
    Done,
    /// The main window closes.
    Close,
    /// The settings name another ScMon.
    Settings,
}

/// A question over the editor.
#[derive(Debug, Clone, PartialEq)]
pub enum Dialog {
    /// The file's name of a new screen: its key, the name.
    File(String, String),
    /// A copy of the screen: its key, and the copy's name and place.
    Copy(String, String, ScreenSource, Option<[i32; 4]>),
    Delete(String),
    Leave(Leave),
}

/// A display as a screen's file has it.
fn pixels(m: &crate::platform::Monitor) -> [i32; 4] {
    m.rect.map(|v| v.round() as i32)
}

/// The i18n keys of what a screen can be told.
fn run_key(at: RunAt) -> &'static str {
    match at {
        RunAt::GameStart => "run-game",
        RunAt::WorldEnter => "run-world",
        RunAt::CoPilotStart => "run-copilot",
        RunAt::ScMonStart => "run-scmon",
        RunAt::Manual => "run-manual",
    }
}

fn mode_key(m: ScreenMode) -> &'static str {
    match m {
        ScreenMode::Windowed => "mode-windowed",
        ScreenMode::Borderless => "mode-borderless",
        ScreenMode::BorderlessFullscreen => "mode-fullscreen",
    }
}

fn small(text: String) -> RichText {
    RichText::new(text).color(col::muted()).size(11.5)
}

impl CoPilot {
    // ---------------------------------------------------------- which one is edited

    /// The layer the editor works on.
    pub fn edited_at(&self) -> Option<At> {
        if !self.editing {
            return None;
        }
        let b = self.boards.find(&self.edit_at.0)?;
        let last = self.boards.list[b].body.layers.len().checked_sub(1)?;
        Some(At {
            b,
            l: self.edit_at.1.min(last),
        })
    }

    pub(crate) fn edit(&mut self, at: At) {
        let Some(b) = self.boards.list.get(at.b) else {
            return;
        };
        // One that comes with ScMon stays as it is: a copy of it is changed. One only looked at
        // goes with the next.
        let key = match b.built_in {
            true => {
                let mut body = b.body.clone();
                self.boards.drop_untouched("");
                body.name = self.boards.free_name(&body.name);
                self.boards.add_for_now(body)
            }
            false => {
                let key = b.key.clone();
                self.boards.drop_untouched(&key);
                key
            }
        };
        self.edit_at = (key, at.l);
        self.editor.let_go();
    }

    /// Opens the editor with the screen last edited there, else with the one that is shown; with
    /// none at all with a new one.
    pub(crate) fn edit_first(&mut self) {
        if self.boards.find(&self.edit_at.0).is_some() {
            return;
        }
        let own = (0..self.boards.list.len()).find(|b| !self.boards.list[*b].built_in);
        // One of a phone that comes with ScMon is not what the user wants to change first.
        let tab = (0..self.boards.list.len())
            .find(|b| self.boards.list[*b].body.source != ScreenSource::Application);
        match self.shown_tab().or(own).or(tab) {
            Some(b) => self.edit(self.boards.shown(b)),
            None => {
                let name = self.tr("screen-new");
                let body = self.one_layer(name, Canvas::new([1200.0, 900.0]));
                self.edit_at = (self.boards.add_for_now(body), 0);
                self.editor.let_go();
            }
        }
    }

    pub(crate) fn start_editing(&mut self) {
        self.editing = true;
        if let Some(b) = self.shown_tab() {
            self.edit(self.boards.shown(b));
        } else {
            self.edit_first();
        }
    }

    /// The editor's button: what is not saved is asked about first.
    pub(crate) fn toggle_editing(&mut self) {
        if !self.editing {
            self.start_editing();
        } else if !self.leave_asked(Leave::Done) {
            self.left_editor(Leave::Done);
        }
    }

    /// Asks what to do with the changes that are not saved; `false`: there are none.
    pub(crate) fn leave_asked(&mut self, what: Leave) -> bool {
        // A copy made only by opening the editor is no work to lose.
        self.boards.drop_untouched("");
        let asks = self.boards.dirty();
        if asks {
            self.dialog = Some(Dialog::Leave(what));
        }
        asks
    }

    pub(crate) fn left_editor(&mut self, what: Leave) {
        self.editing = false;
        self.dialog = None;
        self.leave = None;
        self.changes = Default::default();
        self.editor.let_go();
        // The tab last edited is the one shown.
        if let Some(b) = self.boards.find(&self.edit_at.0)
            && self.boards.list[b].body.source == ScreenSource::Tab
        {
            self.settings.page = self.boards.list[b].file.clone();
            crate::settings::save(&self.settings);
        }
        match what {
            Leave::Done => {}
            Leave::Close => {
                let root = egui::ViewportId::ROOT;
                let ctx = &self.cmd.ctx;
                ctx.send_viewport_cmd_to(root, egui::ViewportCommand::Close);
            }
            Leave::Settings => self.save_draft(),
        }
    }

    /// The editor is not left after all, nor the app.
    pub(crate) fn stay(&mut self) {
        self.leave = None;
        self.presence.quit = false;
    }

    // ------------------------------------------------------------------- changes

    /// Does these changes; what was before can be undone.
    pub fn apply_ops(&mut self, ops: Vec<Op>) {
        for op in ops {
            let b = op.board();
            let Some(board) = self.boards.list.get(b) else {
                continue;
            };
            let (key, before) = (board.key.clone(), board.body.clone());
            // Asked for now, not when the player needs it. A phone asks for its own.
            let emergency = before.source != ScreenSource::Application
                && match &op {
                    Op::Canvas(_, Edit::Add(k, _)) => is_emergency(k),
                    Op::Canvas(_, Edit::Paste(l)) => l.iter().any(|e| is_emergency(&e.kind)),
                    _ => false,
                };
            if !self.boards.apply(op.clone()) {
                continue;
            }
            let count = self.boards.list[b].body.layers.len();
            // The new or moved layer is the one that is edited.
            let to = match &op {
                Op::AddLayer(..) => Some(count - 1),
                Op::CopyLayer(at, _) => Some(at.l + 1),
                Op::MoveLayer(at, true) => Some(at.l - 1),
                Op::MoveLayer(at, false) => Some(at.l + 1),
                Op::RemoveLayer(at) => Some(at.l.min(count - 1)),
                _ => None,
            };
            if let Some(l) = to {
                self.edit_at = (key.clone(), l);
                self.editor.let_go();
            }
            self.changes.keep(&key, before, &op, Instant::now());
            if emergency && !self.may_emergency() {
                self.ask_emergency();
            }
        }
    }

    /// The screen is saved as `new`: a place, size or pin chosen here counts more than where its
    /// window was moved by hand.
    pub(crate) fn place_again(&mut self, b: usize, new: &Body) {
        let board = &self.boards.list[b];
        let (Some(was), Some(own)) = (board.in_file(), self.settings.windows.get_mut(&board.file))
        else {
            return;
        };
        let moved = (was.source, was.monitor, was.size, was.mode)
            != (new.source, new.monitor, new.size, new.mode);
        if moved && own.rect.take().is_some() {
            self.windows.renew(&board.key);
        }
        if was.on_top != new.on_top {
            own.on_top = None;
        }
        crate::settings::save(&self.settings);
    }

    fn one_layer(&self, name: String, canvas: Canvas) -> Body {
        Body {
            size: canvas.size,
            layers: vec![Layer {
                name: self.tr("layer-first"),
                canvas,
                ..Default::default()
            }],
            name: self.boards.free_name(&name),
            ..Default::default()
        }
    }

    /// A new screen with one layer, open in the editor.
    fn new_board(&mut self, name: String, canvas: Canvas) {
        let body = self.one_layer(name, canvas);
        self.edit_at = (self.boards.add(body), 0);
        self.editor.let_go();
    }

    /// Asks for the name of a new screen's file.
    pub(crate) fn ask_file(&mut self, key: &str) {
        let Some(b) = self.boards.find(key) else {
            return;
        };
        let wanted = screen_file(&self.boards.list[b].body.name);
        let wanted = wanted.unwrap_or_else(|| "Screen".into());
        let taken = |n: &String| {
            let same = |b: &crate::boards::Board| b.file.to_lowercase() == n.to_lowercase();
            self.boards.list.iter().any(same)
        };
        let file = std::iter::once(wanted.clone())
            .chain((2..).map(|i| format!("{wanted} {i}")))
            .find(|n| !taken(n))
            .unwrap_or_default();
        self.dialog = Some(Dialog::File(key.to_string(), file));
    }

    fn save_edited(&mut self) {
        let Some(at) = self.edited_at() else {
            return;
        };
        let b = &self.boards.list[at.b];
        let key = b.key.clone();
        if b.file.is_empty() {
            self.ask_file(&key);
        } else {
            self.save_board(&key, None);
        }
    }

    // --------------------------------------------------------------------- words

    /// The displays a screen can be on: those of ScMon's computer, known only there.
    fn displays(&self) -> Vec<crate::platform::Monitor> {
        match self.boards.here {
            true => crate::platform::monitors(),
            false => Vec::new(),
        }
    }

    /// Where a screen is shown.
    pub(crate) fn place_of(&self, source: ScreenSource, monitor: Option<[i32; 4]>) -> String {
        match (source, monitor) {
            (ScreenSource::Tab, _) => self.tr("source-tab"),
            (ScreenSource::Window, _) => self.tr("source-window"),
            (ScreenSource::Monitor, Some([.., w, h])) => {
                let size = format!("{w} × {h}");
                let all = self.displays();
                let n = all.iter().position(|m| Some(pixels(m)) == monitor);
                // Two of a size are told apart by their number, from left to right.
                let Some(n) = n else {
                    // Linux does not tell which there are, nor does another computer.
                    if all.is_empty() {
                        return size;
                    }
                    return self
                        .i18n
                        .trf("source-display-gone", &[("size", size.into())]);
                };
                let key = match monitor {
                    Some([0, 0, ..]) => "source-display-main",
                    _ => "source-display",
                };
                let args = [("n", self.num(n as i64 + 1).into()), ("size", size.into())];
                self.i18n.trf(key, &args)
            }
            (ScreenSource::Monitor, None) => self.tr("source-main-display"),
            (ScreenSource::Application, _) => self.tr("source-app"),
            (ScreenSource::Remote, _) => self.tr("source-remote"),
        }
    }

    pub(crate) fn source_glyph(source: ScreenSource) -> &'static str {
        match source {
            ScreenSource::Tab => icon::BROWSERS,
            ScreenSource::Window => icon::ARROW_SQUARE_OUT,
            ScreenSource::Monitor | ScreenSource::Remote => icon::MONITOR,
            ScreenSource::Application => icon::DEVICE_MOBILE,
        }
    }

    /// A state's name, one this version does not know as it is.
    fn state_name(&self, state: &str) -> String {
        let key = format!("state-{}", state.replace('_', "-"));
        let text = self.tr(&key);
        if text == key { state.to_string() } else { text }
    }

    // ------------------------------------------------------------------ the list

    /// Left of the canvas: the screens with their layers, what is done with a whole one, and the
    /// layer's and the screen's own.
    pub(crate) fn board_list(&mut self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // The scroll bar lies over the right edge.
                ui.set_max_width(ui.available_width() - 10.0);
                self.all_boards(ui, ops);
                if let Some(at) = self.edited_at() {
                    self.layer_tools(ui, at, ops);
                    self.screen_tools(ui, at, ops);
                }
            });
    }

    fn all_boards(&mut self, ui: &mut egui::Ui, ops: &mut Vec<Op>) {
        heading(ui, &self.tr("screens"));
        let now = self.edited_at();
        let mut go = None;
        for b in 0..self.boards.list.len() {
            let board = &self.boards.list[b];
            let own = now.is_some_and(|at| at.b == b);
            let mark = match (board.built_in, board.dirty()) {
                (true, _) => format!("  ({})", self.tr("built-in")),
                (_, true) => "  •".to_string(),
                _ => String::new(),
            };
            let text = format!(
                "{}  {}{mark}",
                Self::source_glyph(board.body.source),
                board.body.name
            );
            let color = if own { col::text() } else { col::muted() };
            let r = ui.selectable_label(own, RichText::new(text).color(color).size(14.0));
            let mut tip = self.place_of(board.body.source, board.body.monitor);
            if board.built_in {
                tip = format!("{tip}\n{}", self.tr("screen-built-in"));
            }
            if self.display_missing(b) {
                tip = format!("{tip}\n{}", self.tr("screen-no-display"));
            }
            if r.on_hover_text(tip).clicked() && !own {
                go = Some(self.boards.shown(b));
            }
            if !own {
                continue;
            }
            let at = now.unwrap_or(At { b, l: 0 });
            for (l, layer) in board.body.layers.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    let text = match l {
                        0 => format!("{}  ({})", layer.name, self.tr("layer-default")),
                        _ => layer.name.clone(),
                    };
                    let here = at.l == l;
                    let text = RichText::new(text).size(13.0);
                    if ui.selectable_label(here, text).clicked() && !here {
                        go = Some(At { b, l });
                    }
                });
            }
            self.layer_buttons(ui, at, ops);
            ui.add_space(4.0);
        }
        for (file, why) in &self.boards.broken {
            let text = format!("{}  {file}", icon::WARNING);
            ui.label(RichText::new(text).color(col::warn()).size(13.0))
                .on_hover_text(why);
        }
        if let Some(at) = go {
            self.edit(at);
        }
        ui.add_space(6.0);
        ui.separator();
        self.new_menu(ui);
        let Some(at) = self.edited_at() else {
            return;
        };
        let b = &self.boards.list[at.b];
        let (key, name) = (b.key.clone(), b.body.name.clone());
        let (source, monitor) = (b.body.source, b.body.monitor);
        let copy = format!("{}  {}", icon::COPY, self.tr("screen-copy"));
        if ui.button(copy).clicked() {
            let name = self.boards.free_name(&name);
            self.dialog = Some(Dialog::Copy(key.clone(), name, source, monitor));
        }
        let delete = format!("{}  {}", icon::TRASH, self.tr("screen-delete"));
        if ui.button(delete).clicked() {
            self.dialog = Some(Dialog::Delete(key));
        }
    }

    /// Under the layers: a new one, a copy, the order, delete.
    fn layer_buttons(&self, ui: &mut egui::Ui, at: At, ops: &mut Vec<Op>) {
        let count = self.boards.list[at.b].body.layers.len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(18.0);
            ui.menu_button(icon::PLUS, |ui| {
                if let Some((name, canvas)) = self.templates(ui, self.tr("layer-new")) {
                    ops.push(Op::AddLayer(at.b, name, canvas));
                    ui.close();
                }
            })
            .response
            .on_hover_text(self.tr("layer-add"));
            let mut button = |glyph: &str, key: &str, can: bool, op: Op| {
                let r = ui.add_enabled(can, egui::Button::new(glyph));
                if r.on_hover_text(self.tr(key)).clicked() {
                    ops.push(op);
                }
            };
            let name = self.boards.layer(at).map(|l| l.name.clone());
            let args = [("name", name.unwrap_or_default().into())];
            let copy = self.i18n.trf("layer-copy-name", &args);
            button(icon::COPY, "layer-copy", true, Op::CopyLayer(at, copy));
            button(
                icon::ARROW_UP,
                "layer-up",
                at.l > 0,
                Op::MoveLayer(at, true),
            );
            let down = at.l + 1 < count;
            button(
                icon::ARROW_DOWN,
                "layer-down",
                down,
                Op::MoveLayer(at, false),
            );
            button(icon::TRASH, "layer-delete", count > 1, Op::RemoveLayer(at));
        });
    }

    /// Empty, or one of the templates; the one clicked.
    fn templates(&self, ui: &mut egui::Ui, empty: String) -> Option<(String, Canvas)> {
        let mut new = None;
        let size = self.edited_at().map(|at| self.boards.list[at.b].body.size);
        let size = size.unwrap_or([1200.0, 900.0]);
        if ui.button(self.tr("canvas-empty")).clicked() {
            new = Some((empty, Canvas::new(size)));
        }
        ui.separator();
        for id in BUILT_IN {
            let name = self.tr(&format!("page-{id}"));
            if ui.button(&name).clicked()
                && let Some(canvas) = Canvas::built_in(id)
            {
                new = Some((name, canvas));
            }
        }
        if ui.button(self.tr("canvas-wide")).clicked() {
            let widest = crate::platform::monitors()
                .into_iter()
                .map(|m| [m.rect[2], m.rect[3]])
                .max_by(|a, b| (a[0] / a[1]).total_cmp(&(b[0] / b[1])));
            let wide = widest.unwrap_or([1920.0, 720.0]);
            new = Some((self.tr("canvas-wide-name"), Canvas::wide(wide)));
        }
        new
    }

    fn new_menu(&mut self, ui: &mut egui::Ui) {
        let text = format!("{}  {}", icon::PLUS, self.tr("canvas-new"));
        let mut new = None;
        let mut device = None;
        ui.menu_button(text, |ui| {
            new = self.templates(ui, self.tr("screen-new"));
            ui.separator();
            for (name, phone, size) in crate::devices::templates(self) {
                if ui.button(&name).clicked() {
                    device = Some((name, phone, size));
                }
            }
            if new.is_some() || device.is_some() {
                ui.close();
            }
        });
        if let Some((name, canvas)) = new {
            self.new_board(name, canvas);
        } else if let Some((name, phone, size)) = device {
            let name = self.boards.free_name(&name);
            let layer = |key: &str, foot: bool| Layer {
                name: self.tr(key),
                activate: match foot {
                    true => vec!["on_foot".into(), "eva".into()],
                    false => Vec::new(),
                },
                canvas: Canvas::device(size, phone, foot),
                ..Default::default()
            };
            let body = Body {
                name,
                size,
                source: ScreenSource::Application,
                layers: vec![layer("layer-vehicle", false), layer("state-on-foot", true)],
                ..Default::default()
            };
            self.edit_at = (self.boards.add(body), 0);
            self.editor.let_go();
        }
    }

    // ------------------------------------------------------------------- the bar

    /// Under the canvas: how it works, saving, undo and the way out.
    pub fn editor_bar(&mut self, ui: &mut egui::Ui) {
        sc_ui::boxed(ui, 4, egui::Margin::symmetric(10, 8), |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(small(self.tr("canvas-hint"))).wrap());
            ui.add_space(4.0);
            let row = vec2(ui.available_width(), 34.0);
            let line = egui::Layout::right_to_left(egui::Align::Center);
            ui.allocate_ui_with_layout(row, line, |ui| {
                let done = format!("{}  {}", icon::CHECK, self.tr("layout-done"));
                if ui.button(done).clicked() {
                    self.toggle_editing();
                }
                let at = self.edited_at();
                let board = at.map(|at| &self.boards.list[at.b]);
                let can = board.is_some_and(|b| b.dirty()) && !self.boards.saving;
                let file = board.map(|b| b.file.clone()).unwrap_or_default();
                let save = format!("{}  {}", icon::FLOPPY_DISK, self.tr("screen-save"));
                let r = ui.add_enabled(can, egui::Button::new(save));
                if r.clicked() {
                    self.save_edited();
                }
                for (back, glyph, tip) in [
                    (false, icon::ARROW_U_UP_RIGHT, "redo"),
                    (true, icon::ARROW_U_UP_LEFT, "undo"),
                ] {
                    let can = self.changes.can(back);
                    let r = ui.add_enabled(can, egui::Button::new(glyph));
                    if r.on_hover_text(self.tr(tip)).clicked() {
                        self.undo(back);
                    }
                }
                let text = match (file.is_empty(), can) {
                    (true, _) => self.tr("screen-not-saved"),
                    (false, true) => self.i18n.trf("screen-unsaved", &[("name", file.into())]),
                    (false, false) => format!("{file}.xml"),
                };
                ui.label(small(text));
            });
        });
    }

    // --------------------------------------------------- what belongs to a screen

    /// Places to choose from; the one clicked.
    fn source_choice(
        &self,
        ui: &mut egui::Ui,
        source: ScreenSource,
        monitor: Option<[i32; 4]>,
    ) -> Option<(ScreenSource, Option<[i32; 4]>)> {
        let mut all = vec![(ScreenSource::Tab, None), (ScreenSource::Window, None)];
        let displays = self.displays();
        all.extend(
            displays
                .iter()
                .map(|m| (ScreenSource::Monitor, Some(pixels(m)))),
        );
        // One that is switched off now.
        if source == ScreenSource::Monitor && !all.contains(&(source, monitor)) {
            all.push((source, monitor));
        }
        all.push((ScreenSource::Application, None));
        let mut chosen = None;
        for (s, m) in all {
            let text = format!("{}  {}", Self::source_glyph(s), self.place_of(s, m));
            let on = s == source && m == monitor;
            if ui.selectable_label(on, text).clicked() && !on {
                chosen = Some((s, m));
            }
        }
        chosen
    }

    /// The screen that is edited: its name, place, size and when it opens.
    pub(crate) fn screen_tools(&mut self, ui: &mut egui::Ui, at: At, ops: &mut Vec<Op>) {
        let board = &self.boards.list[at.b];
        let (body, key, file) = (board.body.clone(), board.key.clone(), board.file.clone());
        heading(ui, &self.tr("screen-new"));
        let mut name = body.name.clone();
        ui.label(small(self.tr("screen-rename")));
        let field = sc_ui::text_field(&mut name)
            .id(egui::Id::unique(("board-name", &key)))
            .char_limit(60)
            .desired_width(225.0);
        if ui.add(field).changed() {
            ops.push(Op::Rename(at.b, name));
        }
        ui.add_space(4.0);
        ui.label(small(self.tr("screen-where")));
        if let Some((s, m)) = self.source_choice(ui, body.source, body.monitor) {
            ops.push(Op::Source(at.b, s, m));
        }
        if self.display_missing(at.b) {
            let text = RichText::new(self.tr("screen-no-display")).color(col::warn());
            ui.add(egui::Label::new(text.size(11.5)).wrap());
        }
        let same = |b: &&crate::boards::Board| {
            b.key != key
                && body.source == ScreenSource::Monitor
                && b.body.source == ScreenSource::Monitor
                && b.body.monitor == body.monitor
                && b.body.run_at != RunAt::Manual
        };
        if let Some(o) = self.boards.list.iter().find(same) {
            let args = [("name", o.body.name.clone().into())];
            let text = RichText::new(self.i18n.trf("screen-same-display", &args));
            ui.add(egui::Label::new(text.color(col::warn()).size(11.5)).wrap());
        }
        if body.source == ScreenSource::Application {
            ui.add_space(4.0);
            self.device_choice(ui, at.b, &body, ops);
        }
        ui.add_space(4.0);
        ui.label(small(self.tr("screen-size")));
        self.board_size(ui, at.b, &body, ops);
        if matches!(body.source, ScreenSource::Window | ScreenSource::Monitor) {
            ui.add_space(4.0);
            ui.label(small(self.tr("screen-mode")));
            for m in ScreenMode::ALL {
                let on = *m == body.mode;
                if ui.selectable_label(on, self.tr(mode_key(*m))).clicked() && !on {
                    ops.push(Op::Mode(at.b, *m));
                }
            }
            let mut top = body.on_top.unwrap_or(self.settings.always_on_top);
            let label = self.tr("screen-on-top");
            if ui.add(sc_ui::switch(&mut top, label)).changed() {
                ops.push(Op::OnTop(at.b, top));
            }
        }
        if body.source != ScreenSource::Application {
            ui.add_space(4.0);
            ui.label(small(self.tr("screen-opens")));
            egui::ComboBox::from_id_salt("run-at")
                .width(225.0)
                .selected_text(self.tr(run_key(body.run_at)))
                .show_ui(ui, |ui| {
                    for r in RunAt::ALL {
                        let on = *r == body.run_at;
                        if ui.selectable_label(on, self.tr(run_key(*r))).clicked() && !on {
                            ops.push(Op::RunAt(at.b, *r));
                        }
                    }
                });
        }
        if self.boards.here && !file.is_empty() && board_window(body.source) {
            ui.add_space(4.0);
            let open = self.boards.open(at.b);
            let (glyph, key) = match open {
                true => (icon::X, "screen-close"),
                false => (icon::ARROW_SQUARE_OUT, "screen-open"),
            };
            if ui.button(format!("{glyph}  {}", self.tr(key))).clicked() {
                self.open_board(at.b, !open);
            }
            self.reset_button(ui, &file);
        }
    }

    /// Back to where its file says, when the window was moved by hand.
    pub(crate) fn reset_button(&mut self, ui: &mut egui::Ui, file: &str) {
        let moved = self.settings.windows.get(file);
        if moved.is_none_or(|w| w.rect.is_none() && w.on_top.is_none()) {
            return;
        }
        let glyph = icon::ARROW_COUNTER_CLOCKWISE;
        let text = format!("{glyph}  {}", self.tr("screen-first-size"));
        if ui.button(text).clicked() {
            self.settings.windows.remove(file);
            let b = self.boards.list.iter().find(|b| b.file == file);
            if let Some(key) = b.map(|b| b.key.clone()) {
                self.windows.renew(&key);
            }
            crate::settings::save(&self.settings);
        }
    }

    /// The size, by hand or as one of the displays.
    fn board_size(&mut self, ui: &mut egui::Ui, b: usize, body: &Body, ops: &mut Vec<Op>) {
        let mut size = self.editor.size.unwrap_or(body.size);
        let (least, most) = scmon_model::SCREEN_SIDES;
        ui.horizontal(|ui| {
            let value = |v| {
                egui::DragValue::new(v)
                    .speed(2.0)
                    .max_decimals(0)
                    .range(least..=most)
                    .update_while_editing(false)
            };
            let [w, h] = &mut size;
            let x = ui.add(value(w));
            ui.label(RichText::new("×").color(col::muted()));
            let y = ui.add(value(h));
            let hint = self.tr("screen-size-hint");
            let (x, y) = (x.on_hover_text(&hint), y.on_hover_text(&hint));
            let held = x.dragged() || y.dragged();
            self.editor.size = held.then_some(size);
            if !held && size != body.size {
                ops.push(Op::Size(b, size));
            }
        });
        if body.source != ScreenSource::Application {
            ui.horizontal_wrapped(|ui| {
                let mut sizes: Vec<[f32; 2]> = Vec::new();
                for m in self.displays() {
                    let size = [m.rect[2], m.rect[3]];
                    if !sizes.contains(&size) {
                        sizes.push(size);
                    }
                }
                for [w, h] in sizes {
                    let on = body.size == [w, h];
                    let r = ui.selectable_label(on, format!("{}  {w:.0} × {h:.0}", icon::MONITOR));
                    if r.on_hover_text(self.tr("canvas-as-display")).clicked() && !on {
                        ops.push(Op::Size(b, [w, h]));
                    }
                }
            });
        }
        ui.add_space(4.0);
        ui.label(small(self.tr("screen-scale")));
        let now = body.scale.unwrap_or(1.0) * 100.0;
        let mut percent = now;
        let (least, most) = scmon_model::SCREEN_SCALES;
        let value = egui::DragValue::new(&mut percent)
            .speed(0.5)
            .max_decimals(0)
            .suffix(" %")
            .range(least * 100.0..=most * 100.0)
            .update_while_editing(false);
        let r = ui.add(value).on_hover_text(self.tr("screen-scale-hint"));
        if r.changed() && percent != now {
            ops.push(Op::Scale(b, percent / 100.0));
        }
    }

    /// The phone or tablet a screen is for: one of those ScMon knows, or any.
    fn device_choice(&mut self, ui: &mut egui::Ui, b: usize, body: &Body, ops: &mut Vec<Op>) {
        ui.label(small(self.tr("screen-device")));
        let chosen = body.device.as_ref().map(|d| d.id.clone());
        let none = ui.selectable_label(chosen.is_none(), self.tr("screen-device-none"));
        if none.clicked() && chosen.is_some() {
            ops.push(Op::Device(b, None));
        }
        let mut known = self.devices.mobiles();
        // One that ScMon has forgotten.
        if let Some(d) = &body.device
            && !known.iter().any(|k| k.0 == d.id)
        {
            known.push((d.id.clone(), d.name.clone(), [0.0; 2]));
        }
        for (id, name, size) in known {
            let on = chosen.as_ref() == Some(&id);
            let text = format!("{}  {name}", icon::DEVICE_MOBILE);
            if ui.selectable_label(on, text).clicked() && !on {
                ops.push(Op::Device(b, Some(ScreenDevice { id, name })));
                if size[0] > 0.0 && size != body.size {
                    ops.push(Op::Size(b, size));
                }
            }
        }
        ui.add(egui::Label::new(small(self.tr("screen-device-hint"))).wrap());
    }

    /// The layer that is edited: its name, and the states it is for.
    pub(crate) fn layer_tools(&mut self, ui: &mut egui::Ui, at: At, ops: &mut Vec<Op>) {
        let Some(l) = self.boards.layer(at).cloned() else {
            return;
        };
        heading(ui, &self.tr("layer-new"));
        ui.label(small(self.tr("screen-rename")));
        let mut name = l.name.clone();
        let field = sc_ui::text_field(&mut name)
            .id(egui::Id::unique(("layer-name", &l.id)))
            .char_limit(60)
            .desired_width(225.0);
        if ui.add(field).changed() {
            ops.push(Op::RenameLayer(at, name));
        }
        if self.clip.is_some() {
            let text = format!("{}  {}", icon::CLIPBOARD, self.tr("panel-paste"));
            if ui.button(text).clicked()
                && let Some(clip) = self.clip.clone()
            {
                ops.push(Op::Canvas(at, Edit::Paste(clip)));
            }
        }
        ui.add_space(4.0);
        ui.label(small(self.tr("layer-states")));
        let hint = match (at.l, l.activate.is_empty()) {
            (0, _) => "layer-states-first",
            (_, true) => "layer-states-none",
            _ => "layer-states-order",
        };
        ui.add(egui::Label::new(small(self.tr(hint))).wrap());
        let now = self.boards.states().to_vec();
        let mut groups = self.boards.groups.clone();
        // Those that ScMon does not name any more.
        let known = |s: &String| groups.iter().any(|g| g.states.contains(s));
        let other: Vec<String> = l.activate.iter().filter(|s| !known(s)).cloned().collect();
        if !other.is_empty() {
            groups.push(scmon_model::GameStateGroup {
                group: "other".into(),
                states: other,
            });
        }
        for g in groups {
            let count = g.states.iter().filter(|s| l.activate.contains(s)).count();
            let key = format!("states-{}", g.group.replace('_', "-"));
            let mut title = self.tr(&key);
            if count > 0 {
                title = format!("{title}  ({count})");
            }
            egui::CollapsingHeader::new(RichText::new(title).size(13.0))
                .id_salt(("states", &g.group))
                .default_open(g.group == "place")
                .show(ui, |ui| {
                    for s in &g.states {
                        let mut on = l.activate.contains(s);
                        // What holds in the game at this moment.
                        let color = match now.contains(s) {
                            true => col::glow(),
                            false => col::text(),
                        };
                        if sc_ui::tick(ui, &mut on, &self.state_name(s), color).changed() {
                            ops.push(Op::State(at, s.clone(), on));
                        }
                    }
                });
        }
    }

    // ------------------------------------------------------------------ questions

    pub(crate) fn editor_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        let title = match &d {
            Dialog::File(..) => "screen-save",
            Dialog::Copy(..) => "screen-copy",
            Dialog::Delete(_) => "screen-delete",
            Dialog::Leave(_) => "screens-unsaved",
        };
        let mut pressed = None;
        let mut open = true;
        egui::Window::new(self.tr(title))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                let mut can = true;
                let buttons: Vec<sc_ui::DialogButton> = match &mut d {
                    Dialog::File(_, file) => {
                        ui.label(self.tr("screen-file"));
                        ui.add(sc_ui::text_field(file).char_limit(60).desired_width(340.0));
                        can = screen_file(file).as_ref() == Some(file);
                        if !can {
                            ui.label(RichText::new(self.tr("screen-file-bad")).color(col::warn()));
                        }
                        vec![
                            sc_ui::DialogButton::primary(self.tr("save")),
                            sc_ui::DialogButton::secondary(self.tr("cancel")),
                        ]
                    }
                    Dialog::Copy(_, name, source, monitor) => {
                        ui.label(self.tr("screen-rename"));
                        ui.add(sc_ui::text_field(name).char_limit(60).desired_width(340.0));
                        ui.add_space(6.0);
                        ui.label(self.tr("screen-where"));
                        if let Some(to) = self.source_choice(ui, *source, *monitor) {
                            (*source, *monitor) = to;
                        }
                        can = !name.trim().is_empty();
                        vec![
                            sc_ui::DialogButton::primary(self.tr("screen-copy-do")),
                            sc_ui::DialogButton::secondary(self.tr("cancel")),
                        ]
                    }
                    Dialog::Delete(key) => {
                        let b = self.boards.find(key);
                        let name = b.map(|b| self.boards.list[b].body.name.clone());
                        let args = [("name", name.unwrap_or_default().into())];
                        ui.label(self.i18n.trf("screen-delete-sure", &args));
                        vec![
                            sc_ui::DialogButton::primary(self.tr("screen-delete")),
                            sc_ui::DialogButton::secondary(self.tr("cancel")),
                        ]
                    }
                    Dialog::Leave(_) => {
                        let dirty = self.boards.list.iter().filter(|b| b.dirty());
                        for b in dirty {
                            ui.label(RichText::new(&b.body.name).color(col::text()));
                        }
                        vec![
                            sc_ui::DialogButton::primary(self.tr("save")),
                            sc_ui::DialogButton::secondary(self.tr("screens-discard")),
                            sc_ui::DialogButton::secondary(self.tr("cancel")),
                        ]
                    }
                };
                ui.add_space(10.0);
                let clicked = sc_ui::dialog_buttons(ui, &buttons);
                let enter = matches!(d, Dialog::File(..) | Dialog::Copy(..))
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                pressed = clicked.or(enter.then_some(0)).filter(|i| *i > 0 || can);
            });
        let cancel = !open || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        match (pressed, d) {
            _ if cancel => self.stay(),
            (None, d) => self.dialog = Some(d),
            (Some(0), Dialog::File(key, file)) => {
                // It stays until the file is there: the name may be taken.
                self.save_board(&key, Some(file.clone()));
                self.dialog = Some(Dialog::File(key, file));
            }
            (Some(0), Dialog::Copy(key, name, source, monitor)) => {
                if let Some(b) = self.boards.find(&key) {
                    let mut body = self.boards.list[b].body.clone();
                    body.name = name;
                    // A device has one screen.
                    body.device = None;
                    body.show_on(source, monitor);
                    self.edit_at = (self.boards.add(body), 0);
                    self.editor.let_go();
                }
            }
            (Some(0), Dialog::Delete(key)) => self.delete_board(&key),
            (Some(0), Dialog::Leave(what)) => {
                self.leave = Some(what);
                self.go_on_leaving();
            }
            (Some(1), Dialog::Leave(what)) => {
                let changed = self.boards.list.iter().filter(|b| b.dirty());
                let layers = changed.flat_map(|b| b.body.layers.iter().map(|l| l.id.clone()));
                let layers: Vec<String> = layers.collect();
                self.boards.revert();
                for id in layers {
                    self.forget_pages(&id);
                }
                self.left_editor(what);
            }
            _ => self.stay(),
        }
    }
}

/// Whether ScMon opens and closes such a screen when the player says so.
fn board_window(s: ScreenSource) -> bool {
    matches!(
        s,
        ScreenSource::Tab | ScreenSource::Window | ScreenSource::Monitor
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boards::tests::{body, with_boards};
    use scmon_model::{ScreenEntry, ScreenLayout, ScreenProfile};

    fn empty_profile(name: &str) -> ScreenProfile {
        ScreenProfile {
            name: name.into(),
            width: 800.0,
            height: 600.0,
            layouts: vec![ScreenLayout::default()],
            ..Default::default()
        }
    }

    fn app() -> CoPilot {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        CoPilot::new(&cc, Default::default())
    }

    #[test]
    fn every_state_has_a_name() {
        let app = app();
        for (group, states) in scmon_model::GAME_STATES {
            let key = format!("states-{}", group.replace('_', "-"));
            assert_ne!(app.tr(&key), key);
            assert!(states.iter().all(|s| app.state_name(s) != *s));
        }
    }

    #[test]
    fn without_any_screen_there_is_a_new_one() {
        let mut app = app();
        app.start_editing();
        assert_eq!(app.edited_at(), Some(At { b: 0, l: 0 }));
        // Nothing was done to it: nothing is asked.
        app.toggle_editing();
        assert!(!app.editing && app.boards.list.is_empty() && app.dialog.is_none());
    }

    #[test]
    fn one_of_scmon_is_changed_as_a_copy() {
        let mut app = app();
        let entry = ScreenEntry {
            file: "@telemetry".into(),
            built_in: true,
            screen: Some(empty_profile("Telemetry")),
            ..Default::default()
        };
        app.boards.take(vec![entry]);
        app.start_editing();
        let at = app.edited_at().unwrap();
        assert!(!app.boards.list[at.b].built_in && app.boards.list[at.b].file.is_empty());
        app.apply_ops(vec![Op::Canvas(at, Edit::Add("ship.gear".into(), None))]);
        app.toggle_editing();
        assert!(app.editing);
        assert_eq!(app.dialog, Some(Dialog::Leave(Leave::Done)));
        app.ask_file(&app.boards.list[at.b].key.clone());
        let Some(Dialog::File(_, file)) = &app.dialog else {
            panic!("{:?}", app.dialog);
        };
        assert_eq!(file, "Telemetry");
    }

    #[test]
    fn the_layer_that_is_edited_follows_the_changes() {
        let mut app = app();
        let c = Canvas::new([800.0, 600.0]);
        with_boards(&mut app, &[body("A", &[c.clone(), c.clone(), c])]);
        app.start_editing();
        let at = |l| At { b: 0, l };
        app.edit(at(1));
        app.apply_ops(vec![Op::MoveLayer(at(1), false)]);
        assert_eq!(app.edited_at(), Some(at(2)));
        app.apply_ops(vec![Op::CopyLayer(at(2), "Copy".into())]);
        assert_eq!(app.edited_at(), Some(at(3)));
        app.apply_ops(vec![Op::RemoveLayer(at(3))]);
        assert_eq!(app.edited_at(), Some(at(2)));
    }

    #[test]
    fn looking_at_those_of_scmon_leaves_nothing() {
        let mut app = app();
        let entry = |file: &str| ScreenEntry {
            file: file.into(),
            built_in: true,
            screen: Some(empty_profile(file)),
            ..Default::default()
        };
        app.boards.take(vec![entry("@phone"), entry("@tablet")]);
        app.start_editing();
        for file in ["@phone", "@tablet", "@phone"] {
            let b = app.boards.list.iter().position(|b| b.file == file);
            app.edit(At {
                b: b.unwrap(),
                l: 0,
            });
            assert_eq!(app.boards.list.len(), 3);
            let at = app.edited_at().unwrap();
            assert_eq!(app.boards.list[at.b].body.name, file);
        }
        // A click on its own layer keeps it.
        app.edit(app.edited_at().unwrap());
        assert_eq!(app.boards.list.len(), 3);
    }

    #[test]
    fn what_is_chosen_here_counts_more_than_a_window_moved_by_hand() {
        let mut app = app();
        with_boards(&mut app, &[body("A", &[Canvas::new([800.0, 600.0])])]);
        let moved = crate::settings::WindowPlace {
            rect: Some([1.0, 2.0, 300.0, 400.0]),
            on_top: Some(true),
        };
        let mut after = |op: Op| {
            app.settings.windows.insert("A".into(), moved.clone());
            app.apply_ops(vec![op]);
            // Not before it is saved: it may be undone.
            assert_eq!(app.settings.windows["A"], moved);
            let body = app.boards.list[0].body.clone();
            app.place_again(0, &body);
            app.boards.revert();
            let w = &app.settings.windows["A"];
            (w.rect.is_some(), w.on_top.is_some())
        };
        assert_eq!(after(Op::Rename(0, "B".into())), (true, true));
        assert_eq!(after(Op::OnTop(0, false)), (true, false));
        assert_eq!(after(Op::Size(0, [700.0, 500.0])), (false, true));
        let there = Op::Source(0, ScreenSource::Monitor, Some([0, 0, 800, 600]));
        assert_eq!(after(there), (false, false));
    }

    #[test]
    fn another_scmon_waits_for_the_answer_about_unsaved_screens() {
        let mut app = app();
        with_boards(&mut app, &[body("A", &[Canvas::new([800.0, 600.0])])]);
        app.start_editing();
        app.apply_ops(vec![Op::Rename(0, "B".into())]);
        app.open_settings();
        app.draft.url = "http://127.0.0.1:1".into();
        app.presence.quit = true;
        assert!(app.leave_asked(Leave::Settings));
        // Cancelled: all is as it was, and closing the main window later is not the end.
        app.stay();
        assert!(app.editing && app.boards.dirty() && !app.presence.quit);
        assert_ne!(app.settings.url, app.draft.url);
        app.boards.revert();
        app.left_editor(Leave::Settings);
        assert!(!app.editing && app.boards.list.is_empty());
        assert_eq!(app.settings.url, app.draft.url);
    }
}
