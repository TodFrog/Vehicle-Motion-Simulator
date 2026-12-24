use super::*;
use crate::testkit::{self, pointer};
use crate::work::Setup;
use eframe::egui;
use vms_lab::{
    experiment::{Driver, Ecu, Lab, Pedals},
    world::{Example, Traffic, World},
};
use vms_runner::full::Case;
use vms_vehicle::{VehicleKind, catalog::Design};

fn run(lab: Lab, speed: f64, seconds: u32) -> Run {
    let design = Design::standard(VehicleKind::Sedan);
    let mut case = Case {
        duration_us: seconds * 1_000_000,
        params: design.params(),
        ..Case::default()
    };
    case.input.speed_kmh = speed;
    case.input.road.height_m = 0.;
    let setup = Setup {
        lab,
        vehicle_label: None,
    };
    Run::preview_with(case, Arc::new(setup)).unwrap()
}
fn params() -> vms_vehicle::Params {
    Design::standard(VehicleKind::Sedan).params()
}
fn braking(acc: bool, sensors: usize) -> Lab {
    Lab {
        world: Example::HardBraking.world(&params(), 60., sensors, acc),
        ecu: Some(Ecu::default()),
        driver: None,
        ..Default::default()
    }
}

struct Rig {
    window: testkit::Window,
    size: Vec2,
    tick: usize,
    sensor: Option<usize>,
    texts: Vec<(String, Rect, Rect)>,
}
impl Rig {
    fn new(size: Vec2) -> Self {
        let mut window = testkit::Window::new(size + vec2(40., 60.));
        window.step = 0.05;
        Self {
            window,
            size,
            tick: 0,
            sensor: None,
            texts: Vec::new(),
        }
    }
    fn frame(&mut self, run: &Run, events: Vec<Event>) -> Option<usize> {
        self.window.size = self.size + vec2(40., 60.);
        let area = Rect::from_min_size(pos2(20., 30.), self.size);
        let mut jump = None;
        let out = self.window.frame(events, |ctx| {
            CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    jump = show(ui, area, run, self.tick, self.sensor);
                });
        });
        self.texts = testkit::texts(&out)
            .map(|(text, r, clip)| (text.to_owned(), r, clip))
            .collect();
        jump
    }
    fn sees(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, ..)| t.contains(text))
    }
    fn click(&mut self, run: &Run, pos: Pos2) -> Option<usize> {
        self.window.wait(1.);
        self.frame(run, vec![Event::PointerMoved(pos)]);
        let a = self.frame(run, vec![pointer(pos, true)]);
        let b = self.frame(run, vec![pointer(pos, false)]);
        a.or(b)
    }
    fn click_text(&mut self, run: &Run, text: &str) -> Option<usize> {
        self.frame(run, vec![]);
        let found = self.texts.iter().find(|(t, ..)| t == text);
        let pos = found.unwrap_or_else(|| panic!("no {text:?}")).1.center();
        self.click(run, pos)
    }
}
const LARGE: Vec2 = vec2(1350., 620.);

#[test]
fn an_ordinary_run_explains_how_to_get_results() {
    let mut rig = Rig::new(vec2(540., 178.));
    for run in [
        Run::preview(Case::default()).unwrap(),
        Run::preview_with(
            Case::default(),
            Arc::new(Setup {
                vehicle_label: Some("세단".into()),
                ..Setup::default()
            }),
        )
        .unwrap(),
    ] {
        assert_eq!(rig.frame(&run, vec![]), None);
        assert!(rig.sees("쓰지 않은 시험입니다") && rig.sees("ECU"));
        assert_eq!(rig.click(&run, pos2(100., 100.)), None);
    }
}

