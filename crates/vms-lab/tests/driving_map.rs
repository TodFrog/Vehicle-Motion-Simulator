use vms_lab::{
    experiment::{Ecu, Lab, Warning, simulate},
    map::{Map, Obstacle, ObstacleKind, Road, Route},
    session::Session,
    world::{World, default_sensors},
};
use vms_runner::full::Case;
use vms_vehicle::idx;
fn case() -> Case {
    let mut c = Case {
        params: vms_vehicle::ioniq5(),
        duration_us: 16_000_000,
        ..Default::default()
    };
    c.input.speed_kmh = 36.;
    c.input.road.height_m = 0.;
    c
}
fn junction() -> Lab {
    Lab {
        map: Some(Map::sample()),
        follow_route: Some(Route {
            road_id: "main".into(),
            reverse: false,
        }),
        ..Default::default()
    }
}

fn run_bend(
    speed: f64,
    line: Vec<[f64; 2]>,
    period_us: u32,
    duration_s: u32,
) -> vms_lab::experiment::Outcome {
    let mut c = case();
    c.input.speed_kmh = speed;
    c.duration_us = duration_s * 1_000_000;
    let mut lab = junction();
    let mut r = Road::straight("main".into(), [0., 0.], [10., 0.]);
    r.centerline = line;
    lab.map = Some(Map {
        roads: vec![r],
        ..Default::default()
    });
    if period_us > 0 {
        lab.ecu = Some(Ecu {
            period_us,
            delay_us: 0,
            deadline_us: period_us,
        })
    }
    let out = simulate(&c, &lab, || false).unwrap();
    let peak = out
        .frames
        .iter()
        .map(|f| f.commands.steer_rad[0].to_degrees().abs())
        .fold(0., f64::max);
    let jump = out
        .frames
        .windows(2)
        .map(|w| {
            (w[0].commands.steer_rad[0] - w[1].commands.steer_rad[0])
                .to_degrees()
                .abs()
        })
        .fold(0., f64::max);
    let period = if period_us == 0 { c.step_us } else { period_us };
    assert!(jump <= (60. * f64::from(period) * 1e-6).min(3.) + 1e-10);
    assert!(peak <= 30. + 1e-10);
    assert_eq!(out.frames[0].commands.steer_rad, [0.; 4]);
    for w in out.frames.windows(2) {
        if !w[1].computed {
            assert_eq!(
                w[0].tracking.unwrap().steering_rad,
                w[1].tracking.unwrap().steering_rad
            );
        }
    }
    let state = out.samples.last().unwrap().state;
    eprintln!(
        "v={speed} period={period_us} angle={peak:.6} delta={jump:.6} y={:.4} max_off={:?} outside={:?} end={:?}",
        state[idx::Y],
        out.stats.max_abs_offset_m,
        out.stats.first_road_departure_us,
        out.stats.route_end_us
    );
    out
}

