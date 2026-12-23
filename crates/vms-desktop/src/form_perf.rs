//! Behavior and CPU cost of the settings forms through the real inspector.
//!
//! The timing test is ignored by default. It covers egui layout and
//! tessellation on the CPU, not texture upload, the GPU or the display:
//! `cargo test --offline --release -j 2 -p vms-desktop form_cost -- --ignored --nocapture --test-threads=1`
use super::*;
use crate::app::Section;
use crate::testkit::{self, App, Part, Window, pointer, scroll};
use eframe::egui::{self, Event, Key, Modifiers, Pos2, pos2, vec2};
use vms_runner::full::Case;

/// Panel widths that leave 211 and 297 points for the rows.
const PANELS: [f32; 2] = [245., 331.];
const PAGES: [(Section, &str); 3] = [
    (Section::Experiment, "시험 조건"),
    (Section::Vehicle, "차량"),
    (Section::Controls, "조향과 가감속"),
];

fn simple(scenario: &str, section: Section, width: f32, height: f32) -> App {
    let argv = ["VMS-Desktop", "--scenario", scenario];
    let mut form = App::sized(&argv, vec2(width, height), Part::Inspector);
    form.work.section = section;
    form.settle();
    form
}
fn detailed(scenario: &str, section: Section, width: f32, height: f32) -> App {
    let mut form = simple(scenario, section, width, height);
    form.details(true);
    form.settle();
    form
}
fn json(case: &Case) -> String {
    case.to_json().to_string()
}

#[test]
fn tab_visits_the_same_fields_in_a_short_and_a_tall_window() {
    for (section, name) in PAGES {
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            // Everything is on screen in the tall one.
            let mut tall = detailed("bump-both", section, PANELS[1], 6000.);
            let mut short = detailed("bump-both", section, PANELS[1], 420.);
            let before = json(&short.work.draft);
            let expected = tall.round(modifiers);
            assert!(expected.len() > 10, "{name}: {}", expected.len());
            // The scroll area and its bar take a turn only if there is overflow.
            let mut order = short.round(modifiers);
            let all = order.len();
            order.retain(|id| expected.contains(id));
            assert!(all <= order.len() + 2, "{name}");
            assert_eq!(order, expected, "{name} {modifiers:?}");
            assert_eq!(json(&short.work.draft), before, "{name}");
        }
    }
}

#[test]
fn a_field_reached_by_tab_scrolls_into_view_and_takes_typed_text() {
    let mut form = detailed("bump-both", Section::Vehicle, PANELS[0], 420.);
    let all = form.round(Modifiers::NONE).len();
    let mut form = detailed("bump-both", Section::Vehicle, PANELS[0], 420.);
    let mut numbers = 0;
    for step in 0..all {
        form.press(Key::Tab, Modifiers::NONE);
        form.settle();
        let id = form.window.focused().unwrap();
        // Only an open number box has the state of a text editor.
        if egui::TextEdit::load_state(&form.window.ctx, id).is_none() {
            continue;
        }
        numbers += 1;
        let r = form.window.ctx.read_response(id).unwrap().rect;
        assert!(
            r.top() > 55. && r.bottom() < 425.,
            "step {step}: {r:?} is outside the form"
        );
    }
    assert!(numbers > 30, "{numbers}");

    // The very first number of the details is the sprung mass.
    let mut form = detailed("bump-both", Section::Vehicle, PANELS[0], 420.);
    let old = form.work.draft.clone();
    // Keep pressing until a text editor, not a button, has the focus.
    for _ in 0..200 {
        form.frame(vec![
            Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            },
            Event::Text("1234.5".into()),
        ]);
        if form.work.draft != old {
            break;
        }
        form.press(Key::Tab, Modifiers::NONE);
    }
    assert_eq!(form.work.draft.params.sprung_mass_kg, 1234.5);
    // Moving on commits nothing else.
    form.press(Key::Tab, Modifiers::NONE);
    form.settle();
    let mut wanted = old.params;
    wanted.sprung_mass_kg = 1234.5;
    assert_eq!(form.work.draft.params, wanted);
}

