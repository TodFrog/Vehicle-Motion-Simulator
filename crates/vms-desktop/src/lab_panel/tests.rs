use super::*;
use vms_lab::world::Waypoint;

struct Rig {
    ctx: Context,
    panel: Panel,
    case: Case,
    world: World,
    detailed: bool,
    width: f32,
    texts: Vec<(String, Rect)>,
    actions: Vec<Action>,
    time: f64,
}
impl Rig {
    fn new() -> Self {
        let ctx = Context::default();
        install(&ctx);
        let mut case = Case::default();
        case.input.speed_kmh = 60.;
        let mut rig = Self {
            ctx,
            panel: Panel::default(),
            case,
            world: World::default(),
            detailed: false,
            width: 211.,
            texts: Vec::new(),
            actions: Vec::new(),
            time: 0.,
        };
        rig.frame(vec![]);
        rig
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let raw = RawInput {
            screen_rect: Some(rect(0., 0., self.width, 4000.)),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let width = self.width;
        let out = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let shown = ui.scope(|ui| {
                    self.panel
                        .show(ui, &self.case, &mut self.world, self.detailed)
                });
                self.actions.extend(shown.inner);
                let used = shown.response.rect.width();
                assert!(used <= width + 0.5, "{used} > {width}");
            });
        });
        self.texts.clear();
        for clipped in out.shapes {
            if let Shape::Text(t) = clipped.shape {
                let r = t.visual_bounding_rect();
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
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        // Away from every control, and past a double click.
        self.time += 1.;
        self.frame(vec![Event::PointerMoved(pos2(1., 3999.))]);
    }
    fn click(&mut self, text: &str) {
        self.click_at(self.find(text));
    }
    /// Types into the number on the row of a label.
    fn enter(&mut self, name: &str, value: &str) {
        let y = self.find(name).y;
        self.click_at(pos2(self.width - 73., y));
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        self.frame(vec![key(Key::A, Modifiers::COMMAND)]);
        self.frame(vec![Event::Text(value.into())]);
        self.frame(vec![key(Key::Enter, Modifiers::NONE)]);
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
    let edits: [Edit; 6] = [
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
        let advice = issue(&w.validate(1000).unwrap_err());
        assert!(advice.contains(text), "{advice}");
    }
}
