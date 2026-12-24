use vms_lab::world::*;
use vms_runner::full::Case;
use vms_vehicle::{Environment, Params, State, idx, ports::Commands};

const STEP: u32 = 1_000;

fn still(speed: f64) -> State {
    let mut s = [0.; 36];
    s[idx::VX] = speed;
    s
}
fn sensor(kind: SensorKind) -> Sensor {
    let car = Outline::of(&Params::default());
    let mut s = Sensor::new("s", kind, [car.front_m, 0., 0.5], 0.);
    s.noise = Noise::default();
    s.period_us = 10_000;
    s.delay_us = 0;
    s
}
fn world(sensors: Vec<Sensor>, traffic: Vec<Traffic>) -> World {
    World {
        seed: 1,
        sensors,
        traffic,
        acc: None,
    }
}
fn first(world: &World, state: &State) -> Frame {
    let mut rig = Rig::new(world, &Params::default(), STEP).unwrap();
    rig.step(0, state).unwrap().clone()
}
fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} != {b}");
}
fn parked(id: &str, x_m: f64, y_m: f64) -> Traffic {
    let at = |time_s| Waypoint {
        time_s,
        x_m,
        y_m,
        z_m: 0.,
        yaw_rad: 0.,
        velocity_mps: None,
    };
    let mut t = Traffic::leading(id, 10., 0.);
    t.motion = Motion::Trajectory {
        points: vec![at(0.), at(100.)],
    };
    t
}

#[test]
fn measures_the_nearest_face_and_the_true_relation() {
    let w = world(
        vec![sensor(SensorKind::Radar)],
        vec![Traffic::leading("lead", 30., 36.)],
    );
    let f = first(&w, &still(20.));
    let t = f.targets[0].unwrap();
    near(t.gap_m, 30., 1e-9);
    near(t.relative_speed_mps, -10., 1e-9);
    near(t.ttc_s.unwrap(), 3., 1e-9);
    assert!(t.in_path && t.ahead && !t.overlap && t.detected_by == 1);
    let m = f.sensors[0].detections[0].measurement;
    near(m.range_m, 30., 1e-9);
    near(m.azimuth_rad.unwrap(), 0., 1e-9);
    near(m.range_rate_mps.unwrap(), -10., 1e-9);
    assert_eq!(m.elevation_rad, None);
}

#[test]
fn turned_car_keeps_signs() {
    // Heading along global +y with an object ahead and to the left (global -x).
    let mut state = still(5.);
    state[idx::YAW] = std::f64::consts::FRAC_PI_2;
    let w = world(vec![sensor(SensorKind::Lidar)], vec![parked("p", -6., 20.)]);
    let f = first(&w, &state);
    let t = f.targets[0].unwrap();
    near(t.lateral_m, 6., 1e-9);
    near(t.relative_speed_mps, -5., 1e-9);
    assert!(t.ahead && !t.in_path && t.ttc_s.is_none());
    let m = f.sensors[0].detections[0].measurement;
    assert!(m.azimuth_rad.unwrap() > 0.);
}

#[test]
fn pitch_and_roll_follow_the_vehicle_signs() {
    // Nose down moves a fixed object up in the view.
    let w = world(
        vec![sensor(SensorKind::Lidar)],
        vec![Traffic::leading("lead", 20., 0.)],
    );
    let flat = first(&w, &still(0.)).sensors[0].detections[0].measurement;
    let mut state = still(0.);
    state[idx::PITCH] = 0.1;
    let down = first(&w, &state).sensors[0].detections[0].measurement;
    assert!(down.elevation_rad.unwrap() > flat.elevation_rad.unwrap() + 0.05);
    // Left side up lifts a sensor on the left; the object is then lower.
    let mut left = sensor(SensorKind::Lidar);
    left.position_m = [2., 0.9, 1.6];
    let w = world(vec![left], vec![Traffic::leading("lead", 5., 0.)]);
    let flat = first(&w, &still(0.)).sensors[0].detections[0].measurement;
    let mut state = still(0.);
    state[idx::ROLL] = 0.1;
    let up = first(&w, &state).sensors[0].detections[0].measurement;
    assert!(up.range_m > flat.range_m);
}

