//! The player's screens as SC Co-Pilot shows and edits them. ScMon keeps them, one file each
//! ([`scmon_model::ScreenProfile`]), and says which are open and which of their layers is shown;
//! here a layer is a canvas in the screen's own points. A change stays here until the player
//! saves it.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use scmon_client::Error;
use scmon_model::{
    CloseAt, GameStateGroup, OpenScreen, RunAt, SCREEN_SCALES, SCREEN_SIDES, ScreenDevice,
    ScreenElement, ScreenEntry, ScreenItem, ScreenLayout, ScreenMode, ScreenProfile, ScreenSource,
    ScreensNow,
};

use crate::canvas::{Canvas, Edit, Element, PANEL};
use crate::import::items;

/// One of the layers of a screen, by their places in the lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    pub b: usize,
    pub l: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layer {
    /// Its own for as long as the app runs; not in the file.
    pub id: String,
    pub name: String,
    /// The states of the game it is for.
    pub activate: Vec<String>,
    /// As large as its screen without the scale ([`Body::room`]).
    pub canvas: Canvas,
}

/// The canvases of a screen as they were before its size changed. They say nothing of the screen
/// itself: two with others are the same.
#[derive(Debug, Clone, Default)]
pub struct Before(Option<Vec<Canvas>>);

impl PartialEq for Before {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What a screen's file says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    pub name: String,
    pub source: ScreenSource,
    pub monitor: Option<[i32; 4]>,
    pub device: Option<ScreenDevice>,
    /// Its window's at first.
    pub size: [f32; 2],
    /// How large letters and icons are there; none: 1.
    pub scale: Option<f32>,
    /// The size and scale a change of the size is measured by, so that there and back is the same.
    pub base: Option<([f32; 2], f32)>,
    /// What each change of the size starts from: an MFD stays square, and would get smaller with
    /// every one.
    pub before: Before,
    pub mode: ScreenMode,
    pub on_top: Option<bool>,
    pub run_at: RunAt,
    pub close_at: CloseAt,
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    /// Its own for as long as the app runs: the file's name, or `new:1`.
    pub key: String,
    /// The file's name; empty: never saved.
    pub file: String,
    pub built_in: bool,
    pub revision: String,
    pub body: Body,
    /// As it is in the file.
    saved: Option<Body>,
    /// As one began that was made only to have something to edit.
    first: Option<Body>,
    /// Changed here, and its file too meanwhile: that one's revision, and whether the player was
    /// told.
    pub theirs: Option<String>,
    pub warned: bool,
}

/// A change of a screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// On the canvas of a layer.
    Canvas(At, Edit),
    Rename(usize, String),
    /// Where it is shown, and the display.
    Source(usize, ScreenSource, Option<[i32; 4]>),
    Device(usize, Option<ScreenDevice>),
    /// All its elements change with it.
    Size(usize, [f32; 2]),
    /// Larger or smaller letters and icons, in the same places.
    Scale(usize, f32),
    Mode(usize, ScreenMode),
    OnTop(usize, bool),
    RunAt(usize, RunAt),
    RenameLayer(At, String),
    /// A new layer at the end, which comes before the others where its states hold.
    AddLayer(usize, String, Canvas),
    /// The same with all that is on it and its states, right after it.
    CopyLayer(At, String),
    RemoveLayer(At),
    /// Up (`true`) or down in the order.
    MoveLayer(At, bool),
    State(At, String, bool),
}

impl Op {
    /// The screen it is about.
    pub fn board(&self) -> usize {
        match self {
            Op::Canvas(at, _)
            | Op::RenameLayer(at, _)
            | Op::CopyLayer(at, _)
            | Op::RemoveLayer(at)
            | Op::MoveLayer(at, _)
            | Op::State(at, ..) => at.b,
            Op::Rename(b, _)
            | Op::Source(b, ..)
            | Op::Device(b, _)
            | Op::Size(b, _)
            | Op::Scale(b, _)
            | Op::Mode(b, _)
            | Op::OnTop(b, _)
            | Op::RunAt(b, _)
            | Op::AddLayer(b, ..) => *b,
        }
    }
}