#[test]
fn right_angle_tracking_obeys_the_command_clock() {
    for us in [0, 20_000, 50_000] {
        let out = run_bend(18., vec![[0., 0.], [16., 0.], [16., 14.]], us, 8);
        assert!(out.stats.max_abs_offset_m.unwrap() < 1.3);
        assert!(out.stats.first_road_departure_us.is_none());
        assert!(out.stats.route_end_us.is_some());
    }
}
#[test]
fn excessive_speed_is_reported_not_hidden_by_end_plane_crossing() {
    for (speed, duration) in [(36., 6), (90., 3)] {
        let out = run_bend(
            speed,
            vec![[0., 0.], [16., 0.], [16., 14.]],
            20_000,
            duration,
        );
        assert!(out.stats.first_road_departure_us.unwrap() < out.stats.route_end_us.unwrap());
        assert!(out.stats.max_abs_offset_m.unwrap() > 3.5);
        assert!(out.warnings.contains(&Warning::MissedRoadEnd));
        assert!(out.warnings.contains(&Warning::SteeringLimited));
        if speed > 80. {
            assert!(out.warnings.contains(&Warning::RouteBehind));
            assert!(
                out.frames
                    .iter()
                    .all(|r| r.commands.steer_rad[0].abs() < 2_f64.to_radians())
            );
        }
    }
}
#[test]
fn acute_bend_and_short_end_release_have_no_full_lock_step() {
    let acute = run_bend(18., vec![[0., 0.], [12., 0.], [2., 5.]], 20_000, 7);
    assert!(acute.stats.first_road_departure_us.is_some());
    assert!(acute.stats.route_end_us.is_none());
    let short = run_bend(18., vec![[0., 0.], [12., 0.], [12., 2.]], 20_000, 6);
    let mut after = short
        .frames
        .iter()
        .filter(|f| f.tracking.unwrap().past_end && f.computed)
        .map(|f| f.commands.steer_rad[0].abs());
    let mut last = after.next().unwrap();
    assert!(last > 25_f64.to_radians());
    for value in after {
        assert!(value <= last);
        last = value;
    }
    assert_eq!(last, 0.);
    run_bend(18., vec![[0., 0.], [12., 0.], [12., 2.]], 100_000, 6);
}
#[test]
fn short_straight_segments_passed_in_one_tick_are_not_lost() {
    let mut line = vec![[0., 0.]];
    for i in 1..=100 {
        line.push([f64::from(i) * 0.012, 0.])
    }
    let out = run_bend(90., line, 20_000, 1);
    assert!((47_000..=50_000).contains(&out.stats.route_end_us.unwrap()));
    assert!(out.stats.max_abs_offset_m.unwrap() < 1e-9);
    assert!(
        out.frames
            .iter()
            .all(|f| f.commands.steer_rad[0].abs() < 1e-10)
    );
}
#[test]
fn steering_drives_the_real_car_and_records_its_offset() {
    let c = case();
    let mut lab = junction();
    let out = simulate(&c, &lab, || false).unwrap();
    let end = out.samples.last().unwrap().state;
    let offset = out.stats.max_abs_offset_m.unwrap();
    eprintln!(
        "xy=({:.3},{:.3}) heading={:.3} max cross-track={:.3}",
        end[idx::X],
        end[idx::Y],
        end[idx::YAW],
        offset
    );
    assert!(end[idx::Y] > 20. && end[idx::YAW] > 1.4 && (end[idx::X] - 115.).abs() < 1.);
    assert!(offset < 0.25);
    assert!(out.frames.iter().any(|r| r.commands.steer_rad[0] > 0.03));
    assert!(out.stats.first_road_departure_us.is_none());
    assert_eq!(out.stats.first_obstacle_id.as_deref(), Some("barrier-1"));
    lab.follow_route = None;
    let free = simulate(&c, &lab, || false).unwrap();
    assert!(free.samples.last().unwrap().state[idx::Y].abs() < 1e-8);
    let no_map = simulate(&c, &Lab::default(), || false).unwrap();
    assert!(no_map.stats.first_obstacle_id.is_none());
    for (a, b) in free.samples.iter().zip(&no_map.samples) {
        assert_eq!(a.state, b.state);
    }
}
#[test]
fn obstacle_order_sensing_and_replay_even_outside_four_display_slots() {
    let mut c = case();
    c.duration_us = 2_500_000;
    let mut map = Map::default();
    for i in 0..5 {
        map.obstacles.push(Obstacle::new(
            format!("away-{i}"),
            ObstacleKind::Cone,
            [-50., 3. * i as f64],
        ));
    }
    map.obstacles.push(Obstacle::new(
        "block".into(),
        ObstacleKind::Barrier,
        [16., 0.],
    ));
    let lab = Lab {
        map: Some(map),
        world: World {
            sensors: default_sensors(1, &c.params),
            ..Default::default()
        },
        ..Default::default()
    };
    let session = Session {
        case: c,
        lab,
        vehicle_label: None,
    };
    let restored = Session::decode(&session.encode().unwrap()).unwrap();
    let out = simulate(&restored.case, &restored.lab, || false).unwrap();
    assert_eq!(out.stats.first_obstacle_id.as_deref(), Some("block"));
    assert_eq!(restored.lab.target_name(5), Some("block"));
    assert_eq!(restored.lab.target_name(6), None);
    assert!(
        out.frames
            .iter()
            .any(|r| r.sensors[0].fresh && r.sensors[0].detections.iter().any(|d| d.target == 5))
    );
    assert!(out.frames.iter().all(|r| r.targets.len() == 4));
    let root = tempfile::tempdir().unwrap();
    let dir = vms_lab::session::save_run(root.path(), &restored, &out).unwrap();
    let (s, proof) = Session::load_for_replay(&dir).unwrap();
    proof
        .verify(&simulate(&s.case, &s.lab, || false).unwrap())
        .unwrap();
}
#[test]
fn route_steering_respects_the_ecu_delay_and_ends_without_teleport() {
    let mut c = case();
    c.duration_us = 5_000_000;
    let mut lab = junction();
    let mut road = Road::straight("main".into(), [0., 0.], [16., 0.]);
    road.centerline.push([29., 1.3]);
    lab.map = Some(Map {
        roads: vec![road],
        ..Default::default()
    });
    lab.ecu = Some(Ecu {
        delay_us: 5000,
        ..Default::default()
    });
    let out = simulate(&c, &lab, || false).unwrap();
    let t = out.stats.route_end_us.unwrap();
    assert!((2_800_000..3_500_000).contains(&t));
    for row in &out.frames {
        if let Some(t0) = row.applied_from_us {
            assert!(row.time_us >= t0 + 5000);
            assert_eq!(
                row.commands.steer_rad[0],
                out.frames[(t0 / 1000) as usize]
                    .tracking
                    .unwrap()
                    .steering_rad
            );
        }
    }
    assert!(out.samples.last().unwrap().state[idx::X] > 40.);
    assert_eq!(out.frames.last().unwrap().commands.steer_rad, [0.; 4]);
}
#[test]
fn a_route_starts_at_the_first_point_in_its_direction() {
    let route = |id: &str, reverse| Route {
        road_id: id.into(),
        reverse,
    };
    let sample = Map::sample();
    assert_eq!(sample.roads[1].length_m(), 110.);
    for (reverse, start) in [(false, 0), (true, sample.roads[0].centerline.len() - 1)] {
        let mut by_route = sample.clone();
        by_route.align_route(&route("main", reverse)).unwrap();
        let mut by_point = sample.clone();
        by_point.align_road(0, start, reverse).unwrap();
        assert_eq!(by_route, by_point);
    }
    let mut map = sample.clone();
    let missing = map.align_route(&route("missing", false));
    assert_eq!(missing, Err("unknown road id".into()));
    assert_eq!(map, sample);
}

#[test]
fn inconsistent_routes_are_rejected_and_a_reversed_route_can_be_aligned() {
    let mut lab = junction();
    let c = case();
    lab.map = None;
    assert!(lab.validate(&c).is_err());
    lab.map = Some(Map::sample());
    lab.follow_route.as_mut().unwrap().reverse = true;
    assert!(lab.validate(&c).is_err());
    let map = lab.map.as_mut().unwrap();
    map.align_road(0, map.roads[0].centerline.len() - 1, true)
        .unwrap();
    lab.validate(&c).unwrap();
    lab.map.as_mut().unwrap().roads[0].one_way = true;
    assert!(lab.validate(&c).is_err());
    lab.follow_route.as_mut().unwrap().road_id = "missing".into();
    assert!(lab.validate(&c).is_err());
}