#[test]
fn view_range_and_direction_limit_detection() {
    let seen = |edit: &dyn Fn(&mut Sensor), traffic: Traffic| {
        let mut s = sensor(SensorKind::Radar);
        edit(&mut s);
        !first(&world(vec![s], vec![traffic]), &still(0.)).sensors[0]
            .detections
            .is_empty()
    };
    let lead = || Traffic::leading("t", 30., 0.);
    assert!(seen(&|_| (), lead()));
    assert!(!seen(&|s| s.range_m = 29.9, lead()));
    assert!(seen(&|s| s.range_m = 30.1, lead()));
    assert!(!seen(&|s| s.yaw_deg = 180., lead()));
    assert!(!seen(&|s| s.pitch_deg = 30., lead()));
    // A beam narrower than the test grid still finds a wall in front of it.
    assert!(seen(
        &|s| {
            s.horizontal_fov_deg = 0.2;
            s.vertical_fov_deg = 0.2;
            s.yaw_deg = 0.7;
        },
        lead()
    ));
    assert!(!seen(
        &|s| s.horizontal_fov_deg = 10.,
        parked("t", 20., 10.)
    ));
    assert!(seen(&|s| s.horizontal_fov_deg = 90., parked("t", 20., 10.)));
}

#[test]
fn nearer_vehicle_hides_the_one_behind_it() {
    let near_car = Traffic::leading("near", 10., 0.);
    let far = Traffic::leading("far", 30., 0.);
    let side = parked("side", 40., 8.);
    let w = world(vec![sensor(SensorKind::Radar)], vec![far, near_car, side]);
    let f = first(&w, &still(0.));
    let ids: Vec<_> = f.sensors[0].detections.iter().map(|d| d.target).collect();
    assert_eq!(ids, [1, 2]);
    assert_eq!(f.targets[0].unwrap().detected_by, 0);
}

#[test]
fn kinds_leave_unmeasured_quantities_empty() {
    for (kind, has) in [
        (SensorKind::Radar, [true, false, true]),
        (SensorKind::Camera, [true, true, false]),
        (SensorKind::Lidar, [true, true, false]),
        (SensorKind::Ultrasonic, [false, false, false]),
    ] {
        let w = world(vec![sensor(kind)], vec![Traffic::leading("t", 3., 0.)]);
        let m = first(&w, &still(0.)).sensors[0].detections[0].measurement;
        assert_eq!(
            [
                m.azimuth_rad.is_some(),
                m.elevation_rad.is_some(),
                m.range_rate_mps.is_some()
            ],
            has
        );
    }
}

#[test]
fn period_and_delay_are_exact_and_measure_the_past() {
    let mut s = sensor(SensorKind::Radar);
    s.period_us = 20_000;
    s.delay_us = 50_000;
    let w = world(vec![s], vec![Traffic::leading("t", 50., 36.)]);
    let mut rig = Rig::new(&w, &Params::default(), STEP).unwrap();
    for tick in 0..200_u64 {
        let time = tick * 1_000;
        let f = rig.step(time, &still(0.)).unwrap();
        let out = &f.sensors[0];
        assert_eq!(out.fresh, time >= 50_000 && (time - 50_000) % 20_000 == 0);
        if time < 50_000 {
            assert!(out.captured_us.is_none() && out.detections.is_empty());
            assert_eq!(f.targets[0].unwrap().detected_by, 0);
        } else {
            let captured = (time - 50_000) / 20_000 * 20_000;
            assert_eq!(out.captured_us, Some(captured));
            let range = out.detections[0].measurement.range_m;
            near(range, 50. + 10. * captured as f64 * 1e-6, 1e-9);
        }
    }
    assert!(rig.step(500_000, &still(0.)).is_err());
}