#[test]
fn route_without_targets_jumps_to_the_observed_offset_and_applied_steering() {
    let mut map = vms_lab::map::Map::sample();
    map.obstacles.clear();
    let lab = Lab {
        follow_route: Some(vms_lab::map::Route {
            road_id: "main".into(),
            reverse: false,
        }),
        map: Some(map),
        ..Lab::default()
    };
    let run = run(lab, 36., 16);
    let trace = run.experiment.as_ref().unwrap();
    let mut rig = Rig::new(LARGE);
    let maxi = trace.stats.max_abs_offset_m.unwrap();
    assert!(maxi > 0.01);
    let tick = rig.click_text(&run, "최대 중심선 편차").unwrap();
    assert_eq!(trace.frames[tick].tracking.unwrap().offset_m.abs(), maxi);
    let tick = rig.click_text(&run, "최대 조향각").unwrap();
    let angle = trace.frames[tick].commands.steer_rad[0].abs();
    assert!(
        angle > 0.
            && trace
                .frames
                .iter()
                .all(|f| f.commands.steer_rad[0].abs() <= angle)
    );
    assert!(!rig.sees("주변 차량 없음"));
    assert!(rig.sees("중심선 편차 [m]") && rig.sees("앞바퀴 조향각"));
    assert!(rig.sees("첫 도로 이탈") && rig.sees("도로 끝 통과"));
}

#[test]
fn numbers_equal_the_record_and_tiles_jump_to_their_tick() {
    let run = run(braking(true, 3), 60., 12);
    let trace = run.experiment.as_ref().unwrap();
    let mut rig = Rig::new(LARGE);
    let gap = trace.stats.min_gap_m.unwrap();
    let tick = rig
        .click_text(&run, &format!("{gap:.2} m"))
        .expect("moment of the least gap");
    assert_eq!(trace.frames[tick].targets[0].unwrap().gap_m, gap);
    let ttc = trace.stats.min_ttc_s.unwrap();
    let tick = rig.click_text(&run, &format!("{ttc:.2}초")).unwrap();
    assert_eq!(trace.frames[tick].targets[0].unwrap().ttc_s, Some(ttc));

    rig.tick = 5_000;
    // Text outside the scroll area is not painted.
    rig.size.y = 1000.;
    rig.frame(&run, vec![]);
    let f = &trace.frames[5_000];
    let t = f.targets[0].unwrap();
    let acc = f.acc.unwrap();
    let range = f.sensors[0].detections[0].measurement.range_m;
    for text in [
        format!("{:.2} m", t.gap_m),
        format!("{:+.1} km/h", -t.relative_speed_mps * 3.6),
        format!("{range:.2} m"),
        format!("{:.2} m", acc.gap_m.unwrap()),
        format!("{:+.2} m/s²", acc.accel_mps2),
        format!("{}회", trace.stats.computations),
        format!("{}회", trace.stats.deliveries),
    ] {
        assert!(rig.sees(&text), "{text}");
    }
    assert!(rig.sees("기준이 다릅니다") && rig.sees("보장하지 않습니다"));
    // Different reference points never share an axis.
    let key = Key {
        trace: Arc::downgrade(trace),
        chosen: None,
        sensor: Some(0),
        width: 400,
    };
    let data = Data::build(key, &run, trace, trace.frames.len());
    let lane = |title| data.lanes.iter().find(|l| l.title == title).unwrap();
    assert_eq!(lane("범퍼 간격").lines.len(), 2);
    assert_eq!(lane("센서 측정 거리").lines.len(), 1);
}

#[test]
fn a_chart_click_returns_the_tick_and_the_ends_are_reachable() {
    let run = run(braking(true, 1), 60., 5);
    let mut rig = Rig::new(LARGE);
    rig.frame(&run, vec![]);
    let y = 30. + 7. + 40. + 7. + 45.;
    let inner = LARGE.x - 20.;
    let left = 20. + 10. + 44.;
    let right = 20. + 10. + inner - 330. - 10. - 14.;
    for (x, want) in [
        (left + 0.5, 0),
        (0.5 * (left + right), 2500),
        (right - 0.5, 5000),
    ] {
        let got = rig.click(&run, pos2(x, y));
        let got = got.unwrap_or_else(|| panic!("no tick at {x}"));
        assert!(got.abs_diff(want) <= 6, "{got} {want}");
    }
    assert_eq!(rig.click(&run, pos2(left - 20., y)), None);
}

