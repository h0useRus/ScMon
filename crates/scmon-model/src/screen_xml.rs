//! The screens' files: XML that a person can read and change.

use std::fmt::Write;

use roxmltree::{Document, Node};

use crate::screens::*;

/// As it is written into a file.
pub fn write(s: &ScreenProfile) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Screen");
    let o = &mut out;
    attr(o, "name", &s.name);
    attr(o, "source", s.source.name());
    if let Some(m) = s.monitor {
        attr(o, "monitor", &m.map(|v| v.to_string()).join(","));
    }
    if let Some(d) = &s.device {
        attr(o, "device", &d.id);
        attr(o, "deviceName", &d.name);
    }
    attr(o, "width", &number(s.width));
    attr(o, "height", &number(s.height));
    if let Some(scale) = s.scale {
        attr(o, "scale", &number(scale));
    }
    attr(o, "mode", s.mode.name());
    if let Some(on) = s.always_on_top {
        attr(o, "alwaysOnTop", if on { "true" } else { "false" });
    }
    attr(o, "runAt", s.run_at.name());
    attr(o, "closeAt", s.close_at.name());
    o.push_str(">\n");
    for l in &s.layouts {
        o.push_str("  <Layout");
        attr(o, "name", &l.name);
        o.push_str(">\n");
        for a in &l.activate {
            o.push_str("    <Activate");
            attr(o, "on", a);
            o.push_str("/>\n");
        }
        for i in &l.items {
            match i {
                ScreenItem::Element(e) => element(o, "    ", e),
                ScreenItem::Panel(p) => {
                    o.push_str("    <Panel");
                    attr(o, "title", &p.title);
                    if p.hide_title {
                        attr(o, "hideTitle", "true");
                    }
                    if p.group {
                        attr(o, "group", "true");
                    }
                    area(o, &p.area);
                    o.push_str(">\n");
                    p.elements.iter().for_each(|e| element(o, "      ", e));
                    o.push_str("    </Panel>\n");
                }
            }
        }
        o.push_str("  </Layout>\n");
    }
    o.push_str("</Screen>\n");
    out
}

fn element(o: &mut String, indent: &str, e: &ScreenElement) {
    o.push_str(indent);
    o.push_str("<Element");
    attr(o, "kind", &e.kind);
    if let Some(p) = &e.page {
        attr(o, "page", p);
    }
    if let Some(p) = &e.foot_page {
        attr(o, "footPage", p);
    }
    area(o, &e.area);
    o.push_str("/>\n");
}

fn area(o: &mut String, a: &Area) {
    for (k, v) in [("x", a.x), ("y", a.y), ("w", a.w), ("h", a.h)] {
        attr(o, k, &number(v));
    }
}