#[test]
fn noise_repeats_ignores_order_and_has_the_requested_size() {
    let mut a = sensor(SensorKind::Radar);
    a.noise.range_m = 0.5;
    a.noise.miss_probability = 0.2;
    a.period_us = 1_000;
    let mut b = a.clone();
    b.id = "other".into();
    let traffic = vec![parked("x", 40., 0.), parked("y", 40., 9.)];
    let run = |w: &World, sensor: usize, target: usize| -> Vec<Option<f64>> {
        let mut rig = Rig::new(w, &Params::default(), STEP).unwrap();
        (0..20_000_u64)
            .map(|k| {
                let f = rig.step(k * 1_000, &still(0.)).unwrap();
                let found = f.sensors[sensor].detections.iter();
                found
                    .clone()
                    .find(|d| d.target == target)
                    .map(|d| d.measurement.range_m)
            })
            .collect()
    };
    let w = world(vec![a.clone(), b.clone()], traffic.clone());
    let base = run(&w, 0, 0);
    assert_eq!(base, run(&w, 0, 0));
    let swapped = world(vec![b, a], traffic.into_iter().rev().collect());
    assert_eq!(base, run(&swapped, 1, 1));
    assert_ne!(base, run(&w, 1, 0));
    let mut reseeded = w.clone();
    reseeded.seed = 2;
    assert_ne!(base, run(&reseeded, 0, 0));

    let hits: Vec<f64> = base.iter().flatten().copied().collect();
    near(hits.len() as f64 / base.len() as f64, 0.8, 0.02);
    let mean = hits.iter().sum::<f64>() / hits.len() as f64;
    let sd = (hits.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / hits.len() as f64).sqrt();
    let car = Outline::of(&Params::default());
    near(mean, 40. - 0.5 * 4.75 - car.front_m, 0.02);
    near(sd, 0.5, 0.02);
}

#[test]
fn traffic_velocity_is_the_derivative_of_its_position() {
    let car = Outline::of(&Params::default());
    let mut both = Traffic::cut_in("c", 20., 3.5, 72., 1., 3.);
    if let Motion::Drive { brake, .. } = &mut both.motion {
        *brake = Some(Brake {
            start_s: 2.,
            decel_mps2: 3.,
            final_speed_kmh: 18.,
        });
    }
    let mut recorded = parked("r", 0., 0.);
    recorded.motion = Motion::Trajectory {
        points: (0..=40)
            .map(|k| {
                let t = 0.25 * f64::from(k);
                Waypoint {
                    time_s: t,
                    x_m: 10. * t,
                    y_m: (0.5 * t).sin(),
                    z_m: 0.1 * t,
                    yaw_rad: 0.,
                    velocity_mps: (k % 2 == 0).then(|| [10., 0.5 * (0.5 * t).cos()]),
                }
            })
            .collect(),
    };
    for vehicle in [both, recorded] {
        world(vec![], vec![vehicle.clone()]).validate(STEP).unwrap();
        for k in 1..990 {
            let (t, h) = (0.01 * f64::from(k) + 0.0033, 1e-5);
            let [a, m, b] = [t - h, t, t + h].map(|t| vehicle.pose(t, &car).unwrap());
            near((b.x_m - a.x_m) / (2. * h), m.vx_mps, 1e-3);
            near((b.y_m - a.y_m) / (2. * h), m.vy_mps, 1e-3);
        }
    }
}

/// Whole speeds for which speed - 5 * (speed / 5) is just below zero.
#[test]
fn a_vehicle_that_braked_to_rest_keeps_its_heading() {
    let car = Outline::of(&Params::default());
    for speed_kmh in [39., 78., 147., 156., 165.] {
        let brake = Brake {
            start_s: 1.,
            decel_mps2: 5.,
            final_speed_kmh: 0.,
        };
        let mut lead = Traffic::braking("lead", 40., speed_kmh, brake);
        let pose = lead.pose(60., &car).unwrap();
        assert_eq!((pose.vx_mps, pose.yaw_rad), (0., 0.), "{speed_kmh} km/h");
        // A lane change without a sideways movement needs no speed.
        if let Motion::Drive { lane_change, .. } = &mut lead.motion {
            *lane_change = Some(LaneChange {
                start_s: 50.,
                duration_s: 3.,
                lateral_m: 0.,
            });
        }
        world(vec![], vec![lead]).validate(STEP).unwrap();
    }
}

#[test]
fn recorded_vehicle_appears_and_turns_the_short_way() {
    let mut t = parked("42", 0., 0.);
    let Motion::Trajectory { points } = &mut t.motion else {
        unreachable!()
    };
    (points[0].time_s, points[1].time_s) = (1., 2.);
    (points[0].yaw_rad, points[1].yaw_rad) = (3.1, -3.1);
    let car = Outline::of(&Params::default());
    assert!(t.pose(0.99, &car).is_none() && t.pose(2.01, &car).is_none());
    near(
        t.pose(1.5, &car).unwrap().yaw_rad,
        std::f64::consts::PI,
        1e-9,
    );
    assert!(t.pose(1., &car).is_some() && t.pose(2., &car).is_some());
    let f = first(&world(vec![sensor(SensorKind::Radar)], vec![t]), &still(0.));
    assert!(f.targets[0].is_none() && f.sensors[0].detections.is_empty());
}

