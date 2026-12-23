//! Text form of drawn frames, to compare the screens of two versions line by line.
//!
//! Positions are rounded to 0.1 points. A long path becomes one line with its bounds and a mark of
//! all points, so that a file stays readable and still changes with any of them.
use super::*;
use eframe::egui::{Color32, Stroke, epaint, output::OutputEvent};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

fn tenth(v: f32) -> f32 {
    // Adding zero turns -0 into 0.
    (v * 10.).round() / 10. + 0.
}
fn at(p: Pos2) -> String {
    format!("{},{}", tenth(p.x), tenth(p.y))
}
fn area(r: Rect) -> String {
    format!("{} to {}", at(r.min), at(r.max))
}
fn color(c: Color32) -> String {
    let [r, g, b, a] = c.to_array();
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}
fn line(width: f32, paint: &str) -> String {
    if width == 0. {
        return String::new();
    }
    format!(" line {} {paint}", tenth(width))
}
fn stroke(s: &Stroke) -> String {
    line(s.width, &color(s.color))
}

/// FNV-1a, which does not depend on the version of the standard library.
pub fn mark(words: impl IntoIterator<Item = u32>) -> u64 {
    words
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
}
fn points(list: &[Pos2]) -> String {
    if list.len() <= 6 {
        return list.iter().map(|p| at(*p)).collect::<Vec<_>>().join(" ");
    }
    let bounds = Rect::from_points(list);
    let mark = mark(
        list.iter()
            .flat_map(|p| [p.x, p.y].map(|v| tenth(v).to_bits())),
    );
    format!("{} points {} {mark:016x}", list.len(), area(bounds))
}

fn shape(s: &Shape, out: &mut String) {
    let text = match s {
        Shape::Noop => return,
        Shape::Vec(list) => return list.iter().for_each(|s| shape(s, out)),
        Shape::Circle(c) => {
            let (fill, line) = (color(c.fill), stroke(&c.stroke));
            format!("circle {} r{} {fill}{line}", at(c.center), tenth(c.radius))
        }
        Shape::LineSegment { points, stroke: s } => {
            format!("line {} {}{}", at(points[0]), at(points[1]), stroke(s))
        }
        Shape::Path(p) => {
            let paint = match &p.stroke.color {
                epaint::ColorMode::Solid(c) => color(*c),
                epaint::ColorMode::UV(_) => "by position".into(),
            };
            let closed = if p.closed { " closed" } else { "" };
            let (fill, line) = (color(p.fill), line(p.stroke.width, &paint));
            format!("path{closed} {} {fill}{line}", points(&p.points))
        }
        Shape::Rect(r) => {
            let c = r.corner_radius;
            let (fill, line) = (color(r.fill), stroke(&r.stroke));
            let mut text = format!("rect {} {fill}{line}", area(r.rect));
            if [c.nw, c.ne, c.sw, c.se] != [0; 4] {
                write!(text, " corners {} {} {} {}", c.nw, c.ne, c.sw, c.se).unwrap();
            }
            if r.blur_width != 0. {
                write!(text, " blur {}", tenth(r.blur_width)).unwrap();
            }
            if let Some(b) = &r.brush {
                write!(text, " texture {:?} {:?}", b.fill_texture_id, b.uv).unwrap();
            }
            text
        }
        Shape::Text(t) => {
            let job = &t.galley.job;
            let mut text = format!("text {} {:?}", area(t.visual_bounding_rect()), job.text);
            for part in &job.sections {
                let f = &part.format;
                let paint = match (t.override_text_color, f.color) {
                    (Some(c), _) => c,
                    (None, Color32::PLACEHOLDER) => t.fallback_color,
                    (None, c) => c,
                };
                let (size, family) = (f.font_id.size, &f.font_id.family);
                write!(text, " {size} {family} {}", color(paint)).unwrap();
            }
            if t.opacity_factor != 1. || t.angle != 0. {
                write!(text, " opacity {} angle {}", t.opacity_factor, t.angle).unwrap();
            }
            if t.galley.elided {
                text += " cut";
            }
            text
        }
        Shape::Mesh(m) => {
            let data = m.vertices.iter().flat_map(|v| {
                let [r, g, b, a] = v.color.to_array().map(u32::from);
                let rgba = r << 24 | g << 16 | b << 8 | a;
                let [u, w] = [v.uv.x, v.uv.y].map(|v| (v * 1000.).round() as u32);
                [
                    tenth(v.pos.x).to_bits(),
                    tenth(v.pos.y).to_bits(),
                    rgba,
                    u,
                    w,
                ]
            });
            let mark = mark(data.chain(m.indices.iter().copied()));
            let (n, id) = (m.vertices.len(), m.texture_id);
            format!("mesh {n} {} {id:?} {mark:016x}", area(m.calc_bounds()))
        }
        // Not used by this application so far. The complete value is long but safe.
        other => format!("{other:?}"),
    };
    out.push_str(&text);
    out.push('\n');
}