/// With up to six places: on the largest display less than a hundredth of a point.
fn number(v: f32) -> String {
    let t = format!("{v:.6}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.into() }
}

fn attr(o: &mut String, key: &str, value: &str) {
    let _ = write!(o, " {key}=\"");
    for c in value.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
    o.push('"');
}

/// A file's text as a screen that passed [`ScreenProfile::check`], or what is wrong with it, in
/// English and with the line. What it does not know it leaves out.
pub fn read(text: &str) -> Result<ScreenProfile, String> {
    let doc = Document::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let n = doc.root_element();
    if !n.has_tag_name("Screen") {
        return Err(wrong(n, "the file does not begin with <Screen>"));
    }
    let source = choice(n, "source", ScreenSource::by_name)?.unwrap_or_default();
    let run_at = choice(n, "runAt", RunAt::by_name)?.unwrap_or(source.run_at());
    let mode = match source {
        ScreenSource::Monitor => ScreenMode::BorderlessFullscreen,
        _ => ScreenMode::Windowed,
    };
    let s = ScreenProfile {
        name: string(n, "name"),
        source,
        monitor: n.attribute("monitor").map(|m| monitor(n, m)).transpose()?,
        device: n.attribute("device").map(|id| ScreenDevice {
            id: id.into(),
            name: string(n, "deviceName"),
        }),
        width: float(n, "width")?,
        height: float(n, "height")?,
        scale: n
            .attribute("scale")
            .map(|_| float(n, "scale"))
            .transpose()?,
        mode: choice(n, "mode", ScreenMode::by_name)?.unwrap_or(mode),
        always_on_top: choice(n, "alwaysOnTop", |v| v.parse().ok())?,
        run_at,
        close_at: choice(n, "closeAt", CloseAt::by_name)?.unwrap_or(run_at.close_at()),
        layouts: of(n, "Layout").map(layout).collect::<Result<_, _>>()?,
    };
    s.check()?;
    Ok(s)
}

fn of<'a>(n: Node<'a, 'a>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'a>> {
    n.children().filter(move |c| c.has_tag_name(tag))
}

fn layout(n: Node) -> Result<ScreenLayout, String> {
    let mut items = Vec::new();
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "Element" => items.push(ScreenItem::Element(one(c)?)),
            "Panel" => {
                if let Some(p) = of(c, "Panel").next() {
                    return Err(wrong(p, "a panel cannot lie on a panel"));
                }
                items.push(ScreenItem::Panel(ScreenPanel {
                    title: string(c, "title"),
                    hide_title: matches!(c.attribute("hideTitle"), Some("true" | "1")),
                    group: matches!(c.attribute("group"), Some("true" | "1")),
                    area: place(c)?,
                    elements: of(c, "Element").map(one).collect::<Result<_, _>>()?,
                }));
            }
            _ => {}
        }
    }
    Ok(ScreenLayout {
        name: string(n, "name"),
        activate: of(n, "Activate").map(|a| string(a, "on")).collect(),
        items,
    })
}

fn one(n: Node) -> Result<ScreenElement, String> {
    Ok(ScreenElement {
        kind: string(n, "kind"),
        page: n.attribute("page").map(str::to_string),
        foot_page: n.attribute("footPage").map(str::to_string),
        area: place(n)?,
    })
}

fn place(n: Node) -> Result<Area, String> {
    Ok(Area {
        x: float(n, "x")?,
        y: float(n, "y")?,
        w: float(n, "w")?,
        h: float(n, "h")?,
    })
}

fn string(n: Node, key: &str) -> String {
    n.attribute(key).unwrap_or_default().to_string()
}

fn float(n: Node, key: &str) -> Result<f32, String> {
    let v = n.attribute(key).and_then(|v| v.trim().parse().ok());
    v.filter(|v: &f32| v.is_finite())
        .ok_or_else(|| wrong(n, &format!("{key} is no number")))
}

fn choice<T>(n: Node, key: &str, by: impl Fn(&str) -> Option<T>) -> Result<Option<T>, String> {
    let Some(v) = n.attribute(key) else {
        return Ok(None);
    };
    let found = by(v.trim());
    found
        .map(Some)
        .ok_or_else(|| wrong(n, &format!("{key} cannot be {v:?}")))
}

fn monitor(n: Node, text: &str) -> Result<[i32; 4], String> {
    let all: Option<Vec<i32>> = text.split(',').map(|v| v.trim().parse().ok()).collect();
    all.and_then(|v| v.try_into().ok())
        .ok_or_else(|| wrong(n, "monitor is x,y,width,height"))
}

