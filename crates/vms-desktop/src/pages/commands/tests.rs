use super::{strength::*, wave_form::*, *};
use crate::testkit::{self, pointer};
use crate::ui::widgets::rect;
use crate::workspace::scenario_edits;
use vms_runner::full::scenarios::{self, ALL};
use vms_vehicle::{Params, Tire, VehicleKind, catalog::Design};

const WIDTHS: [f32; 2] = [211., 266.];

fn base(kind: VehicleKind) -> Case {
    Case {
        params: Design::standard(kind).params(),
        ..scenario_edits::base()
    }
}
fn test_case(id: &str) -> Case {
    let s = scenarios::find(id).unwrap();
    let mut c = base(VehicleKind::Sedan);
    c.input.speed_kmh = s.speed_kmh;
    c.duration_us = s.duration_us;
    scenarios::apply(s, &c).unwrap()
}

struct Page {
    window: testkit::Window,
    initial: Case,
    draft: Case,
    open: bool,
    width: f32,
}
impl Page {
    fn new(case: Case, open: bool, width: f32) -> Self {
        let mut page = Self {
            window: testkit::Window::new(vec2(400., 3_000.)),
            initial: case.clone(),
            draft: case,
            open,
            width,
        };
        page.frame(vec![]);
        page
    }
    /// Texts with their bounds, after one frame.
    fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
        let mut c = self.draft.input.controls;
        let scope = Scope {
            case: &self.draft,
            initial: &self.initial,
            now: 0.5,
        };
        let open = &mut self.open;
        let width = self.width;
        let out = self.window.frame(events, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                // The panel already claims the window, so narrow a child instead.
                let max = UiBuilder::new().max_rect(rect(0., 0., width, 3_000.));
                ui.allocate_new_ui(max, |ui| show(ui, &scope, &mut c, open));
            });
        });
        self.draft.input.controls = c;
        testkit::texts(&out)
            .map(|(text, r, _)| (text.to_owned(), r))
            .collect()
    }
    /// Clicks the `nth` text that reads exactly `text`.
    fn click(&mut self, text: &str, nth: usize) {
        let texts = self.frame(vec![]);
        let found: Vec<_> = texts.iter().filter(|(t, _)| t == text).collect();
        assert!(found.len() > nth, "{text} is not on the page: {texts:?}");
        let pos = found[nth].1.center();
        for pressed in [true, false] {
            self.frame(vec![Event::PointerMoved(pos), pointer(pos, pressed)]);
        }
    }
    fn controls(&self) -> Controls {
        self.draft.input.controls
    }
    fn valid(&self) {
        self.draft.validate().unwrap();
    }
}