#[test]
fn text_being_typed_survives_scrolling_out_of_view() {
    let mut form = detailed("bump-both", Section::Vehicle, PANELS[1], 600.);
    let mut wanted = form.work.draft.params;
    let at = find_row(&mut form, "현가 질량");
    form.click(at);
    form.settle();
    let id = form.window.focused().expect("a click opens the editor");
    form.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Text("1500".into()),
    ]);
    for _ in 0..6 {
        form.wheel(-300.);
    }
    let r = form.window.ctx.read_response(id).unwrap().rect;
    assert!(r.bottom() < 0., "still visible at {r:?}");
    assert_eq!(form.window.focused(), Some(id));
    form.press(Key::Enter, Modifiers::NONE);
    form.settle();
    wanted.sprung_mass_kg = 1500.;
    assert_eq!(form.work.draft.params, wanted);
}

#[test]
fn a_drag_that_leaves_the_view_keeps_changing_the_same_value() {
    let mut form = detailed("bump-both", Section::Vehicle, PANELS[1], 600.);
    let old = form.work.draft.params;
    let at = find_row(&mut form, "현가 질량");
    form.frame(vec![Event::PointerMoved(at), pointer(at, true)]);
    form.frame(vec![Event::PointerMoved(at + vec2(20., 0.))]);
    let first = form.work.draft.params.sprung_mass_kg;
    assert!(first > old.sprung_mass_kg);
    // Up is an increase too, and the row can scroll away during the drag.
    for i in 1..=6 {
        form.frame(vec![
            scroll(-300.),
            Event::PointerMoved(at + vec2(20. + 10. * i as f32, 0.)),
        ]);
    }
    let end = at + vec2(80., 0.);
    form.frame(vec![pointer(end, false)]);
    let mut now = form.work.draft.params;
    assert!(now.sprung_mass_kg > first);
    now.sprung_mass_kg = old.sprung_mass_kg;
    assert_eq!(now, old);
}

/// Scrolls until the row is well inside the form. Returns its number box.
fn find_row(form: &mut App, name: &str) -> Pos2 {
    for _ in 0..80 {
        let r = form.texts().into_iter().find(|(t, _)| t == name);
        if let Some((_, r)) = r
            && r.top() > 90.
            && r.bottom() < form.window.size.y - 40.
        {
            // The box ends 40 points left of the row, itself 19 from the edge.
            return pos2(form.window.size.x - 95., r.center().y);
        }
        form.wheel(-60.);
        form.settle();
    }
    panic!("{name} was not found");
}

#[test]
fn opening_scrolling_and_closing_keep_every_bit() {
    for scenario in ["bump-both", "rough-broken", "lane-double"] {
        for (section, name) in PAGES {
            for width in PANELS {
                let mut form = simple(scenario, section, width, 700.);
                let before = json(&form.work.draft);
                form.click(pos2(width - 89., 24.));
                assert!(form.work.studio.detail[section as usize], "{name}");
                for y in [-400.; 12].into_iter().chain([400.; 12]) {
                    form.wheel(y);
                }
                form.click(pos2(width - 89., 24.));
                assert!(!form.work.studio.detail[section as usize], "{name}");
                form.settle();
                assert_eq!(json(&form.work.draft), before, "{scenario} {name} {width}");
            }
        }
    }
}

#[test]
fn a_choice_below_the_fold_still_answers_a_click() {
    let mut form = detailed("lane-double", Section::Controls, PANELS[0], 500.);
    for _ in 0..80 {
        if form
            .texts()
            .iter()
            .any(|(t, r)| t == "도중에 바뀜" && r.bottom() < 480.)
        {
            break;
        }
        form.wheel(-60.);
        form.settle();
    }
    let changes = |f: &App| {
        let p = f.work.draft.input.controls.program;
        p.is_some_and(|p| p.grip_after.is_some())
    };
    assert!(!changes(&form));
    form.click_text("도중에 바뀜");
    assert!(changes(&form));
}

