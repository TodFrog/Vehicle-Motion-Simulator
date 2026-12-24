use super::*;
use crate::{
    testkit::{self, key, pointer},
    workspace::messages::world_issue,
};
use vms_lab::world::Waypoint;

struct Rig {
    window: testkit::Window,
    panel: Panel,
    case: Case,
    world: World,
    detailed: bool,
    width: f32,
    /// Of the whole window; at least `width`.
    screen: f32,
    texts: Vec<(String, Rect)>,
    /// Exact corners of the pictures, below the text margin.
    corners: Vec<Pos2>,
    actions: Vec<Action>,
}
impl Rig {
    fn new() -> Self {
        let mut case = Case::default();
        case.input.speed_kmh = 60.;
        let mut rig = Self {
            window: testkit::Window::new(vec2(211., 4000.)),
            panel: Panel::default(),
            case,
            world: World::default(),
            detailed: false,
            width: 211.,
            screen: 0.,
            texts: Vec::new(),
            corners: Vec::new(),
            actions: Vec::new(),
        };
        rig.window.step = 0.05;
        rig.frame(vec![]);
        rig
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.window.size.x = self.width.max(self.screen);
        let width = self.width;
        let out = self.window.frame(events, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let column = UiBuilder::new().max_rect(rect(0., 0., width, 4000.));
                let shown = ui.scope_builder(column, |ui| {
                    self.panel
                        .show(ui, &self.case, &mut self.world, self.detailed)
                });
                self.actions.extend(shown.inner);
                let used = shown.response.rect.width();
                assert!(used <= width + 0.5, "{used} > {width}");
            });
        });
        self.texts.clear();
        self.corners.clear();
        for clipped in out.shapes {
            if let Shape::Text(t) = clipped.shape {
                let r = t.visual_bounding_rect();
                if t.galley.text() == "앞" {
                    self.corners.push(t.pos - vec2(9., 8.));
                }
                self.texts.push((t.galley.text().to_owned(), r));
            }
        }
    }
    fn sees(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(text))
    }
    fn find(&self, text: &str) -> Pos2 {
        let found = self.texts.iter().find(|(t, _)| t == text);
        found
            .unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts))
            .1
            .center()
    }
    fn click_at(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![pointer(pos, true)]);
        self.frame(vec![pointer(pos, false)]);
        // Away from every control, and past a double click.
        self.window.wait(1.);
        self.frame(vec![Event::PointerMoved(pos2(1., 3999.))]);
    }
    /// Press, move in two steps and release.
    fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![press(from, true)]);
        self.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame(vec![press(to, false)]);
        self.window.wait(1.);
        self.frame(vec![Event::PointerMoved(pos2(1., 3999.))]);
    }
    fn press(&mut self, code: Key, modifiers: Modifiers) {
        self.frame(vec![key(code, true, modifiers)]);
        self.frame(vec![]);
    }
    /// The last one is in the window above the column.
    fn click_last(&mut self, text: &str) {
        let found = self.texts.iter().rfind(|(t, _)| t == text);
        let at = found.unwrap_or_else(|| panic!("no {text:?}")).1.center();
        self.click_at(at);
    }
    fn small(&self) -> diagram::View {
        let size = (1.18 * self.width).clamp(236., 310.);
        let canvas = Rect::from_min_size(self.corners[0], vec2(self.width, size));
        diagram::View::new(canvas, &Outline::of(&self.case.params))
    }
    /// The picture in the editor window.
    fn large(&self) -> diagram::View {
        let canvas = Rect::from_min_size(self.corners[1], vec2(570., 600.));
        diagram::View::filled(canvas, &Outline::of(&self.case.params), diagram::LARGE)
    }
    fn click(&mut self, text: &str) {
        self.click_at(self.find(text));
    }
    /// Types into the number on the row of a label.
    fn enter(&mut self, name: &str, value: &str) {
        let y = self.find(name).y;
        self.click_at(pos2(self.width - 73., y));
        self.frame(vec![key(Key::A, true, Modifiers::COMMAND)]);
        self.frame(vec![Event::Text(value.into())]);
        self.frame(vec![key(Key::Enter, true, Modifiers::NONE)]);
        self.frame(vec![]);
    }
    fn valid(&self) {
        self.world.validate(self.case.step_us).unwrap();
    }
    fn load(&mut self, world: World) {
        self.world = world;
        self.frame(vec![]);
    }
}