#[test]
fn drawing_never_edits_and_no_text_overflows_or_overlaps() {
    let mut wrong = std::collections::BTreeSet::new();
    for s in ALL {
        let case = test_case(s.id);
        for width in WIDTHS {
            for open in [false, true] {
                let mut page = Page::new(case.clone(), open, width);
                let texts = page.frame(vec![]);
                assert_eq!(page.controls(), case.input.controls, "{}", s.id);
                for (i, (text, r)) in texts.iter().enumerate() {
                    // Glyph meshes carry up to a pixel of smoothing around them.
                    if r.left() < -1. || r.right() > width + 1. {
                        let (l, r) = (r.left(), r.right());
                        wrong.insert(format!("{width}: {text} spans {l:.1} to {r:.1}"));
                    }
                    for (other, o) in &texts[..i] {
                        if r.shrink(1.).intersect(o.shrink(1.)).is_positive() {
                            wrong.insert(format!("{width}: {text} covers {other}"));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn details_start_with_the_command_the_test_uses() {
    for (id, first) in [
        ("brake-straight", "제동의 세기와 시간"),
        ("lane-single", "핸들 조작의 각도와 시간"),
    ] {
        let texts = Page::new(test_case(id), true, WIDTHS[0]).frame(vec![]);
        let title = texts.iter().find(|(t, _)| t.ends_with("와 시간"));
        assert_eq!(title.map(|(t, _)| t.as_str()), Some(first), "{id}");
    }
}

#[test]
fn opening_and_closing_the_details_keeps_every_bit() {
    for s in ALL {
        let mut page = Page::new(test_case(s.id), false, WIDTHS[1]);
        page.click("세부 설정", 0);
        assert!(page.open);
        page.click("세부 설정 접기", 0);
        assert!(!page.open);
        assert_eq!(page.controls(), page.initial.input.controls, "{}", s.id);
    }
}

#[test]
fn every_test_starts_at_a_named_strength() {
    for s in ALL {
        for kind in VehicleKind::ALL {
            let mut c = base(kind);
            c.input.speed_kmh = s.speed_kmh;
            c.duration_us = s.duration_us;
            let case = scenarios::apply(s, &c).unwrap();
            let reference = Reference::new(&case);
            for command in KINDS {
                let level = reference.level(command, &case.input.controls);
                let used = command.active(&case.input.controls);
                assert!(
                    if used {
                        matches!(level, Some(2 | 3))
                    } else {
                        level == Some(0)
                    },
                    "{} {kind:?} {command:?}: {level:?}",
                    s.id
                );
            }
        }
    }
}

#[test]
fn each_strength_is_valid_distinct_and_reversible() {
    // An original car without a powertrain and a vehicle of the catalog.
    let old = Case {
        params: Params::default(),
        ..scenario_edits::base()
    };
    for common in [old, base(VehicleKind::Pickup)] {
        for s in ALL {
            let mut c = common.clone();
            c.input.speed_kmh = s.speed_kmh;
            c.duration_us = s.duration_us;
            let case = scenarios::apply(s, &c).unwrap();
            let reference = Reference::new(&case);
            for kind in KINDS {
                let start = reference.level(kind, &case.input.controls).unwrap();
                let mut draft = case.clone();
                for level in [1, 2, 3, 0, 3, 1, 2] {
                    let c = &mut draft.input.controls;
                    reference.set_level(kind, level, c, 6.);
                    assert_eq!(reference.level(kind, c), Some(level), "{} {kind:?}", s.id);
                    draft
                        .validate()
                        .unwrap_or_else(|e| panic!("{} {kind:?} {level}: {e}", s.id));
                }
                reference.set_level(kind, start, &mut draft.input.controls, 6.);
                if start > 0 {
                    assert_eq!(draft.input.controls, case.input.controls, "{}", s.id);
                }
            }
        }
    }
}

#[test]
fn clicks_change_strength_direction_and_rear_wheels() {
    let mut page = Page::new(test_case("lane-single"), false, WIDTHS[0]);
    let normal = page.controls().front_steer_deg;
    page.click("크게", 0);
    close(page.controls().front_steer_deg, 1.5 * normal);
    page.click("오른쪽", 0);
    close(page.controls().front_steer_deg, -1.5 * normal);
    page.click("반대쪽", 0);
    let c = page.controls();
    assert!(c.front_steer_deg < 0. && c.rear_steer_deg > 0.);
    page.click("같은 쪽", 0);
    assert!(page.controls().rear_steer_deg < 0.);
    page.click("고정", 0);
    assert_eq!(page.controls().rear_steer_deg, 0.);
    page.valid();
    page.click("이 시험의 권장 동작으로", 0);
    assert_eq!(page.controls(), page.initial.input.controls);
}

#[test]
fn rear_only_steering_can_move_to_the_front() {
    let mut page = Page::new(test_case("steer-rear"), false, WIDTHS[0]);
    let rear = page.controls().rear_steer_deg;
    assert!(rear < 0.);
    page.click("고정", 0);
    assert_eq!(page.controls().front_steer_deg, -rear);
    assert_eq!(page.controls().rear_steer_deg, 0.);
    page.valid();
}

#[test]
fn a_new_command_gets_a_time_and_uses_the_pedal_when_it_can() {
    let mut page = Page::new(test_case("bump-both"), false, WIDTHS[0]);
    // Steering, drive and brake each have their own "안 함" and "보통".
    page.click("보통", 1);
    let c = page.controls();
    assert!(matches!(drive_of(&c), Drive::Pedal(x) if x > 0.));
    assert!(matches!(
        c.program.unwrap().drive_wave,
        Some(Wave::Ramp { start_s, .. }) if start_s > 0.
    ));
    page.valid();

    let mut case = page.initial.clone();
    case.params = Params::default();
    let mut page = Page::new(case, false, WIDTHS[0]);
    page.click("보통", 1);
    assert!(matches!(drive_of(&page.controls()), Drive::Torque([x, 0.]) if x > 0.));
    page.valid();
}

#[test]
fn pedal_and_torque_never_coexist() {
    let mut page = Page::new(test_case("launch"), true, WIDTHS[0]);
    page.click("바퀴 토크", 0);
    let c = page.controls();
    assert_eq!(c.program.unwrap().pedal, 0.);
    assert!(c.front_drive_nm > 0.);
    page.valid();
    // A shape that pushes both ways is allowed for torques only.
    page.draft
        .input
        .controls
        .program
        .as_mut()
        .unwrap()
        .drive_wave = Some(Wave::Sine {
        start_s: 0.7,
        frequency_hz: 1.,
        cycles: 2.,
    });
    page.valid();
    page.click("가속 페달", 0);
    let c = page.controls();
    assert_eq!([c.front_drive_nm, c.rear_drive_nm], [0.; 2]);
    let p = c.program.unwrap();
    assert!(p.pedal > 0.);
    assert_eq!(start_of(&p.drive_wave.unwrap()), 0.7);
    page.valid();
}

#[test]
fn every_shape_can_be_chosen_and_keeps_the_start() {
    for (id, kind) in [
        ("lane-single", Kind::Steer),
        ("launch", Kind::Drive),
        ("brake-hard", Kind::Brake),
    ] {
        for form in FORMS {
            if kind != Kind::Steer && !matches!(form, Form::Ramp | Form::Pulse | Form::Sine) {
                continue;
            }
            let mut page = Page::new(test_case(id), true, WIDTHS[0]);
            let start = start_of(&page.controls().waves()[kind as usize]);
            // The graph above repeats the name of the present shape, and
            // drive and brake share names. The command in use comes first.
            let name = form.name(kind);
            let texts = page.frame(vec![]);
            let matches = texts.iter().filter(|(t, _)| t == name).count();
            let nth = if kind == Kind::Steer {
                matches - 1
            } else {
                matches - 2
            };
            page.click(name, nth);
            let wave = page.controls().waves()[kind as usize];
            assert_eq!(Form::of(&wave), form, "{id}");
            assert_eq!(start_of(&wave), start);
            page.valid();
        }
    }
}

#[test]
fn grip_change_respects_the_friction_floor() {
    let mut case = test_case("brake-straight");
    case.params.mu = 0.1;
    case.params.tire = Some([Tire::default(); 2]);
    let mut page = Page::new(case, true, WIDTHS[0]);
    page.click("도중에 바뀜", 0);
    assert!(page.controls().program.unwrap().grip_after.is_some());
    page.valid();
    page.click("계속 같음", 0);
    assert!(page.controls().program.unwrap().grip_after.is_none());
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9 * b.abs(), "{a} is not {b}");
}
