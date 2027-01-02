//! Makes screens ([`scmon_model::ScreenProfile`]) of the profiles of before, where a profile held
//! all the screens of a computer, or those of a phone.

use std::collections::HashSet;

use scmon_model::{
    Area, RunAt, ScreenDevice, ScreenElement, ScreenItem, ScreenLayout, ScreenMode, ScreenPanel,
    ScreenProfile, ScreenSource, Travel, screen_file,
};

use crate::canvas::{Canvas, Element, PANEL};
use crate::layout::{Layout, Screen};

/// A screen with the name its file gets.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub file: String,
    pub screen: ScreenProfile,
    /// Where its window was, in points; not in the file.
    pub window: Option<[f32; 4]>,
}

/// The screens of all the profiles, `active` first: only its screens open by themselves.
/// `come`: the profiles as they come with the app, left out unless one of them is the active one.
/// `name`: the built-in names by their keys.
pub fn all(
    profiles: &[(String, Layout)],
    active: &str,
    come: &[Layout],
    name: impl Fn(&str) -> String,
) -> Vec<Imported> {
    let mut out: Vec<Imported> = Vec::new();
    let mut taken = HashSet::new();
    let mut devices = HashSet::new();
    let (first, rest): (Vec<_>, Vec<_>) = profiles.iter().partition(|(n, _)| n == active);
    for (profile, layout) in first.into_iter().chain(rest) {
        let active = profile == active;
        if !active && come.contains(layout) {
            continue;
        }
        for (mut screen, window) in one(layout, &name) {
            // The same in two profiles is one.
            let same = |o: &Imported| {
                let o = &o.screen;
                (o.source, o.monitor, &o.layouts)
                    == (screen.source, screen.monitor, &screen.layouts)
                    && o.device == screen.device
            };
            if out.iter().any(same) {
                continue;
            }
            // A device has one screen: the later ones are for none in particular.
            if let Some(d) = &screen.device
                && !devices.insert(d.id.clone())
            {
                screen.device = None;
            }
            if !active && screen.source != ScreenSource::Application {
                screen.run_at = RunAt::Manual;
                screen.close_at = RunAt::Manual.close_at();
            }
            let wanted = match active {
                true => screen.name.clone(),
                false => format!("{profile} - {}", screen.name),
            };
            let wanted = screen_file(&wanted).unwrap_or_else(|| "Screen".into());
            let file = std::iter::once(wanted.clone())
                .chain((2..).map(|i| {
                    let short: String = wanted.chars().take(55).collect();
                    format!("{} {i}", short.trim_end())
                }))
                .find(|n| taken.insert(n.to_lowercase()))
                .unwrap_or_default();
            out.push(Imported {
                file,
                screen,
                window,
            });
        }
    }
    out
}

/// The screens of one profile. Those that shared a display are layouts of one now, and so are the
/// tabs that were never there at the same time.
fn one(l: &Layout, name: &impl Fn(&str) -> String) -> Vec<(ScreenProfile, Option<[f32; 4]>)> {
    let called = |s: &Screen| match s.builtin_key() {
        Some(key) if s.name.trim().is_empty() => name(key),
        _ if s.name.trim().is_empty() => name("screen-new"),
        _ => short(&s.name),
    };
    if let Some(d) = &l.device {
        let all: Vec<&Screen> = l.screens.iter().collect();
        let screen = ScreenProfile {
            name: match d.name.trim().is_empty() {
                true => name(if d.phone {
                    "device-phone"
                } else {
                    "device-tablet"
                }),
                false => short(&d.name),
            },
            source: ScreenSource::Application,
            device: (!d.id.is_empty()).then(|| ScreenDevice {
                id: d.id.clone(),
                name: short(&d.name),
            }),
            width: d.size[0],
            height: d.size[1],
            ..layouts(&all, &called)
        };
        return vec![(screen, None)];
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, s) in l.screens.iter().enumerate() {
        let never_together = |o: usize| {
            let o = &l.screens[o];
            let both = |t: &Travel| o.places.has(t) && s.places.has(t);
            !o.detached && !s.detached && !Travel::ALL.iter().any(both)
        };
        let with = groups.iter_mut().find(|g| {
            g.iter().all(|o| l.same_display(i, *o)) || g.iter().all(|o| never_together(*o))
        });
        match with {
            Some(g) => g.push(i),
            None => groups.push(vec![i]),
        }
    }
    let screen = |g: &Vec<usize>| {
        let all: Vec<&Screen> = g.iter().map(|i| &l.screens[*i]).collect();
        let s = all[0];
        let (source, mode) = match (s.detached, s.display) {
            (false, _) => (ScreenSource::Tab, ScreenMode::Windowed),
            // Only one above all others was without a title bar.
            (true, None) if s.on_top == Some(true) => {
                (ScreenSource::Window, ScreenMode::Borderless)
            }
            (true, None) => (ScreenSource::Window, ScreenMode::Windowed),
            (true, Some(_)) => (ScreenSource::Monitor, ScreenMode::BorderlessFullscreen),
        };
        let run_at = source.run_at();
        let window = s.window.filter(|_| source == ScreenSource::Window);
        let screen = ScreenProfile {
            source,
            monitor: s
                .display
                .filter(|_| s.detached)
                .map(|m| m.map(|v| v.round() as i32)),
            mode,
            always_on_top: s.on_top.filter(|_| s.detached),
            run_at,
            close_at: run_at.close_at(),
            ..layouts(&all, &called)
        };
        (screen, window)
    };
    groups.iter().map(screen).collect()
}