/// Everything the frame shows, from back to front.
pub fn frame(out: &FullOutput) -> String {
    let mut text = String::new();
    let root = &out.viewport_output[&egui::ViewportId::ROOT];
    // Tells whether an idle window would keep drawing.
    let again = match root.repaint_delay {
        Duration::ZERO => "at once".into(),
        Duration::MAX => "on input".into(),
        wait => format!("after {} ms", wait.as_millis()),
    };
    writeln!(text, "next frame {again}").unwrap();
    writeln!(text, "cursor {:?}", out.platform_output.cursor_icon).unwrap();
    for command in &root.commands {
        writeln!(text, "command {command:?}").unwrap();
    }
    for command in &out.platform_output.commands {
        writeln!(text, "command {command:?}").unwrap();
    }
    let mut clip = Rect::NOTHING;
    for s in &out.shapes {
        // Rows scrolled out of view are drawn but nobody sees them.
        let bounds = s.shape.visual_bounding_rect();
        if matches!(s.shape, Shape::Noop) || !bounds.intersects(s.clip_rect) {
            continue;
        }
        if s.clip_rect != clip {
            clip = s.clip_rect;
            writeln!(text, "clip {}", area(clip)).unwrap();
        }
        shape(&s.shape, &mut text);
    }
    text
}

/// Every stop of the Tab key with its identity, its place and what a screen reader would say.
pub fn tab_order(app: &mut App) -> String {
    let mut text = String::new();
    let mut first = None;
    for _ in 0..600 {
        let out = app.frame(vec![key(Key::Tab, true, Modifiers::NONE)]);
        app.frame(vec![key(Key::Tab, false, Modifiers::NONE)]);
        let Some(id) = app.window.focused() else {
            continue;
        };
        if first == Some(id) {
            return text;
        }
        first = first.or(Some(id));
        let place = app.window.ctx.read_response(id).map(|r| area(r.rect));
        write!(
            text,
            "{} {}",
            id.short_debug_format(),
            place.unwrap_or_default()
        )
        .unwrap();
        for event in &out.platform_output.events {
            if let OutputEvent::FocusGained(info) = event {
                write!(text, " {:?}", info.typ).unwrap();
                for part in [&info.label, &info.current_text_value]
                    .into_iter()
                    .flatten()
                {
                    write!(text, " {part:?}").unwrap();
                }
                if let Some(value) = info.value {
                    write!(text, " {value}").unwrap();
                }
            }
        }
        text.push('\n');
    }
    panic!("the focus never came back to the first stop:\n{text}");
}

/// A set of named dumps, written to one folder and compared with another.
#[derive(Default)]
pub struct Dump(BTreeMap<String, String>);