/// A file's layer as a canvas of this size.
fn canvas(l: &ScreenLayout, size: [f32; 2]) -> Canvas {
    let whole = [0.0, 0.0, size[0], size[1]];
    let mut c = Canvas {
        size,
        elements: Vec::new(),
    };
    let mut next = 0;
    let mut put = |c: &mut Canvas, mut e: Element| {
        next += 1;
        // Shares of a size are no round numbers.
        e.rect = e.rect.map(|v| (v * 100.0).round() / 100.0);
        c.elements.push(Element { id: next, ..e });
        next
    };
    let element = |e: &ScreenElement, on: u32, parent: [f32; 4]| Element {
        kind: e.kind.clone(),
        page: e.page.clone().unwrap_or_default(),
        foot_page: e.foot_page.clone().unwrap_or_default(),
        on,
        rect: e.area.on(parent),
        ..Default::default()
    };
    // Panels are under all the rest.
    let mut rest = Vec::new();
    for i in &l.items {
        match i {
            ScreenItem::Element(e) => rest.push(element(e, 0, whole)),
            ScreenItem::Panel(p) => {
                let rect = p.area.on(whole);
                let id = put(
                    &mut c,
                    Element {
                        kind: PANEL.into(),
                        title: p.title.clone(),
                        hide_title: p.hide_title,
                        group: p.group,
                        rect,
                        ..Default::default()
                    },
                );
                rest.extend(p.elements.iter().map(|e| element(e, id, rect)));
            }
        }
    }
    for e in rest {
        put(&mut c, e);
    }
    c
}

impl Body {
    fn of(s: &ScreenProfile, key: &str) -> Self {
        let size = [s.width, s.height];
        let scale = s.scale.unwrap_or(1.0);
        let room = size.map(|v| v / scale);
        let layer = |(i, l): (usize, &ScreenLayout)| Layer {
            id: format!("{key}/{i}"),
            name: l.name.clone(),
            activate: l.activate.clone(),
            canvas: canvas(l, room),
        };
        Self {
            name: s.name.clone(),
            source: s.source,
            monitor: s.monitor,
            device: s.device.clone(),
            size,
            scale: s.scale,
            base: Some((size, scale)),
            before: Before::default(),
            mode: s.mode,
            on_top: s.always_on_top,
            run_at: s.run_at,
            close_at: s.close_at,
            layers: s.layouts.iter().enumerate().map(layer).collect(),
        }
    }

    pub fn profile(&self) -> ScreenProfile {
        ScreenProfile {
            name: self.name.trim().to_string(),
            source: self.source,
            monitor: self
                .monitor
                .filter(|_| self.source == ScreenSource::Monitor),
            device: self
                .device
                .clone()
                .filter(|_| self.source == ScreenSource::Application),
            width: self.size[0],
            height: self.size[1],
            scale: self.scale,
            mode: self.mode,
            always_on_top: self.on_top,
            run_at: self.run_at,
            close_at: self.close_at,
            layouts: self
                .layers
                .iter()
                .map(|l| ScreenLayout {
                    name: l.name.clone(),
                    activate: l.activate.clone(),
                    items: items(&l.canvas, self.size),
                })
                .collect(),
        }
    }

    /// Which layer is for these states, as [`ScreenProfile::layout_for`].
    fn layer_for(&self, states: &[String]) -> usize {
        let now = |l: &Layer| l.activate.iter().any(|a| states.contains(a));
        self.layers.iter().rposition(now).unwrap_or(0)
    }

    /// Another place to show it, with what is usual there.
    pub fn show_on(&mut self, source: ScreenSource, monitor: Option<[i32; 4]>) {
        if self.source != source {
            self.run_at = source.run_at();
            self.close_at = self.run_at.close_at();
            self.mode = match source {
                ScreenSource::Monitor => ScreenMode::BorderlessFullscreen,
                _ => ScreenMode::Windowed,
            };
            self.on_top = (source == ScreenSource::Monitor).then_some(true);
        }
        self.source = source;
        self.monitor = monitor.filter(|_| source == ScreenSource::Monitor);
        if source != ScreenSource::Application {
            self.device = None;
        }
    }

    /// The size of its canvases.
    fn room(&self) -> [f32; 2] {
        self.size.map(|v| v / self.scale.unwrap_or(1.0))
    }

    /// All that is on it gets larger or smaller with it, also the letters.
    pub fn resize(&mut self, to: [f32; 2]) {
        let (least, most) = SCREEN_SIDES;
        let now = (self.size, self.scale.unwrap_or(1.0));
        let (from, scale) = *self.base.get_or_insert(now);
        self.size = to.map(|v| v.round().clamp(least, most));
        let by = (self.size[0] / from[0]).min(self.size[1] / from[1]);
        self.set_scale(scale * by);
    }