/// One screen with these as its layouts, the one for everywhere first: what is there when no other
/// one is for the state.
fn layouts(all: &[&Screen], called: &impl Fn(&Screen) -> String) -> ScreenProfile {
    let first = all
        .iter()
        .position(|s| s.places.all())
        .or_else(|| all.iter().position(|s| s.default))
        .unwrap_or(0);
    let order = || std::iter::once(first).chain((0..all.len()).filter(|i| *i != first));
    let names: Vec<String> = order().map(|i| called(all[i])).collect();
    // One shape for all of them: each is as large as it can be in it.
    let [width, height] = all[first].canvas.size;
    ScreenProfile {
        name: short(&names.join(" + ")),
        width,
        height,
        layouts: order()
            .zip(&names)
            .map(|(i, name)| ScreenLayout {
                name: name.clone(),
                activate: match all[i].places.all() {
                    true => Vec::new(),
                    false => all[i].places.names().map(|t| t.name().into()).collect(),
                },
                items: items(&all[i].canvas, [width, height]),
            })
            .collect(),
        ..Default::default()
    }
}

/// A name as ScMon takes it: there was no limit before.
fn short(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    if name.chars().count() <= 60 {
        return name;
    }
    let cut: String = name.chars().take(59).collect();
    format!("{}…", cut.trim_end())
}

/// `rect` as a part of `on`, never a hair beyond it.
fn part(rect: [f32; 4], on: [f32; 4]) -> Area {
    let mut r = rect;
    for k in 0..2 {
        r[k + 2] = r[k + 2].min(on[k + 2]);
        r[k] = r[k].min(on[k] + on[k + 2] - r[k + 2]).max(on[k]);
    }
    Area::of(r, on)
}