impl Dump {
    pub fn add(&mut self, name: String, text: String) {
        let old = self.0.insert(name, text);
        assert!(old.is_none(), "two dumps with one name");
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn write(&self, dir: &Path) {
        assert!(!dir.exists(), "{} exists already", dir.display());
        for (name, text) in &self.0 {
            let path = dir.join(format!("{name}.txt"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }
    pub fn read(dir: &Path) -> Self {
        fn add(dir: &Path, prefix: &str, out: &mut Dump) {
            for entry in fs::read_dir(dir).unwrap().map(|e| e.unwrap()) {
                let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
                if entry.path().is_dir() {
                    add(&entry.path(), &format!("{name}/"), out);
                } else if let Some(name) = name.strip_suffix(".txt") {
                    out.add(name.into(), fs::read_to_string(entry.path()).unwrap());
                }
            }
        }
        let mut out = Self::default();
        add(dir, "", &mut out);
        out
    }
    /// Names of the dumps that differ, each with the first lines of the difference.
    pub fn differences(&self, base: &Self) -> Vec<String> {
        let names = self.0.keys().chain(base.0.keys());
        let names: std::collections::BTreeSet<_> = names.collect();
        names
            .into_iter()
            .filter_map(|name| match (base.0.get(name), self.0.get(name)) {
                (Some(a), Some(b)) if a == b => None,
                (Some(a), Some(b)) => Some(format!("{name}\n{}", changed(a, b))),
                (Some(_), None) => Some(format!("{name}  is missing")),
                (None, _) => Some(format!("{name}  is new")),
            })
            .collect()
    }
}

/// The lines between the common beginning and the common end, at most a few of each side.
fn changed(a: &str, b: &str) -> String {
    let (a, b): (Vec<_>, Vec<_>) = (a.lines().collect(), b.lines().collect());
    let same = |x: &mut dyn Iterator<Item = (&&str, &&str)>| x.take_while(|(a, b)| a == b).count();
    let start = same(&mut a.iter().zip(&b));
    let most = a.len().min(b.len()) - start;
    let end = same(&mut a.iter().rev().zip(b.iter().rev())).min(most);
    let mut out = String::new();
    for (sign, list) in [
        ('-', &a[start..a.len() - end]),
        ('+', &b[start..b.len() - end]),
    ] {
        for text in list.iter().take(4) {
            writeln!(out, "  {sign} {text}").unwrap();
        }
        if list.len() > 4 {
            writeln!(out, "  {sign} and {} lines more", list.len() - 4).unwrap();
        }
    }
    out
}

#[test]
fn a_dump_shows_every_change_and_nothing_else() {
    let frame = |x: f32, name: &str| {
        let mut window = Window::new(vec2(300., 200.));
        let out = window.frame(vec![], |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.label(name);
                let p = ui.painter();
                let curve = (0..40).map(|k| (x + k as f32, (k * k % 50) as f32).into());
                let gray = Stroke::new(1_f32, Color32::GRAY);
                p.add(Shape::line(curve.collect(), gray));
                p.circle_filled((900., 0.).into(), 3., Color32::RED);
            });
        });
        super::dump::frame(&out)
    };
    let base = frame(20., "이름");
    assert_eq!(base, frame(20., "이름"));
    assert!(
        base.contains("\"이름\"") && !base.contains("circle"),
        "{base}"
    );
    let (mut a, mut b) = (Dump::default(), Dump::default());
    a.add("one".into(), base.clone());
    b.add("one".into(), base);
    assert!(b.differences(&a).is_empty());
    b.add("two".into(), frame(20.2, "이름"));
    a.add("two".into(), frame(20., "이름"));
    let text = b.differences(&a);
    assert!(
        text.len() == 1 && text[0].starts_with("two\n  - path"),
        "{text:?}"
    );
    let dir = tempfile::tempdir().unwrap();
    b.write(&dir.path().join("out/new"));
    assert!(
        b.differences(&Dump::read(&dir.path().join("out/new")))
            .is_empty()
    );
}