    fn set_scale(&mut self, to: f32) {
        let to = to.clamp(SCREEN_SCALES.0, SCREEN_SCALES.1);
        self.scale = ((to - 1.0).abs() > 1e-4).then_some(to);
        let room = self.room();
        let now = || self.layers.iter().map(|l| l.canvas.clone()).collect();
        let before = self.before.0.take().unwrap_or_else(now);
        for (l, c) in self.layers.iter_mut().zip(&before) {
            l.canvas = c.clone();
            l.canvas.scale_to(room);
        }
        self.before.0 = Some(before);
    }

    /// The id of a new layer.
    fn free_id(&self, key: &str) -> String {
        let taken = |id: &String| self.layers.iter().any(|l| l.id == *id);
        let ids = (self.layers.len()..).map(|n| format!("{key}/{n}"));
        ids.into_iter().find(|id| !taken(id)).unwrap_or_default()
    }

    fn apply(&mut self, op: Op, key: &str) {
        if let Op::Canvas(..)
        | Op::AddLayer(..)
        | Op::CopyLayer(..)
        | Op::RemoveLayer(_)
        | Op::MoveLayer(..) = op
        {
            self.before = Before::default();
        }
        match op {
            Op::Canvas(at, edit) => {
                if let Some(l) = self.layers.get_mut(at.l) {
                    l.canvas.apply(edit);
                }
            }
            Op::Rename(_, name) => self.name = name,
            Op::Source(_, source, monitor) => self.show_on(source, monitor),
            Op::Device(_, device) => self.device = device,
            Op::Size(_, to) => self.resize(to),
            Op::Scale(_, to) => {
                self.set_scale(to);
                self.base = Some((self.size, self.scale.unwrap_or(1.0)));
            }
            Op::Mode(_, mode) => self.mode = mode,
            Op::OnTop(_, on) => self.on_top = Some(on),
            Op::RunAt(_, at) => {
                self.run_at = at;
                self.close_at = at.close_at();
            }
            Op::RenameLayer(at, name) => {
                if let Some(l) = self.layers.get_mut(at.l) {
                    l.name = name;
                }
            }
            Op::AddLayer(_, name, mut canvas) => {
                canvas.scale_to(self.room());
                self.layers.push(Layer {
                    id: self.free_id(key),
                    name,
                    activate: Vec::new(),
                    canvas,
                });
            }
            Op::CopyLayer(at, name) => {
                if let Some(l) = self.layers.get(at.l) {
                    let copy = Layer {
                        id: self.free_id(key),
                        name,
                        ..l.clone()
                    };
                    self.layers.insert(at.l + 1, copy);
                }
            }
            Op::RemoveLayer(at) => {
                if self.layers.len() > 1 && at.l < self.layers.len() {
                    self.layers.remove(at.l);
                }
            }
            Op::MoveLayer(at, up) => {
                let to = if up {
                    at.l.checked_sub(1)
                } else {
                    Some(at.l + 1)
                };
                if let Some(to) = to.filter(|to| *to < self.layers.len())
                    && at.l < self.layers.len()
                {
                    self.layers.swap(at.l, to);
                }
            }
            Op::State(at, state, on) => {
                if let Some(l) = self.layers.get_mut(at.l) {
                    l.activate.retain(|a| *a != state);
                    if on {
                        l.activate.push(state);
                    }
                }
            }
        }
    }
}

impl Board {
    fn of(e: &ScreenEntry) -> Option<Self> {
        let body = Body::of(e.screen.as_ref()?, &e.file);
        Some(Self {
            key: e.file.clone(),
            file: e.file.clone(),
            built_in: e.built_in,
            revision: e.revision.clone(),
            saved: Some(body.clone()),
            body,
            ..Default::default()
        })
    }

    /// Gives one just read another key.
    fn call(&mut self, key: String) {
        for (i, l) in self.body.layers.iter_mut().enumerate() {
            l.id = format!("{key}/{i}");
        }
        self.saved = Some(self.body.clone());
        self.key = key;
    }