/// Files hold times in seconds, the simulation counts microseconds. Their
/// products and quotients can differ in the last digit.
#[test]
fn recorded_vehicle_appears_at_its_first_time() {
    let car = Outline::of(&Params::default());
    let mut t = parked("42", 0., 0.);
    for tick in 0..40_000 {
        let first = f64::from(tick * STEP) / 1e6;
        let Motion::Trajectory { points } = &mut t.motion else {
            unreachable!()
        };
        (points[0].time_s, points[1].time_s) = (first, first + 1.);
        let time_s = f64::from(tick * STEP) * 1e-6;
        let pose = t.pose(time_s, &car).expect("present at its first time");
        assert_eq!(pose.x_m, 0., "{first} s");
        assert!(t.pose(time_s - 1e-6, &car).is_none(), "{first} s");
    }
}

#[test]
fn overlap_uses_turned_outlines() {
    let hit = |x: f64, y: f64, yaw: f64| {
        let mut t = parked("t", x, y);
        if let Motion::Trajectory { points } = &mut t.motion {
            points.iter_mut().for_each(|p| p.yaw_rad = yaw);
        }
        first(&world(vec![], vec![t]), &still(0.)).targets[0]
            .unwrap()
            .overlap
    };
    assert!(hit(4., 0., 0.));
    assert!(!hit(6., 0., 0.));
    assert!(!hit(0., 2., 0.));
    assert!(hit(0., 1.5, 0.));
    // The axis-aligned extents meet at the corner, but the outlines do not.
    assert!(!hit(3.9, 2.6, -std::f64::consts::FRAC_PI_4));
    // 0.18 m between the corner and the turned side, then 0.24 m inside.
    assert!(!hit(3.0, 1.6, -std::f64::consts::FRAC_PI_4));
    assert!(hit(2.6, 1.4, -std::f64::consts::FRAC_PI_4));
}

#[test]
fn default_placement_is_a_stable_prefix() {
    let p = Params::default();
    let all = default_sensors(12, &p);
    assert_eq!(all.len(), 12);
    for n in 0..=12 {
        let s = default_sensors(n, &p);
        assert_eq!(s, all[..n]);
        world(s, vec![]).validate(STEP).unwrap();
    }
    assert_eq!(default_sensors(99, &p).len(), 12);
}

#[test]
fn json_round_trips_and_rejects_unknown_or_bad_values() {
    let w = Example::CutIn.world(&Params::default(), 72., 12, true);
    let text = serde_json::to_string(&w).unwrap();
    assert_eq!(serde_json::from_str::<World>(&text).unwrap(), w);
    assert_eq!(
        serde_json::from_str::<World>("{}").unwrap(),
        World::default()
    );
    for bad in [
        r#"{"sensor":[]}"#,
        r#"{"traffic":[{"id":"a","size_m":[4,2,1],"motion":{"kind":"drive","gap_m":1,"lateral_m":0,"speed_kmh":1,"x":1}}]}"#,
    ] {
        assert!(serde_json::from_str::<World>(bad).is_err(), "{bad}");
    }
    let rejects = |path: &str, edit: &dyn Fn(&mut World)| {
        let mut w = w.clone();
        edit(&mut w);
        let e = w.validate(STEP).unwrap_err();
        assert!(e.starts_with(path), "{e}");
    };
    rejects("sensors/0/range_m", &|w| w.sensors[0].range_m = f64::NAN);
    rejects("sensors/0/period_us", &|w| w.sensors[0].period_us = 1_500);
    rejects("sensors/0/period_us", &|w| w.sensors[0].period_us = 0);
    rejects("sensors/1/id", &|w| {
        w.sensors[1].id = w.sensors[0].id.clone()
    });
    rejects("sensors:", &|w| w.sensors.push(w.sensors[0].clone()));
    rejects("traffic/1/id", &|w| w.traffic.push(w.traffic[0].clone()));
    rejects("acc/sensor", &|w| w.sensors.clear());
    rejects("acc/timeout_us", &|w| {
        w.acc.as_mut().unwrap().timeout_us = 50_000
    });
    rejects("traffic/0/motion/lane_change", &|w| {
        w.traffic[0] = Traffic::cut_in("c", 10., 3.5, 5., 1., 1.)
    });
    rejects("traffic/0/motion/points/1/velocity_mps", &|w| {
        w.traffic[0] = parked("p", 0., 0.);
        if let Motion::Trajectory { points } = &mut w.traffic[0].motion {
            points
                .iter_mut()
                .for_each(|p| p.velocity_mps = Some([5., 0.]));
        }
    });
}