/// Shapes handed to the tessellator and triangles left after clipping. Unlike
/// the times, these do not depend on what else the machine is doing.
fn load(form: &mut App, open: bool) -> [usize; 2] {
    form.details(open);
    form.settle();
    let out = form.frame(vec![]);
    let shapes = out.shapes.len();
    let meshes = form.window.ctx.tessellate(out.shapes, out.pixels_per_point);
    let triangles = meshes.iter().map(|m| match &m.primitive {
        egui::epaint::Primitive::Mesh(m) => m.indices.len() / 3,
        egui::epaint::Primitive::Callback(_) => 0,
    });
    [shapes, triangles.sum()]
}
/// Time of one pass and of its tessellation, ms.
fn timed(form: &mut App) -> [f64; 2] {
    let input = form.window.input(vec![]);
    let start = Instant::now();
    let out = form
        .window
        .ctx
        .run(input, |ctx| testkit::show(&mut form.work, form.part, ctx));
    let middle = Instant::now();
    let meshes = form.window.ctx.tessellate(out.shapes, out.pixels_per_point);
    let end = Instant::now();
    std::hint::black_box(meshes);
    [middle - start, end - middle].map(|t| t.as_secs_f64() * 1e3)
}
fn percentiles(mut x: Vec<f64>) -> String {
    x.sort_by(f64::total_cmp);
    let at = |p: f64| x[((x.len() - 1) as f64 * p).round() as usize];
    format!("p50 {:.3} p95 {:.3}", at(0.5), at(0.95))
}

#[test]
#[ignore = "timing: run alone on a quiet machine"]
fn form_cost() {
    const FRESH: usize = 10;
    const FRAMES: usize = 300;
    println!("times in ms: layout, then tessellation");
    for scenario in ["bump-both", "rough-broken"] {
        for (section, name) in PAGES {
            for (full, width, height) in [
                (false, PANELS[0], 813.),
                (false, PANELS[1], 813.),
                (true, 1500., 900.),
            ] {
                let mut first = [vec![], vec![]];
                let mut again = [vec![], vec![]];
                let mut form = simple(scenario, section, width, height);
                if full {
                    form.part = Part::Everything;
                }
                for _ in 0..FRESH {
                    // Fresh fonts and memory: the first toggle draws new glyphs.
                    form.window = Window::new(form.window.size);
                    for _ in 0..5 {
                        timed(&mut form);
                    }
                    for out in [&mut first, &mut again] {
                        form.details(true);
                        for (list, t) in out.iter_mut().zip(timed(&mut form)) {
                            list.push(t);
                        }
                        for _ in 0..5 {
                            timed(&mut form);
                        }
                        form.details(false);
                        for _ in 0..5 {
                            timed(&mut form);
                        }
                    }
                }
                let mut steady = |open| {
                    form.details(open);
                    for _ in 0..20 {
                        timed(&mut form);
                    }
                    let mut lists = [vec![], vec![]];
                    for _ in 0..FRAMES {
                        for (list, t) in lists.iter_mut().zip(timed(&mut form)) {
                            list.push(t);
                        }
                    }
                    lists
                };
                let (simple, open) = (steady(false), steady(true));
                let part = if full { "app" } else { "form" };
                println!("{scenario} | {name} | {part} {width}");
                if !full {
                    let [a, b] = [false, true].map(|open| load(&mut form, open));
                    println!("  shapes, triangles: simple {a:?}, details {b:?}");
                }
                for (what, [layout, mesh]) in [
                    ("first toggle", first),
                    ("next toggle", again),
                    ("simple", simple),
                    ("details", open),
                ] {
                    println!(
                        "  {what:12} {} | {}",
                        percentiles(layout),
                        percentiles(mesh)
                    );
                }
            }
        }
    }
}