    /// Changed since it was saved.
    pub fn dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.body)
    }

    /// What its file says; `None`: it has none.
    pub fn in_file(&self) -> Option<&Body> {
        self.saved.as_ref()
    }

    /// As it was saved; `false`: it never was.
    fn revert(&mut self) -> bool {
        if let Some(b) = &self.saved {
            self.body = b.clone();
        }
        self.saved.is_some()
    }

    /// In a window of its own.
    pub fn in_window(&self) -> bool {
        matches!(
            self.body.source,
            ScreenSource::Window | ScreenSource::Monitor
        )
    }
}

/// What another list of ScMon changed.
#[derive(Debug, Default, PartialEq)]
pub struct Taken {
    /// The ids of the layers that are others now, or gone.
    pub layers: Vec<String>,
    /// The keys of their screens.
    pub boards: Vec<String>,
}

impl Taken {
    fn add(&mut self, b: Board) {
        self.layers.extend(b.body.layers.into_iter().map(|l| l.id));
        self.boards.push(b.key);
    }
}

/// Where the windows of the screens are, by their files.
pub type Places = Vec<(String, [f32; 4])>;

/// What a thread has brought.
pub enum Answer {
    /// The screens, asked for with this revision.
    List(String, Result<Vec<ScreenEntry>, Error>),
    Groups(Result<Vec<GameStateGroup>, Error>),
    /// The screen of this key was saved as it then was.
    Saved(String, Box<Body>, Result<ScreenEntry, Error>),
    Deleted(String, Result<(), Error>),
    /// A screen opened or closed by hand.
    Told(Result<(), Error>),
    /// The screens of before are with ScMon: the places of their windows, the tab to show,
    /// and the names of those it does not take.
    Imported(Result<(Places, String, Vec<String>), Error>),
}

/// So long windows stay as they are without an answer from ScMon: it may only restart.
const KEPT: Duration = Duration::from_secs(10);
/// So long a screen closed here stays closed while ScMon still says that it is open.
const SHUT: Duration = Duration::from_secs(3);

pub struct Boards {
    pub list: Vec<Board>,
    /// The files that cannot be read, and why.
    pub broken: Vec<(String, String)>,
    pub groups: Vec<GameStateGroup>,
    /// This is the computer with ScMon: it says what is open.
    pub here: bool,
    now: ScreensNow,
    heard: Option<Instant>,
    /// Closed here just now, until ScMon says so too.
    shut: Vec<(String, Instant)>,
    /// The revision the list is of.
    pub have: Option<String>,
    pub asked: Option<Instant>,
    pub asking: bool,
    pub saving: bool,
    pub importing: bool,
    pub tx: Sender<Answer>,
    pub rx: Receiver<Answer>,
    made: u32,
}

impl Default for Boards {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            list: Vec::new(),
            broken: Vec::new(),
            groups: GameStateGroup::all(),
            here: false,
            now: ScreensNow::default(),
            heard: None,
            shut: Vec::new(),
            have: None,
            asked: None,
            asking: false,
            saving: false,
            importing: false,
            tx,
            rx,
            made: 0,
        }
    }
}

impl Boards {
    pub fn find(&self, key: &str) -> Option<usize> {
        self.list.iter().position(|b| b.key == key)
    }

    pub fn layer(&self, at: At) -> Option<&Layer> {
        self.list.get(at.b)?.body.layers.get(at.l)
    }

    /// Where the layer of this id is.
    pub fn with_id(&self, id: &str) -> Option<At> {
        let in_board = |b: usize| {
            let l = self.list[b].body.layers.iter().position(|l| l.id == id);
            l.map(|l| At { b, l })
        };
        (0..self.list.len()).find_map(in_board)
    }

    pub fn dirty(&self) -> bool {
        self.list.iter().any(Board::dirty)
    }

    /// What ScMon says now; `None`: there is no answer.
    pub fn hear(&mut self, now: Option<ScreensNow>, at: Instant) {
        if let Some(now) = &now {
            let open = |f: &String| now.open.iter().any(|o| o.file == *f);
            self.shut
                .retain(|(f, t)| open(f) && at.duration_since(*t) < SHUT);
        }
        match now {
            Some(now) => {
                self.now = now;
                self.heard = Some(at);
            }
            None if self.heard.is_some_and(|t| at.duration_since(t) > KEPT) => {
                self.heard = None;
                self.now.open.clear();
                self.now.states.clear();
            }
            None => {}
        }
    }

    /// The player closes a screen: it goes at once.
    pub fn shut(&mut self, file: &str, at: Instant) {
        self.shut.push((file.to_string(), at));
    }