#[test]
fn without_acc_commands_pass_through() {
    let w = Example::Following.world(&Params::default(), 50., 3, false);
    let mut rig = Rig::new(&w, &Params::default(), STEP).unwrap();
    rig.step(0, &still(10.)).unwrap();
    let base = Commands {
        steer_rad: [0.1, 0.1, 0., 0.],
        drive_nm: [100.; 4],
        brake_nm: [5.; 4],
    };
    assert_eq!(rig.commands(base, &still(10.)), base);
    assert!(!rig.controls_speed());
}

struct Run {
    min_gap: f64,
    overlap: bool,
    end_speed: f64,
    end: TargetState,
    lowest_accel: f64,
}

/// Closed loop with the 14-DOF model, as an integration loop would run it.
fn drive(world: &World, case: &Case, seconds: f64) -> Run {
    let (p, u) = (&case.params, &case.input);
    let dt = f64::from(case.step_us) * 1e-6;
    let mut rig = Rig::new(world, p, case.step_us).unwrap();
    let mut state = vms_vehicle::initial(p, u);
    let (mut min_gap, mut overlap, mut lowest_accel) = (f64::INFINITY, false, 0.0_f64);
    for tick in 0..=(seconds / dt).round() as u64 {
        let time = tick as f64 * dt;
        let frame = rig.step(tick * u64::from(case.step_us), &state).unwrap();
        let t = frame.targets[0].unwrap();
        if t.in_path {
            min_gap = min_gap.min(t.gap_m);
        }
        overlap |= t.overlap;
        if let Some(a) = frame.acc {
            lowest_accel = lowest_accel.min(a.accel_mps2);
        }
        let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
        let base = u.controls.commands_at(time, p, spin);
        let env = Environment {
            commands: Some(rig.commands(base, &state)),
            ..case.environment()
        };
        env.validate(p, u, case.step_us, vms_vehicle::Method::Ros2w)
            .unwrap();
        vms_vehicle::try_step_with(p, u, time, dt, &mut state, env).unwrap();
    }
    Run {
        min_gap,
        overlap,
        end_speed: state[idx::VX],
        end: rig.frame().targets[0].unwrap(),
        lowest_accel,
    }
}

fn flat(speed_kmh: f64, params: Params) -> Case {
    let mut case = Case {
        params,
        ..Default::default()
    };
    case.input.speed_kmh = speed_kmh;
    case.input.road.height_m = 0.;
    case
}

fn garage(kind: vms_vehicle::VehicleKind) -> Params {
    let mut p = vms_vehicle::catalog::Design::standard(kind).params();
    p.aero = Some(kind.aero());
    p
}

fn examples_are_safe(params: Params) {
    for speed in [30., 60., 100.] {
        let case = flat(speed, params);
        for example in Example::ALL {
            let w = example.world(&params, speed, 1, true);
            let r = drive(&w, &case, example.duration_s());
            println!(
                "{:?} {example:?} {speed}: min gap {:.2}, end gap {:.2}, end speed {:.2}, accel {:.2}",
                params.vehicle_kind(),
                r.min_gap,
                r.end.gap_m,
                r.end_speed,
                r.lowest_accel
            );
            assert!(!r.overlap && r.min_gap > 1., "{example:?} {speed}");
            match example {
                Example::HardBraking => assert!(r.end_speed.abs() < 0.2),
                _ => assert!(r.end.relative_speed_mps.abs() < 0.8),
            }
        }
    }
}