#[test]
fn missing_parts_are_named_and_never_shown_as_zero() {
    let mut rig = Rig::new(LARGE);
    let only_ecu = Lab {
        ecu: Some(Ecu {
            delay_us: 40_000,
            ..Ecu::default()
        }),
        ..Lab::default()
    };
    let r = run(only_ecu, 40., 1);
    rig.frame(&r, vec![]);
    for text in [
        "주변 차량 없음",
        "센서 없음",
        "간격과 접근 속도가 없습니다",
        "측정값이 없습니다",
        "ACC를 쓰지 않았습니다",
        "첫 명령이 아직 도착하지 않았습니다",
        "마감 시간을 넘었습니다",
    ] {
        assert!(rig.sees(text), "{text}");
    }
    assert!(!rig.sees("0.00 m"));

    // The first radar result needs its delay.
    let r = run(braking(false, 1), 60., 1);
    rig.frame(&r, vec![]);
    assert!(rig.sees("첫 측정 결과가 아직"));
    let only_car = Lab {
        world: World {
            traffic: vec![Traffic::leading("lead", -30., 60.)],
            ..World::default()
        },
        ..Lab::default()
    };
    let r = run(only_car, 60., 1);
    rig.frame(&r, vec![]);
    assert!(rig.sees("경로에 앞차 없음") && rig.sees("뒤") && rig.sees("ECU를 쓰지 않아"));
}

#[test]
fn an_overlap_is_marked_and_can_be_found() {
    let mut lab = braking(false, 0);
    lab.ecu = None;
    let run = run(lab, 60., 12);
    let trace = run.experiment.as_ref().unwrap();
    assert!(trace.stats.overlap_ticks > 0);
    let mut rig = Rig::new(LARGE);
    let seconds = f64::from(trace.stats.overlap_ticks) * 1e-3;
    let tick = rig.click_text(&run, &format!("{seconds:.3}초")).unwrap();
    assert!(trace.frames[tick].targets[0].unwrap().overlap);
    assert!(!trace.frames[tick - 1].targets[0].unwrap().overlap);
    rig.tick = tick;
    rig.frame(&run, vec![]);
    assert!(rig.sees("겹침") && rig.sees("실제와 다릅니다"));
}

#[test]
fn a_vehicle_can_be_chosen_and_the_recorded_driver_is_shown() {
    let world = World {
        traffic: (0..6)
            .map(|i| Traffic::leading(&format!("car {i}"), 20. + 10. * f64::from(i), 50.))
            .collect(),
        ..World::default()
    };
    let row = |time_s, steering, throttle| Pedals {
        time_s,
        steering,
        throttle,
        brake: 0.,
    };
    let driver = Driver {
        samples: vec![row(0., 0., 0.2), row(0.5, -0.1, 0.35), row(1., 0., 0.)],
        ..Driver::default()
    };
    let lab = Lab {
        world,
        ecu: None,
        driver: Some(driver),
        ..Default::default()
    };
    let run = run(lab, 50., 1);
    let mut rig = Rig::new(LARGE);
    rig.tick = 700;
    rig.frame(&run, vec![]);
    assert!(rig.sees("car 0") && rig.sees("6대 중 앞의 4대"));
    assert!(rig.sees("10% 오른쪽") && rig.sees("35%") && rig.sees("운전자 입력 [%]"));
    assert_eq!(rig.click_text(&run, "3번"), None);
    rig.frame(&run, vec![]);
    rig.frame(&run, vec![]);
    assert!(rig.sees("car 2") && !rig.sees("car 0"));
}