fn wrong(n: Node, what: &str) -> String {
    let at = n.document().text_pos_at(n.range().start);
    format!("line {}: {what}", at.row)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> ScreenProfile {
        let element = |kind: &str| ScreenElement {
            kind: kind.into(),
            area: Area {
                x: 0.1,
                y: 1.0 / 3.0,
                w: 0.25,
                h: 0.5,
            },
            ..Default::default()
        };
        ScreenProfile {
            name: "Кокпит <\"1\" & 2>".into(),
            source: ScreenSource::Monitor,
            monitor: Some([-3440, 0, 3440, 1440]),
            device: Some(ScreenDevice {
                id: "ab-1".into(),
                name: "Pad".into(),
            }),
            width: 2608.0,
            height: 720.5,
            scale: Some(1.25),
            mode: ScreenMode::Borderless,
            always_on_top: Some(false),
            run_at: RunAt::WorldEnter,
            close_at: CloseAt::Manual,
            layouts: vec![
                ScreenLayout {
                    name: "Ship".into(),
                    activate: vec!["ship_pilot".into(), "ship_gunner".into()],
                    items: vec![
                        ScreenItem::Panel(ScreenPanel {
                            title: "ACTIONS".into(),
                            hide_title: true,
                            group: true,
                            area: element("").area,
                            elements: vec![element("ship.gear"), element("ship.power")],
                        }),
                        ScreenItem::Element(ScreenElement {
                            page: Some("navigation".into()),
                            foot_page: Some("player".into()),
                            ..element("mfd")
                        }),
                    ],
                },
                ScreenLayout::default(),
            ],
        }
    }

    #[test]
    fn what_is_written_is_read_again() {
        let s = full();
        let text = write(&s);
        let back = read(&text).unwrap();
        // The fractions are rounded once.
        assert_eq!(write(&back), text);
        assert_eq!(
            (&back.name, back.monitor, back.scale, back.close_at),
            (&s.name, s.monitor, s.scale, s.close_at)
        );
        assert_eq!(back.layouts[0].activate, s.layouts[0].activate);
        let (ScreenItem::Panel(a), ScreenItem::Panel(b)) =
            (&back.layouts[0].items[0], &s.layouts[0].items[0])
        else {
            panic!("the panel first");
        };
        assert_eq!((&a.title, a.elements.len()), (&b.title, 2));
        assert!(a.hide_title && a.group);
        assert!((a.area.y - b.area.y).abs() < 1e-6);
        assert!(matches!(&back.layouts[0].items[1],
            ScreenItem::Element(e) if e.foot_page.as_deref() == Some("player")));
        // The same by way of the API.
        let json = serde_json::to_string(&back).unwrap();
        assert_eq!(serde_json::from_str::<ScreenProfile>(&json).unwrap(), back);
    }

    #[test]
    fn what_is_left_out_has_a_default() {
        let s = read(
            "\u{feff}<Screen name='A' source='Monitor' width='800' height='600'>
               <Later x='1'/><Layout><Nonsense/></Layout></Screen>",
        )
        .unwrap();
        assert_eq!(s.mode, ScreenMode::BorderlessFullscreen);
        assert_eq!(
            (s.run_at, s.close_at),
            (RunAt::GameStart, CloseAt::GameFinish)
        );
        let s = read("<Screen name='A' width='800' height='600'><Layout/></Screen>").unwrap();
        assert_eq!(
            (s.source, s.run_at, s.close_at),
            (ScreenSource::Tab, RunAt::CoPilotStart, CloseAt::CoPilotExit)
        );
    }

    #[test]
    fn wrong_ones_say_why() {
        let screen = |inside: &str| {
            format!(
                "<Screen name='A' width='800' height='600'>\n<Layout>{inside}</Layout></Screen>"
            )
        };
        let element = "<Element kind='mfd' x='0' y='0' w='1' h='1'/>";
        assert!(read(&screen(element)).is_ok());
        let panel = format!("<Panel x='0' y='0' w='1' h='1'>{element}</Panel>");
        assert!(read(&screen(&panel)).is_ok());
        let nested = format!("<Panel x='0' y='0' w='1' h='1'>{panel}</Panel>");
        for (text, why) in [
            (String::new(), ""),
            ("<Other/>".into(), "<Screen>"),
            (screen("").replace("'800'", "'wide'"), "width"),
            (screen("").replace("'800'", "'1'"), "width"),
            (
                screen("").replace("name='A'", "name='A' scale='0'"),
                "scale",
            ),
            (screen("").replace("<Layout></Layout>", ""), "layouts"),
            (screen("").replace("name='A'", ""), "name"),
            (
                screen("").replace("name='A'", "name='A' runAt='Never'"),
                "line 1: runAt",
            ),
            (screen(&nested), "line 2: a panel"),
            (screen(&element.replace("w='1'", "w='1.5'")), "outside"),
            (screen(&element.replace("kind='mfd'", "")), "kind"),
            (screen("<Activate on='On Foot'/>"), "state"),
        ] {
            let e = read(&text).unwrap_err();
            assert!(e.contains(why), "{text}: {e}");
        }
    }
}