/// What is on a canvas, as parts of a screen of this size, where it is drawn to scale.
pub fn items(c: &Canvas, size: [f32; 2]) -> Vec<ScreenItem> {
    let k = (size[0] / c.size[0]).min(size[1] / c.size[1]);
    let [w, h] = c.size.map(|v| v * k);
    let whole = [0.0, 0.0, size[0], size[1]];
    let at = |r: [f32; 4]| {
        let [x, y] = [(size[0] - w) / 2.0, (size[1] - h) / 2.0];
        [x + r[0] * k, y + r[1] * k, r[2] * k, r[3] * k]
    };
    let some = |t: &str| (!t.is_empty()).then(|| t.to_string());
    let element = |e: &Element, on: [f32; 4]| ScreenElement {
        kind: e.kind.clone(),
        page: some(&e.page),
        foot_page: some(&e.foot_page),
        area: part(at(e.rect), on),
    };
    let on = |id: u32| {
        c.elements
            .iter()
            .filter(move |e| e.on == id && e.kind != PANEL)
    };
    // The panels are under the rest, one on another over it.
    let panels = c.elements.iter().filter(|e| e.kind == PANEL).map(|p| {
        ScreenItem::Panel(ScreenPanel {
            title: short(&p.title),
            hide_title: p.hide_title,
            group: p.group,
            area: part(at(p.rect), whole),
            elements: on(p.id).map(|e| element(e, at(p.rect))).collect(),
        })
    });
    let loose = on(0).map(|e| ScreenItem::Element(element(e, whole)));
    panels.chain(loose).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{BUILT_IN, Edit, MFD};
    use crate::layout::{Device, Places};
    use scmon_model::{CloseAt, screen_xml};

    fn name(key: &str) -> String {
        match key {
            "page-mfds" => "MFD",
            "page-interaction" => "Interaction",
            "page-telemetry" => "Telemetry",
            "device-phone" => "Phone",
            "device-tablet" => "Tablet",
            _ => "Screen",
        }
        .into()
    }

    fn import(profiles: &[(&str, Layout)], active: &str) -> Vec<Imported> {
        let all_of: Vec<(String, Layout)> = profiles
            .iter()
            .map(|(n, l)| (n.to_string(), l.clone()))
            .collect();
        let out = all(&all_of, active, &[Layout::default()], name);
        for i in &out {
            i.screen.check().unwrap();
            let text = screen_xml::write(&i.screen);
            assert_eq!(screen_xml::write(&screen_xml::read(&text).unwrap()), text);
        }
        out
    }

    fn on_display(name: &str, size: [f32; 2], places: Places) -> Screen {
        Screen {
            id: name.into(),
            name: name.into(),
            detached: true,
            display: Some([-2608.0, 0.0, 2608.0, 720.0]),
            window: Some([1.0, 2.0, 3.0, 4.0]),
            on_top: Some(true),
            places,
            canvas: Canvas::wide(size),
            ..Default::default()
        }
    }

    /// Every element as it was: kind and place, a panel's on the canvas.
    fn flat(l: &ScreenLayout, [w, h]: [f32; 2]) -> Vec<(String, [f32; 4])> {
        let whole = [0.0, 0.0, w, h];
        let mut out = Vec::new();
        for i in &l.items {
            match i {
                ScreenItem::Element(e) => out.push((e.kind.clone(), e.area.on(whole))),
                ScreenItem::Panel(p) => {
                    let at = p.area.on(whole);
                    out.push((PANEL.into(), at));
                    out.extend(p.elements.iter().map(|e| (e.kind.clone(), e.area.on(at))));
                }
            }
        }
        out
    }

    fn same(c: &Canvas, l: &ScreenLayout) {
        let mut was: Vec<_> = c
            .elements
            .iter()
            .map(|e| (e.kind.clone(), e.rect))
            .collect();
        let mut is = flat(l, c.size);
        assert_eq!(was.len(), is.len());
        let key = |(k, r): &(String, [f32; 4])| (k.clone(), r.map(|v| v.round() as i32));
        was.sort_by_key(key);
        is.sort_by_key(key);
        for (a, b) in was.iter().zip(&is) {
            let off = (0..4).map(|k| (a.1[k] - b.1[k]).abs()).fold(0.0, f32::max);
            assert!(a.0 == b.0 && off < 0.05, "{a:?} {b:?}");
        }
    }

    #[test]
    fn long_names_are_cut() {
        let one = |n: u32| {
            let places = Places::default();
            on_display(
                &format!("{n} {}", "long ".repeat(40)),
                [2608.0, 720.0],
                places,
            )
        };
        let l = Layout {
            screens: (0..4).map(one).collect(),
            ..Default::default()
        };
        // Each is looked at as ScMon does.
        assert!(!import(&[("Mine", l)], "Mine").is_empty());
        assert_eq!(short("a\tb"), "ab");
        assert_eq!(short(&"я".repeat(61)).chars().count(), 60);
    }

    #[test]
    fn the_first_screens_become_tabs() {
        let out = import(&[("Standard", Layout::default())], "Standard");
        let files: Vec<&str> = out.iter().map(|i| i.file.as_str()).collect();
        assert_eq!(files, ["MFD", "Interaction", "Telemetry"]);
        for (i, id) in out.iter().zip(BUILT_IN) {
            let s = &i.screen;
            assert_eq!(
                (s.source, s.run_at),
                (ScreenSource::Tab, RunAt::CoPilotStart)
            );
            assert_eq!(s.close_at, CloseAt::CoPilotExit);
            same(&Canvas::built_in(id).unwrap(), &s.layouts[0]);
        }
        // Not the active one, and as it came: nothing of it.
        assert!(import(&[("Standard", Layout::default())], "Mine").is_empty());
    }

    #[test]
    fn those_of_one_display_are_layouts_of_one_screen() {
        let mut l = Layout::default();
        let size = [2608.0, 720.0];
        l.screens
            .push(on_display("Foot", size, Places::only(&[Travel::FOOT])));
        l.screens.push(on_display("Any", size, Places::default()));
        let mut free = on_display("Free", [800.0, 600.0], Places::default());
        free.display = None;
        l.screens.push(free);
        l.screens[1].places = Places::only(&Travel::FREE);
        l.screens[0].places = Places::only(&Travel::AT_CONTROLS);
        let out = import(&[("Old", Layout::default()), ("Mine", l.clone())], "Mine");
        let files: Vec<&str> = out.iter().map(|i| i.file.as_str()).collect();
        assert_eq!(
            files,
            ["MFD + Interaction", "Telemetry", "Any + Foot", "Free"]
        );
        let tab = &out[0].screen;
        assert_eq!(tab.layout_for(&["ship_pilot"]), 0);
        assert_eq!(tab.layout_for(&["on_foot"]), 1);
        let s = &out[2].screen;
        assert_eq!(s.source, ScreenSource::Monitor);
        assert_eq!(s.monitor, Some([-2608, 0, 2608, 720]));
        assert_eq!(
            (s.run_at, s.close_at),
            (RunAt::GameStart, CloseAt::GameFinish)
        );
        assert_eq!((s.always_on_top, out[2].window), (Some(true), None));
        // The one for everywhere is the default.
        assert_eq!(s.layout_for(&["ship_pilot"]), 0);
        assert_eq!(s.layouts[s.layout_for(&["on_foot"])].name, "Foot");
        same(&l.screens[4].canvas, &s.layouts[0]);
        let f = &out[3];
        assert_eq!(f.screen.source, ScreenSource::Window);
        assert_eq!(f.window, Some([1.0, 2.0, 3.0, 4.0]));
        // Of a profile that is not in use they open only by hand.
        let out = import(&[("Mine", l)], "Standard");
        assert_eq!(out[1].file, "Mine - Telemetry");
        assert!(out.iter().all(|i| i.screen.run_at == RunAt::Manual));
    }

    #[test]
    fn a_layout_of_another_shape_keeps_it() {
        let wide = on_display("A", [2000.0, 500.0], Places::default());
        let high = on_display("B", [1000.0, 1000.0], Places::only(&[Travel::FOOT]));
        let l = Layout {
            screens: vec![wide, high.clone()],
            ..Default::default()
        };
        let out = import(&[("X", l)], "X");
        let s = &out[0].screen;
        assert_eq!((s.width, s.height), (2000.0, 500.0));
        let drawn = flat(&s.layouts[1], [2000.0, 500.0]);
        let (kind, r) = drawn.iter().find(|(k, _)| k == MFD).unwrap();
        let was = high.canvas.elements.iter().find(|e| e.kind == *kind);
        let was = was.unwrap().rect;
        assert!((r[2] / r[3] - was[2] / was[3]).abs() < 1e-3);
        assert!((r[2] - was[2] / 2.0).abs() < 0.1 && (r[0] - 750.0 - was[0] / 2.0).abs() < 0.1);
    }

    #[test]
    fn a_panel_on_a_panel_is_beside_it() {
        let mut c = Canvas::new([1000.0, 700.0]);
        c.push(PANEL, "", [10.0, 10.0, 600.0, 500.0]);
        c.push(PANEL, "", [50.0, 50.0, 300.0, 200.0]);
        c.push("ship.gear", "", [60.0, 90.0, 160.0, 80.0]);
        c.push("ship.power", "", [400.0, 300.0, 160.0, 80.0]);
        c.apply(Edit::Title(2, "DOORS".into()));
        let items = items(&c, c.size);
        let count = |i: &ScreenItem| match i {
            ScreenItem::Panel(p) => (p.title.clone(), p.elements.len()),
            ScreenItem::Element(_) => panic!("all are on panels"),
        };
        assert_eq!(
            items.iter().map(count).collect::<Vec<_>>()[1],
            ("DOORS".into(), 1)
        );
        assert_eq!(count(&items[0]).1, 1);
        same(
            &c,
            &ScreenLayout {
                items,
                ..Default::default()
            },
        );
    }

    #[test]
    fn a_device_keeps_its_screen() {
        let device = Device {
            id: "p1".into(),
            name: "Pixel".into(),
            phone: true,
            size: [1281.0, 572.0],
        };
        let l = Layout::for_device(device);
        let mut second = l.clone();
        second.screens[0].name = "Other".into();
        let out = import(&[("Phone", l), ("Phone 2", second)], "Standard");
        assert_eq!(out.len(), 2);
        let s = &out[0].screen;
        assert_eq!(
            (s.source, s.name.as_str()),
            (ScreenSource::Application, "Pixel")
        );
        assert_eq!(s.device.as_ref().unwrap().id, "p1");
        assert_eq!(s.layout_for(&["on_foot"]), 1);
        assert_eq!(out[1].screen.device, None, "one for each device");
    }

    /// The screens that come with ScMon. After a change of an element or a template:
    /// `SCREENS_WRITE=1 cargo test -p sccopilot the_screens_of_scmon`.
    #[test]
    fn the_screens_of_scmon() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../scmon/assets/screens");
        let device = |phone: bool, size: [f32; 2]| {
            let l = Layout::for_device(Device {
                phone,
                size,
                ..Default::default()
            });
            one(&l, &name).remove(0).0
        };
        let mut tabs = one(&Layout::default(), &name);
        for (file, screen) in [
            ("phone", device(true, [1281.0, 572.0])),
            ("tablet", device(false, [1172.0, 877.0])),
            ("telemetry", tabs.remove(2).0),
        ] {
            let text = screen_xml::write(&screen);
            let path = format!("{dir}/{file}.xml");
            if std::env::var_os("SCREENS_WRITE").is_some() {
                std::fs::write(&path, &text).unwrap();
            }
            let there = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(there.replace("\r\n", "\n") == text, "{file} is another one");
        }
    }
}