#[test]
fn the_choice_of_a_vehicle_ends_with_its_run() {
    let queue = || {
        let car = |i: i32| Traffic::leading(&format!("car {i}"), 20. + 10. * f64::from(i), 50.);
        let world = World {
            traffic: (0..4).map(car).collect(),
            ..World::default()
        };
        let lab = Lab {
            world,
            ..Lab::default()
        };
        run(lab, 50., 1)
    };
    let (first, second, mut third) = (queue(), queue(), queue());
    let mut rig = Rig::new(LARGE);
    rig.click_text(&first, "3번");
    rig.frame(&first, vec![]);
    assert!(rig.sees("car 2") && !rig.sees("car 0"));
    // The curves of the first run are given up here.
    rig.frame(&second, vec![]);
    assert!(rig.sees("car 0") && !rig.sees("car 2"));

    // The third run takes the address of the first one if that is free again. Then it is one of
    // the next few.
    let address = Arc::as_ptr(first.experiment.as_ref().unwrap());
    drop(first);
    let trace = Arc::into_inner(third.experiment.take().unwrap()).unwrap();
    let mut places = Vec::new();
    while places.len() < 1000 {
        places.push(Arc::new(ExperimentTrace {
            setup: Arc::clone(&trace.setup),
            frames: Vec::new(),
            stats: Default::default(),
            warnings: Vec::new(),
            timing: Default::default(),
        }));
        if Arc::as_ptr(places.last().unwrap()) == address {
            break;
        }
    }
    let mut place = places.pop().unwrap();
    *Arc::get_mut(&mut place).unwrap() = trace;
    third.experiment = Some(place);
    rig.frame(&third, vec![]);
    assert!(rig.sees("car 0") && !rig.sees("car 2"));
}

#[test]
fn text_stays_inside_at_every_size_and_frames_are_cheap() {
    let mut lab = braking(true, 12);
    lab.world.traffic.push(Traffic::leading("second", 80., 60.));
    // 40,000 steps, the most of any run.
    let run = run(lab, 60., 40);
    for size in [vec2(540., 178.), vec2(760., 300.), LARGE] {
        let mut rig = Rig::new(size);
        rig.sensor = Some(99);
        let start = std::time::Instant::now();
        rig.frame(&run, vec![]);
        let first = start.elapsed();
        let area = Rect::from_min_size(pos2(20., 30.), size);
        for (text, r, clip) in rig.texts.iter().filter(|(t, ..)| !t.is_empty()) {
            assert!(
                !clip.is_positive() || area.expand(1.).contains_rect(*clip),
                "{text:?}"
            );
            let visible = r.intersect(*clip);
            if visible.is_positive() {
                assert!(
                    r.left() >= clip.left() - 0.5
                        && r.right() <= clip.right() + 0.5
                        && r.right() <= area.right(),
                    "{text:?} {r:?} {clip:?}"
                );
            }
        }
        let start = std::time::Instant::now();
        for i in 0..100 {
            rig.tick = i * 397;
            rig.frame(&run, vec![]);
        }
        let each = start.elapsed() / 100;
        println!("{size:?}: first {first:?}, then {each:?}");
        assert!(each.as_millis() < 10);
    }
}

#[test]
fn reduction_keeps_single_ticks_and_breaks_at_missing_values() {
    let value = |k: usize| match k {
        500..600 => None,
        7_777 => Some(9.),
        _ => Some(1.),
    };
    let parts = data::reduce(10_000, 100, value);
    assert_eq!(parts.len(), 2);
    assert_eq!((parts[0][0].0, parts[0].last().unwrap().0), (0, 499));
    assert_eq!((parts[1][0].0, parts[1].last().unwrap().0), (600, 9_999));
    assert!(parts[1].contains(&(7_777, 9.)));
    assert!(parts.iter().all(|p| p.windows(2).all(|w| w[0].0 < w[1].0)));
    assert!(parts.iter().map(Vec::len).sum::<usize>() < 420);
    assert!(data::reduce(10, 5, |_| None).is_empty());
}