    pub fn revision(&self) -> &str {
        &self.now.revision
    }

    pub fn states(&self) -> &[String] {
        &self.now.states
    }

    fn told(&self, b: usize) -> Option<&OpenScreen> {
        let b = self.list.get(b).filter(|b| !b.file.is_empty())?;
        if self.shut.iter().any(|(f, _)| *f == b.file) {
            return None;
        }
        self.now.open.iter().find(|o| o.file == b.file)
    }

    /// Whether it is to be seen. Elsewhere than on ScMon's computer all tabs are.
    pub fn open(&self, b: usize) -> bool {
        match self.list.get(b) {
            Some(x) if !self.here => match x.body.source {
                ScreenSource::Application => crate::MOBILE,
                ScreenSource::Tab => !x.file.is_empty(),
                _ => false,
            },
            _ => self.told(b).is_some(),
        }
    }

    /// The layer of it that is shown.
    pub fn shown(&self, b: usize) -> At {
        let l = self.list.get(b).map_or(0, |x| match self.told(b) {
            // Chosen from the file as it is there.
            Some(o) if self.here && !x.dirty() => o.layout,
            _ => x.body.layer_for(&self.now.states),
        });
        let last = self.list.get(b).map_or(1, |x| x.body.layers.len()).max(1) - 1;
        At { b, l: l.min(last) }
    }

    /// Takes over the list of ScMon. What is changed here stays.
    pub fn take(&mut self, entries: Vec<ScreenEntry>) -> Taken {
        let mut gone = Taken::default();
        self.broken = entries
            .iter()
            .filter_map(|e| Some((e.file.clone(), e.error.clone()?)))
            .collect();
        let mut old = std::mem::take(&mut self.list);
        for e in &entries {
            let new = Board::of(e);
            let was = old.iter().position(|o| o.file == e.file);
            let Some(mut was) = was.map(|i| old.remove(i)) else {
                let Some(mut new) = new else {
                    continue;
                };
                // One that lost its file still has the key.
                if old.iter().chain(&self.list).any(|o| o.key == new.key) {
                    self.made += 1;
                    new.call(format!("new:{}", self.made));
                }
                self.list.push(new);
                continue;
            };
            if was.revision == e.revision {
                self.list.push(was);
                continue;
            }
            // Also when the file cannot be read just now.
            if was.dirty() {
                // The player was told of another change, not of this one.
                if was.theirs.as_ref().is_some_and(|t| *t != e.revision) {
                    was.warned = false;
                }
                was.theirs = Some(e.revision.clone());
                self.list.push(was);
                continue;
            }
            if let Some(mut new) = new {
                new.call(was.key.clone());
                self.list.push(new);
            }
            gone.add(was);
        }
        // Changed here, but the file is gone: it can be saved again.
        for mut b in old {
            if b.dirty() {
                b.file.clear();
                b.revision.clear();
                b.saved = None;
                (b.theirs, b.warned) = (None, false);
                self.list.push(b);
            } else {
                gone.add(b);
            }
        }
        gone
    }

    /// A screen that is not saved yet; its key.
    pub fn add(&mut self, mut body: Body) -> String {
        self.made += 1;
        let key = format!("new:{}", self.made);
        for (i, l) in body.layers.iter_mut().enumerate() {
            l.id = format!("{key}/{i}");
        }
        self.list.push(Board {
            key: key.clone(),
            body,
            ..Default::default()
        });
        key
    }

    /// The same, made only to have something to edit: without a change it goes again.
    pub fn add_for_now(&mut self, body: Body) -> String {
        let key = self.add(body);
        if let Some(b) = self.list.last_mut() {
            b.first = Some(b.body.clone());
        }
        key
    }