#[test]
fn showing_changes_nothing_and_fits_the_column() {
    let mut full = Example::CutIn.world(&Params::default(), 60., 12, true);
    // Off the display precision and off the suggested layout.
    full.sensors[3].position_m[0] = -3.123456789;
    full.traffic[0].size_m[0] = 4.7512345;
    for width in [211., 254., 297.] {
        for world in [World::default(), full.clone()] {
            for detailed in [false, true] {
                for selected in [None, Some(3)] {
                    let mut rig = Rig::new();
                    rig.width = width;
                    rig.detailed = detailed;
                    rig.panel.selected = selected;
                    rig.load(world.clone());
                    rig.panel.selected = selected;
                    rig.frame(vec![]);
                    rig.frame(vec![]);
                    assert_eq!(rig.world, world);
                    assert!(rig.actions.is_empty());
                    for (text, r) in rig.texts.iter().filter(|(t, _)| !t.is_empty()) {
                        assert!(
                            r.left() >= -0.5 && r.right() <= width + 0.5,
                            "{text:?} {r:?} in {width}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_situation_changes_only_traffic_and_suggests_its_duration() {
    let mut rig = Rig::new();
    rig.load(Example::Following.world(&rig.case.params, 60., 3, true));
    rig.world.seed = 7;
    rig.world.sensors[1].yaw_deg = 12.5;
    rig.world.acc.as_mut().unwrap().time_gap_s = 2.2;
    rig.frame(vec![]);
    let old = rig.world.clone();
    rig.click("앞차 급제동");
    assert_eq!(
        scene(&rig.world.traffic),
        Scene::Example(Example::HardBraking)
    );
    assert_eq!((rig.world.seed, &rig.world.acc), (7, &old.acc));
    assert_eq!(rig.world.sensors, old.sensors);
    assert!(rig.actions.is_empty());
    rig.click("권장 시간 25초 적용");
    assert_eq!(rig.actions, [Action::Duration(25.)]);
    rig.case.duration_us = 25_000_000;
    rig.frame(vec![]);
    assert!(!rig.sees("권장 시간"));

    // Choosing the current one again keeps its edits.
    rig.detailed = true;
    rig.frame(vec![]);
    rig.enter("감속도", "3.5");
    let edited = rig.world.traffic.clone();
    assert!(matches!(
        edited[0].motion,
        Motion::Drive { brake: Some(b), .. } if b.decel_mps2 == 3.5
    ));
    rig.click("앞차 급제동");
    assert_eq!(rig.world.traffic, edited);
    rig.click("교통 없음");
    assert!(rig.world.traffic.is_empty());
    rig.click("이전 교통으로 되돌리기");
    assert_eq!(rig.world.traffic, edited);
    rig.click("이 상황 기본값 복원");
    assert_eq!(
        rig.world.traffic,
        example_traffic(Example::HardBraking, &rig.case)
    );
    rig.valid();
    rig.click("교통 CSV 불러오기");
    assert_eq!(rig.actions.last(), Some(&Action::ImportTraffic));
}

#[test]
fn limits_of_speed_and_steps_are_explained() {
    let mut rig = Rig::new();
    rig.case.input.speed_kmh = 20.;
    rig.frame(vec![]);
    assert!(rig.sees("끼어들기가 너무 급합니다"));
    rig.click("끼어들기");
    assert!(rig.world.traffic.is_empty());
    rig.case.step_us = 250;
    rig.click("앞차 따라가기");
    assert!(rig.sees("최대 40,000단계"));
    rig.click("권장 시간 15초 적용");
    assert!(rig.actions.is_empty());
    // 15 s is not a multiple of 700 us.
    rig.case.step_us = 700;
    rig.frame(vec![]);
    rig.click("권장 시간 15초 적용");
    let [Action::Duration(s)] = rig.actions[..] else {
        panic!("{:?}", rig.actions)
    };
    assert_eq!((s * 1e6).round() as u64 % 700, 0);
    assert!((15.0..15.001).contains(&s));
}

#[test]
fn a_changed_count_keeps_edited_sensors_and_the_one_of_the_acc() {
    let mut rig = Rig::new();
    rig.click("5");
    assert_eq!(rig.world.sensors, default_sensors(5, &rig.case.params));
    rig.world.sensors[0].range_m = 111.;
    // A change by the application starts a new history, edits do not.
    rig.frame(vec![]);
    rig.detailed = true;
    rig.panel.selected = Some(4);
    rig.frame(vec![]);
    rig.enter("최대 거리", "77");
    let edited = rig.world.sensors.clone();
    assert_eq!(edited[4].range_m, 77.);
    rig.click("3");
    assert_eq!(rig.world.sensors, edited[..3]);
    assert_eq!(rig.panel.selected, None);
    rig.click("+");
    rig.click("+");
    assert_eq!(rig.world.sensors, edited);
    rig.click("12");
    assert_eq!(rig.world.sensors[..5], edited);
    rig.valid();

    rig.click("켬");
    rig.world.acc.as_mut().unwrap().sensor = "roof-lidar".into();
    rig.frame(vec![]);
    rig.click("0");
    assert_eq!(rig.world.sensors.len(), 1);
    assert_eq!(rig.world.sensors[0].id, "roof-lidar");
    assert!(rig.sees("ACC를 먼저 끄세요"));
    rig.valid();
    rig.click("끔");
    rig.click("0");
    assert!(rig.world.sensors.is_empty());
}

#[test]
fn acc_brings_its_sensor_and_remembers_its_settings() {
    let mut rig = Rig::new();
    rig.case.step_us = 700;
    rig.case.input.controls.front_drive_nm = 100.;
    rig.case.input.controls.brake_nm = 50.;
    rig.case.input.controls.front_steer_deg = 1.;
    rig.frame(vec![]);
    assert!(rig.sees("센서를 하나 추가"));
    rig.click("켬");
    let acc = rig.world.acc.clone().unwrap();
    assert_eq!(
        (acc.sensor.as_str(), acc.set_speed_kmh),
        ("front-radar", 60.)
    );
    rig.valid();
    for text in ["ACC가 구동을 대신", "더 센 쪽", "조향은 시험 명령"] {
        assert!(rig.sees(text), "{text}");
    }
    rig.click("멀리");
    rig.enter("목표 속도", "72");
    rig.click("끔");
    assert!(rig.world.acc.is_none());
    rig.click("켬");
    let again = rig.world.acc.clone().unwrap();
    assert_eq!((again.time_gap_s, again.set_speed_kmh), (2.5, 72.));

    // A sensor turned away is reported, and another one can be chosen.
    rig.click("3");
    rig.world.sensors[0].yaw_deg = 90.;
    rig.frame(vec![]);
    rig.frame(vec![]);
    assert!(rig.sees("45도 안쪽"));
    rig.world.acc.as_mut().unwrap().sensor = "front-camera".into();
    rig.frame(vec![]);
    rig.frame(vec![]);
    rig.valid();
}

#[test]
fn sensors_are_chosen_in_the_picture_changed_and_restored() {
    let mut rig = Rig::new();
    rig.click("8");
    let car = Outline::of(&rig.case.params);
    let title = rig.texts.iter().find(|(t, _)| t == "앞").unwrap().1;
    let canvas = rect(
        0.,
        title.top() - 8.,
        211.,
        (1.18f32 * 211.).clamp(236., 310.),
    );
    let view = diagram::View::new(canvas, &car);
    // The text box adds a margin of a few points at the top.
    let marker = diagram::markers(&view, &rig.world.sensors)[3];
    rig.click_at(marker);
    assert_eq!(rig.panel.selected, Some(3));
    let old = rig.world.sensors[3].clone();
    rig.click("카메라");
    let new = rig.world.sensors[3].clone();
    assert_eq!(new.kind, SensorKind::Camera);
    assert_eq!((new.position_m, new.yaw_deg), (old.position_m, old.yaw_deg));
    rig.detailed = true;
    rig.frame(vec![]);
    rig.enter("측정 주기", "33");
    assert_eq!(rig.world.sensors[3].period_us, 33_000);
    rig.click("이 센서 기본값 복원");
    assert_eq!(rig.world.sensors[3], old);
    rig.click("이전 센서로 되돌리기");
    assert_eq!(rig.world.sensors[3].period_us, 33_000);
    let edited = rig.world.sensors.clone();
    rig.click("모든 센서 기본 배치로");
    assert_eq!(rig.world.sensors, default_sensors(8, &rig.case.params));
    rig.click("이전 센서로 되돌리기");
    assert_eq!(rig.world.sensors, edited);
    // Empty space clears the selection.
    rig.panel.selected = Some(0);
    rig.frame(vec![]);
    rig.click_at(canvas.right_bottom() - vec2(8., 8.));
    assert_eq!(rig.panel.selected, None);
}

#[test]
fn markers_stay_apart_even_at_one_point() {
    let mut sensors = default_sensors(12, &Params::default());
    for s in &mut sensors[..4] {
        s.position_m = [2.3, 0., 0.5];
    }
    let car = Outline::of(&Params::default());
    let view = diagram::View::new(rect(0., 0., 211., 249.), &car);
    let points = diagram::markers(&view, &sensors);
    for i in 0..points.len() {
        for j in 0..i {
            assert!(points[i].distance(points[j]) > 11., "{i} {j} {points:?}");
        }
    }
}

#[test]
fn another_file_clears_the_history_and_off_grid_times_can_be_fixed() {
    let mut rig = Rig::new();
    rig.click("5");
    rig.click("모든 센서 기본 배치로");
    rig.click("앞차 따라가기");
    rig.click("교통 없음");
    assert!(rig.sees("이전 센서로 되돌리기") && rig.sees("이전 교통으로 되돌리기"));
    rig.load(Example::CutIn.world(&rig.case.params, 80., 2, true));
    assert!(!rig.sees("되돌리기"));
    rig.case.step_us = 700;
    rig.frame(vec![]);
    assert!(rig.sees("배수가 아닙니다"));
    rig.click("시간 값 자동으로 맞추기");
    rig.valid();
}

#[test]
fn a_long_recording_is_kept_and_only_summarised() {
    let points: Vec<_> = (0..20_000)
        .map(|i| Waypoint {
            time_s: f64::from(i) * 0.01,
            x_m: 20. + f64::from(i) * 0.2,
            y_m: 0.,
            z_m: 0.,
            yaw_rad: 0.,
            velocity_mps: Some([20., 0.]),
        })
        .collect();
    let mut world = World::default();
    for i in 0..16 {
        let mut t = Traffic::leading(&format!("flow.{i}"), 0., 0.);
        t.motion = Motion::Trajectory {
            points: points.clone(),
        };
        world.traffic.push(t);
    }
    let mut rig = Rig::new();
    rig.detailed = true;
    rig.load(world.clone());
    assert!(rig.sees("불러온 교통: 16대") && rig.sees("20000점"));
    let start = std::time::Instant::now();
    for _ in 0..100 {
        rig.frame(vec![]);
    }
    let each = start.elapsed() / 100;
    println!("frame with 320000 points: {each:?}");
    assert!(each.as_millis() < 50);
    assert!(rig.world == world);
    rig.click("교통 없음");
    rig.click("이전 교통으로 되돌리기");
    assert!(rig.world == world);
}

#[test]
fn every_known_error_has_advice() {
    let world = Example::HardBraking.world(&Params::default(), 60., 3, true);
    type Edit = (fn(&mut World), &'static str);
    let edits: [Edit; 9] = [
        (|w| w.sensors[1].id = "1".into(), "2번 센서에 쓸 수 없는"),
        (
            |w| {
                w.traffic = Example::CutIn
                    .world(&Params::default(), 10., 0, false)
                    .traffic
            },
            "1번 차량의 차로 변경",
        ),
        (|w| w.acc.as_mut().unwrap().period_us = 1, "ACC의 시간 값"),
        (|w| w.sensors[1].range_m = 0., "2번 센서"),
        (|w| w.sensors[1].delay_us = 1, "2번 센서의 주기나 지연"),
        (|w| w.traffic[0].size_m[0] = 0., "1번 차량"),
        (|w| w.acc.as_mut().unwrap().sensor = "x".into(), "다른 센서"),
        (|w| w.sensors[0].yaw_deg = 90., "45도"),
        (|w| w.acc.as_mut().unwrap().timeout_us = 1000, "유효 시간"),
    ];
    for (edit, text) in edits {
        let mut w = world.clone();
        edit(&mut w);
        let advice = world_issue(&w.validate(1000).unwrap_err());
        assert!(advice.contains(text), "{advice}");
    }
}

#[test]
fn an_added_sensor_is_placed_by_the_user_and_stays_there() {
    let mut rig = Rig::new();
    rig.click("+");
    rig.click("+");
    rig.click("+");
    assert_eq!(rig.panel.selected, Some(2));
    let others = rig.world.sensors[..2].to_vec();
    let old = rig.world.sensors[2].clone();
    let view = rig.small();
    let from = diagram::markers(&view, &rig.world.sensors)[2];
    let [x, y, _] = old.position_m;
    let way = view.at(x - 1., y + 0.5) - view.at(x, y);
    rig.drag(from, from + way, Modifiers::NONE);
    let new = rig.world.sensors[2].clone();
    assert!((new.position_m[0] - (x - 1.)).abs() < 0.03, "{new:?}");
    assert!((new.position_m[1] - (y + 0.5)).abs() < 0.03, "{new:?}");
    // Nothing but the place, and nobody else.
    let same = Sensor {
        position_m: old.position_m,
        ..new.clone()
    };
    assert_eq!(same, old);
    assert_eq!(rig.world.sensors[..2], others);

    // More sensors, fewer sensors and a deleted neighbour leave it alone.
    rig.click("+");
    assert_eq!(rig.world.sensors[2], new);
    rig.click("-");
    assert_eq!(rig.world.sensors[2], new);
    rig.panel.selected = Some(0);
    rig.frame(vec![]);
    rig.click("이 센서 삭제");
    assert_eq!(rig.world.sensors, [others[1].clone(), new.clone()]);
    // The whole drag is one step back.
    for _ in 0..4 {
        rig.click("이전 센서로 되돌리기");
    }
    assert_eq!(rig.world.sensors[2], old);
    rig.valid();
}

#[test]
fn the_knob_turns_a_sensor_but_not_the_one_of_the_acc_backwards() {
    let mut rig = Rig::new();
    rig.click("+");
    let view = rig.small();
    let at = diagram::markers(&view, &rig.world.sensors)[0];
    let position = rig.world.sensors[0].position_m;
    let knob = at - vec2(0., 28.);
    rig.drag(knob, at + vec2(-40., 0.), Modifiers::NONE);
    assert_eq!(rig.world.sensors[0].yaw_deg, 90.);
    assert_eq!(rig.world.sensors[0].position_m, position);
    let knob = at - vec2(28., 0.);
    rig.drag(knob, at - vec2(0., 40.), Modifiers::NONE);
    assert_eq!(rig.world.sensors[0].yaw_deg, 0.);

    rig.click("켬");
    let view = rig.small();
    let at = diagram::markers(&view, &rig.world.sensors)[0];
    rig.drag(at - vec2(0., 28.), at + vec2(-40., 0.), Modifiers::NONE);
    assert_eq!(rig.world.sensors[0].yaw_deg, 45.);
    rig.valid();
    // Neither deleted nor made short-sighted.
    rig.click("이 센서 삭제");
    assert_eq!(rig.world.sensors.len(), 1);
    assert!(!rig.texts.iter().any(|(t, _)| t == "초음파"));
}

#[test]
fn the_editor_adds_where_the_user_clicks_and_owns_its_keys() {
    let mut rig = Rig::new();
    (rig.width, rig.screen) = (254., 1200.);
    rig.frame(vec![]);
    assert!(!rig.panel.editor_open());
    rig.click("크게 보고 배치하기");
    rig.frame(vec![]);
    assert!(rig.panel.editor_open());
    // A usual spot, exactly.
    rig.click_last("+ 카메라");
    let spot = Spot::LeftMirror.mount(&rig.case.params, SensorKind::Camera);
    let [x, y, _] = spot.position_m;
    rig.click_at(rig.large().at(x, y));
    assert_eq!(rig.world.sensors.len(), 1);
    assert_eq!(rig.world.sensors[0].position_m, spot.position_m);
    assert_eq!(rig.world.sensors[0].yaw_deg, 90.);
    assert_eq!(rig.panel.selected, Some(0));
    // A free place on the car. The mode ends after one sensor.
    rig.click_last("+ 라이다");
    rig.click_at(rig.large().at(-0.6, 0.));
    let free = rig.world.sensors[1].clone();
    assert_eq!(free.kind, SensorKind::Lidar);
    assert!((free.position_m[0] + 0.6).abs() < 0.03 && free.position_m[1].abs() < 0.03);
    rig.click_at(rig.large().at(-1.2, 0.));
    assert_eq!(rig.world.sensors.len(), 2);

    rig.panel.selected = Some(1);
    rig.press(Key::ArrowUp, Modifiers::NONE);
    let moved = rig.world.sensors[1].position_m[0] - free.position_m[0];
    assert!((moved - 0.05).abs() < 1e-9, "{moved}");
    rig.press(Key::Z, Modifiers::COMMAND);
    assert_eq!(rig.world.sensors[1], free);
    rig.panel.selected = Some(0);
    rig.click_last("반대쪽에 하나 더");
    assert_eq!(rig.world.sensors[2].position_m[1], -y);
    rig.press(Key::Delete, Modifiers::NONE);
    assert_eq!(rig.world.sensors.len(), 2);
    // Escape first ends the adding, then closes.
    rig.click_last("+ 레이더");
    rig.press(Key::Escape, Modifiers::NONE);
    assert!(rig.panel.editor_open());
    rig.press(Key::Escape, Modifiers::NONE);
    assert!(!rig.panel.editor_open());
    rig.valid();
}

#[test]
fn a_reference_layout_is_explained_and_can_be_taken_back() {
    let mut rig = Rig::new();
    rig.click("5");
    rig.click("켬");
    rig.click("멀리");
    rig.world.sensors[1].range_m = 55.;
    rig.frame(vec![]);
    rig.panel.selected = Some(1);
    rig.frame(vec![]);
    rig.click("이 센서 삭제");
    let old = rig.world.clone();
    rig.click("아이오닉 5 참고, 주차 (12개)");
    assert_eq!(rig.world, old, "no forward sensor for the ACC");
    rig.click("모델 3 현행 참고, 앞 범퍼 추가 (8개)");
    assert_eq!(rig.world.sensors[7].id, "front-bumper-camera");
    assert!(rig.sees("선택 사양인 앞 범퍼 카메라 1개") && rig.sees("www.tesla.com"));
    rig.click("테슬라 모델 3 현행 참고 (7개)");
    assert_eq!(rig.world.sensors.len(), 7);
    rig.click("테슬라 모델 3 구형 참고 (8개)");
    assert_eq!(rig.world.sensors.len(), 8);
    let acc = rig.world.acc.clone().unwrap();
    assert_eq!((acc.sensor.as_str(), acc.time_gap_s), ("front-camera", 2.5));
    for text in [
        "문서에서 확인: 외부 카메라 8개",
        "가정: ",
        "static.nhtsa.gov",
    ] {
        assert!(rig.sees(text), "{text}");
    }
    rig.valid();
    for _ in 0..3 {
        rig.click("이전 센서로 되돌리기");
    }
    assert_eq!(rig.world, old);
    assert!(!rig.sees("문서에서 확인"));
}

#[test]
fn more_sensors_never_share_a_place() {
    let mut rig = Rig::new();
    rig.click("테슬라 모델 3 구형 참고 (8개)");
    let old = rig.world.sensors.clone();
    rig.click("12");
    assert_eq!(rig.world.sensors.len(), 12);
    assert_eq!(rig.world.sensors[..8], old);
    for (i, a) in rig.world.sensors.iter().enumerate() {
        for b in &rig.world.sensors[..i] {
            assert!(a.kind != b.kind || a.position_m != b.position_m);
        }
    }
    rig.valid();
}

/// The step is typed into a free field, and the page is drawn before the step is refused.
#[test]
fn an_impossible_step_does_not_stop_the_sensor_page() {
    for step in [1_000_001, u32::MAX, 0, 1, 1000, 1001] {
        let mut rig = Rig::new();
        rig.click("5");
        rig.click("켬");
        rig.case.step_us = step;
        rig.detailed = true;
        rig.frame(vec![]);
        rig.click("4");
        for us in [0., 1., 20_000., 2e6] {
            for low in [0, 1] {
                let time = align(us, step, low);
                let span = low..=MAX_TIME_US;
                assert!(span.contains(&time), "{us} {step} {low}: {time}");
                assert!(time.is_multiple_of(step.clamp(1, 1000)));
            }
        }
    }
}