// Separate tests, so the runner spreads them over threads.
#[test]
fn examples_are_safe_for_the_original_sedan() {
    examples_are_safe(Params::default());
}
#[test]
fn examples_are_safe_for_a_sport_car() {
    examples_are_safe(garage(vms_vehicle::VehicleKind::Sport));
}
#[test]
fn examples_are_safe_for_a_coupe() {
    examples_are_safe(garage(vms_vehicle::VehicleKind::Coupe));
}
#[test]
fn examples_are_safe_for_a_pickup() {
    examples_are_safe(garage(vms_vehicle::VehicleKind::Pickup));
}

#[test]
fn hard_braking_without_acc_reaches_the_lead() {
    let case = flat(60., Params::default());
    let w = Example::HardBraking.world(&case.params, 60., 1, false);
    let r = drive(&w, &case, 12.);
    assert!(r.overlap);
}

#[test]
fn acc_follows_with_every_kind_of_front_sensor() {
    let case = flat(60., Params::default());
    let car = Outline::of(&case.params);
    for kind in [SensorKind::Radar, SensorKind::Camera, SensorKind::Lidar] {
        let mut w = Example::HardBraking.world(&case.params, 60., 1, true);
        w.sensors = vec![Sensor::new("eye", kind, [car.front_m, 0., 0.6], 0.)];
        w.acc.as_mut().unwrap().sensor = "eye".into();
        let r = drive(&w, &case, 20.);
        println!("{kind:?}: min gap {:.2}", r.min_gap);
        assert!(!r.overlap, "{kind:?}");
    }
}

#[test]
fn acc_sees_only_delivered_measurements() {
    // Same deliveries up to the change, so the outputs must agree until the
    // first capture after it has arrived.
    let p = Params::default();
    let calm = Example::Following.world(&p, 60., 1, true);
    let mut braking = calm.clone();
    let Motion::Drive { brake, .. } = &mut braking.traffic[0].motion else {
        unreachable!()
    };
    *brake = Some(Brake {
        start_s: 1.,
        decel_mps2: 8.,
        final_speed_kmh: 0.,
    });
    let (mut a, mut b) = [&calm, &braking]
        .map(|w| Rig::new(w, &p, STEP).unwrap())
        .into();
    let state = still(60. / 3.6);
    let mut differs = None;
    for tick in 0..2_000_u64 {
        let x = a.step(tick * 1_000, &state).unwrap().acc;
        let y = b.step(tick * 1_000, &state).unwrap().acc;
        if x != y && differs.is_none() {
            differs = Some(tick);
        }
    }
    // Capture at 1.05 s, delivery at 1.11 s, next 20 ms control tick at 1.12 s.
    assert_eq!(differs, Some(1_120));
}

#[test]
fn acc_drops_a_lost_object_after_the_timeout() {
    let p = Params::default();
    let mut w = Example::Following.world(&p, 60., 1, true);
    let mut lead = parked("lead", 40., 0.);
    if let Motion::Trajectory { points } = &mut lead.motion {
        points[1].time_s = 1.;
    }
    w.traffic = vec![lead];
    let mut rig = Rig::new(&w, &p, STEP).unwrap();
    let mut last = 0;
    for tick in 0..3_000_u64 {
        let f = rig.step(tick * 1_000, &still(16.)).unwrap();
        if f.acc.unwrap().gap_m.is_some() {
            last = tick;
        }
    }
    // Last capture at 1.0 s plus 0.4 s.
    assert!((1_400..1_420).contains(&last), "{last}");
}

#[test]
#[ignore = "timing report, run alone"]
fn report_worst_case_cost() {
    let p = Params::default();
    let mut w = world(default_sensors(12, &p), vec![]);
    for k in 0..16 {
        let lane = f64::from(k % 4) * 3.5 - 5.25;
        w.traffic
            .push(parked(&format!("t{k}"), 12. * f64::from(k / 4 + 1), lane));
    }
    let mut rig = Rig::new(&w, &p, STEP).unwrap();
    let state = still(0.);
    let (mut worst, start) = (0.0_f64, std::time::Instant::now());
    for tick in 0..10_000_u64 {
        let one = std::time::Instant::now();
        rig.step(tick * 1_000, &state).unwrap();
        worst = worst.max(one.elapsed().as_secs_f64());
    }
    let mean = start.elapsed().as_secs_f64() / 10_000.;
    println!(
        "mean {:.2} us, worst {:.0} us per tick",
        mean * 1e6,
        worst * 1e6
    );
}