    /// A name that no screen of the player's has.
    pub fn free_name(&self, name: &str) -> String {
        let own = || self.list.iter().filter(|b| !b.built_in);
        let taken = |n: &String| own().any(|b| b.body.name == *n);
        std::iter::once(name.to_string())
            .chain((2..).map(|i| format!("{name} {i}")))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// Applies a change; whether it changed anything.
    pub fn apply(&mut self, op: Op) -> bool {
        let Some(b) = self.list.get_mut(op.board()).filter(|b| !b.built_in) else {
            return false;
        };
        let before = b.body.clone();
        let key = b.key.clone();
        b.body.apply(op, &key);
        b.body != before
    }

    /// Saved by ScMon: `body` is what the file says now.
    pub fn saved(&mut self, key: &str, body: Body, e: &ScreenEntry) {
        if let Some(b) = self.list.iter_mut().find(|b| b.key == key) {
            b.file = e.file.clone();
            b.revision = e.revision.clone();
            b.saved = Some(body);
            (b.theirs, b.warned) = (None, false);
        }
    }

    /// New ones to which nothing was done go, but for that of this key.
    pub fn drop_untouched(&mut self, but: &str) {
        let same =
            |b: &Board| b.key != but && b.saved.is_none() && b.first.as_ref() == Some(&b.body);
        self.list.retain(|b| !same(b));
    }

    /// Everything as it was saved.
    pub fn revert(&mut self) {
        self.list.retain_mut(Board::revert);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::app::CoPilot;
    use crate::canvas::{BUILT_IN, MFD};

    /// The app with these screens, each in the file of its name, on ScMon's computer.
    pub fn with_boards(app: &mut CoPilot, bodies: &[Body]) {
        let list = bodies.iter().map(|b| entry(&b.name, "1", b)).collect();
        app.boards.take(list);
        app.boards.here = true;
        app.boards.have = Some(String::new());
    }

    /// Only these are open, each with its first layer.
    pub fn now_open(app: &mut CoPilot, files: &[&str]) {
        let open = |f: &&str| OpenScreen {
            file: f.to_string(),
            revision: "1".into(),
            layout: 0,
        };
        let now = ScreensNow {
            open: files.iter().map(open).collect(),
            ..Default::default()
        };
        app.boards.hear(Some(now), Instant::now());
    }

    pub fn body(name: &str, canvases: &[Canvas]) -> Body {
        Body {
            name: name.into(),
            size: canvases[0].size,
            layers: canvases
                .iter()
                .enumerate()
                .map(|(i, c)| Layer {
                    name: format!("{name} {i}"),
                    canvas: c.clone(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn entry(file: &str, revision: &str, body: &Body) -> ScreenEntry {
        ScreenEntry {
            file: file.into(),
            revision: revision.into(),
            screen: Some(body.profile()),
            ..Default::default()
        }
    }

    #[test]
    fn a_file_comes_back_as_it_was() {
        let all = BUILT_IN.map(|id| Canvas::built_in(id).unwrap());
        for c in all {
            let mut c = c;
            if let Some(p) = c.elements.iter_mut().find(|e| e.kind == PANEL) {
                p.group = true;
            }
            let b = body("A", std::slice::from_ref(&c));
            let s = b.profile();
            s.check().unwrap();
            let again = Body::of(&s, "A");
            assert_eq!(
                again.profile().layouts[0].items.len(),
                s.layouts[0].items.len()
            );
            let loaded = &again.layers[0].canvas.elements;
            assert_eq!(loaded.len(), c.elements.len());
            // Those on a panel come together.
            for e in &c.elements {
                let near = |a: &&Element| (0..4).all(|i| (a.rect[i] - e.rect[i]).abs() < 0.02);
                let a = loaded.iter().filter(near).find(|a| a.kind == e.kind);
                let a = a.unwrap();
                assert_eq!((&a.page, &a.title), (&e.page, &e.title));
                assert_eq!((a.hide_title, a.group), (e.hide_title, e.group));
                let on = |c: &Canvas, id| c.get(id).map(|p| p.title.clone());
                assert_eq!(on(&again.layers[0].canvas, a.on), on(&c, e.on));
            }
        }
    }

    #[test]
    fn what_this_version_does_not_know_stays() {
        let mut b = body("A", &[Canvas::new([1000.0, 500.0])]);
        b.layers[0].canvas.elements.push(Element {
            id: 7,
            kind: "later.thing".into(),
            rect: [10.0, 10.0, 20.0, 20.0],
            ..Default::default()
        });
        let mut again = Body::of(&b.profile(), "A");
        again.apply(Op::Size(0, [500.0, 500.0]), "A");
        again.apply(
            Op::Canvas(At { b: 0, l: 0 }, Edit::Add(MFD.into(), None)),
            "A",
        );
        let kinds: Vec<_> = again.layers[0].canvas.elements.iter().collect();
        assert_eq!(kinds[0].kind, "later.thing");
        // Half as wide: half the scale, and room below.
        assert_eq!(again.scale, Some(0.5));
        assert_eq!(kinds[0].rect, [10.0, 20.0, 20.0, 40.0]);
    }

    #[test]
    fn what_is_on_a_screen_grows_with_it() {
        let c = Canvas::built_in("telemetry").unwrap();
        let mut b = Body::of(&body("A", std::slice::from_ref(&c)).profile(), "A");
        let first = b.clone();
        b.apply(Op::Size(0, [600.0, 450.0]), "A");
        // The same picture, half as large.
        assert_eq!((b.scale, b.layers[0].canvas.size), (Some(0.5), c.size));
        let s = b.profile();
        s.check().unwrap();
        assert_eq!(s.layouts[0].items, first.profile().layouts[0].items);
        assert_eq!(Body::of(&s, "A").layers[0].canvas, b.layers[0].canvas);
        // A wide one, and back.
        b.apply(Op::Size(0, [3600.0, 900.0]), "A");
        assert_eq!((b.scale, b.layers[0].canvas.size), (None, [3600.0, 900.0]));
        b.apply(Op::Size(0, [1200.0, 900.0]), "A");
        assert_eq!((b.scale, b.size), (None, first.size));
        // Smaller letters in the same places.
        b.apply(Op::Scale(0, 0.8), "A");
        assert_eq!(b.layers[0].canvas.size, [1500.0, 1125.0]);
        b.apply(Op::Size(0, [600.0, 450.0]), "A");
        assert_eq!(b.scale, Some(0.4));
    }

    #[test]
    fn an_mfd_has_its_size_again() {
        let c = Canvas::built_in("mfds").unwrap();
        let mut b = Body::of(&body("A", std::slice::from_ref(&c)).profile(), "A");
        let first = b.clone();
        let [w, h] = b.size;
        // Each side by itself, as it is typed, and a display on its side.
        for to in [[w * 2.0, h], [w * 2.0, h * 2.0], [h, w], [w, h]] {
            b.apply(Op::Size(0, to), "A");
        }
        assert_eq!(b, first);
        b.apply(Op::Size(0, [200.0, 1000.0]), "A");
        assert_eq!(b.size, [200.0, 1000.0], "a narrow strip");
    }

    #[test]
    fn scmon_says_what_is_shown() {
        let mut bs = Boards {
            here: true,
            ..Default::default()
        };
        let c = Canvas::new([1000.0, 500.0]);
        let mut b = body("A", &[c.clone(), c.clone(), c]);
        b.layers[1].activate = vec!["on_foot".into()];
        b.layers[2].activate = vec!["eva".into(), "on_foot".into()];
        bs.take(vec![entry("A", "1", &b)]);
        assert!(!bs.open(0));
        let start = Instant::now();
        let now = ScreensNow {
            states: vec!["on_foot".into()],
            open: vec![OpenScreen {
                file: "A".into(),
                revision: "1".into(),
                layout: 1,
            }],
            revision: "x".into(),
        };
        bs.hear(Some(now), start);
        assert!(bs.open(0));
        assert_eq!(bs.shown(0).l, 1);
        // Changed here: chosen by what it is now, the last one that fits.
        assert!(bs.apply(Op::Rename(0, "B".into())));
        assert_eq!(bs.shown(0).l, 2);
        // ScMon restarts: a while as it was.
        bs.hear(None, start + Duration::from_secs(5));
        assert!(bs.open(0));
        bs.hear(None, start + Duration::from_secs(11));
        assert!(!bs.open(0));
        // On another computer the tabs, by the states.
        bs.here = false;
        assert!(bs.open(0) && bs.shown(0).l == 0);
        bs.list[0].body.show_on(ScreenSource::Monitor, None);
        assert!(!bs.open(0));
    }

    #[test]
    fn a_change_stays_until_it_is_saved() {
        let mut bs = Boards::default();
        let c = Canvas::new([1000.0, 500.0]);
        let (a, b) = (body("A", std::slice::from_ref(&c)), body("B", &[c]));
        bs.take(vec![entry("a", "1", &a), entry("b", "1", &b)]);
        assert!(!bs.dirty());
        bs.apply(Op::Rename(0, "Mine".into()));
        // Both files changed meanwhile: only the other one is taken over.
        let mut other = a.clone();
        other.name = "Theirs".into();
        let gone = bs.take(vec![entry("a", "2", &other), entry("b", "2", &other)]);
        assert_eq!(
            (&*gone.layers, &*gone.boards),
            (&["b/0".to_string()][..], &["b".to_string()][..])
        );
        assert_eq!(bs.list[0].body.name, "Mine");
        assert_eq!(
            (&*bs.list[1].body.name, &*bs.list[0].revision),
            ("Theirs", "1")
        );
        // Told of that change; of the next one not yet. A file that cannot be read is one too.
        bs.list[0].warned = true;
        bs.take(vec![entry("a", "2", &other), entry("b", "2", &other)]);
        assert!(bs.list[0].warned);
        let broken = ScreenEntry {
            file: "a".into(),
            revision: "2b".into(),
            error: Some("a tag is open".into()),
            ..Default::default()
        };
        bs.take(vec![broken, entry("b", "2", &other)]);
        assert!(!bs.list[0].warned && bs.list[0].file == "a");
        assert_eq!(bs.list[0].theirs.as_deref(), Some("2b"));
        // Saved, changed again during that.
        let sent = bs.list[0].body.clone();
        bs.apply(Op::Rename(0, "More".into()));
        bs.saved("a", sent, &entry("a", "3", &a));
        assert!(bs.list[0].dirty());
        bs.revert();
        assert_eq!(bs.list[0].body.name, "Mine");
        // The file of a changed one is gone: it is as a new one.
        bs.apply(Op::Rename(0, "More".into()));
        bs.take(Vec::new());
        assert_eq!(bs.list.len(), 1);
        assert!(bs.list[0].file.is_empty() && bs.dirty());
        // The file is there again: another screen, and both can be chosen.
        bs.take(vec![entry("a", "4", &a)]);
        let keys: Vec<&str> = bs.list.iter().map(|b| &*b.key).collect();
        assert!(keys.len() == 2 && keys[0] != keys[1], "{keys:?}");
        assert_ne!(bs.list[0].body.layers[0].id, bs.list[1].body.layers[0].id);
        bs.take(Vec::new());
        assert_eq!(bs.list.len(), 1);
        bs.revert();
        assert!(bs.list.is_empty());
    }

    #[test]
    fn layers_have_an_order_and_ids_of_their_own() {
        let mut bs = Boards::default();
        let key = bs.add(body("A", &[Canvas::new([1000.0, 500.0])]));
        let at = |l| At { b: 0, l };
        bs.apply(Op::State(at(0), "on_foot".into(), true));
        bs.apply(Op::CopyLayer(at(0), "Copy".into()));
        bs.apply(Op::AddLayer(0, "New".into(), Canvas::new([2000.0, 2000.0])));
        let ids = |bs: &Boards| -> Vec<String> {
            let l = bs.list[0].body.layers.iter();
            l.map(|l| l.id.clone()).collect()
        };
        assert_eq!(ids(&bs), [0, 1, 2].map(|i| format!("{key}/{i}")));
        assert_eq!(bs.list[0].body.layers[1].activate, ["on_foot"]);
        assert_eq!(bs.list[0].body.layers[2].canvas.size, [1000.0, 500.0]);
        assert!(!bs.apply(Op::MoveLayer(at(0), true)));
        bs.apply(Op::MoveLayer(at(0), false));
        bs.apply(Op::RemoveLayer(at(0)));
        assert_eq!(ids(&bs), [format!("{key}/0"), format!("{key}/2")]);
        bs.apply(Op::RemoveLayer(at(0)));
        assert!(!bs.apply(Op::RemoveLayer(at(0))), "the last one stays");
    }

    #[test]
    fn another_place_has_what_is_usual_there() {
        let mut b = body("A", &[Canvas::new([1000.0, 500.0])]);
        b.show_on(ScreenSource::Monitor, Some([0, 0, 800, 600]));
        assert_eq!(
            (b.run_at, b.close_at),
            (RunAt::GameStart, CloseAt::GameFinish)
        );
        assert_eq!(b.mode, ScreenMode::BorderlessFullscreen);
        b.run_at = RunAt::Manual;
        b.show_on(ScreenSource::Monitor, Some([800, 0, 800, 600]));
        assert_eq!(b.run_at, RunAt::Manual, "only another display");
        b.show_on(ScreenSource::Tab, None);
        assert_eq!((b.run_at, b.monitor), (RunAt::CoPilotStart, None));
    }
}
