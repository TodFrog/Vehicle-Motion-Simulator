use vms_lab::layouts::{self, Change, Layout, Spot};
use vms_lab::world::{
    Example, MAX_SENSORS, Outline, Rig, Sensor, SensorKind, World, default_sensors,
};
use vms_vehicle::{Environment, Params, VehicleKind, catalog::Design, idx};

const STEP: u32 = 1000;

fn cars() -> Vec<Params> {
    let mut cars = vec![Params::default()];
    cars.extend(
        [
            VehicleKind::Sedan,
            VehicleKind::Suv,
            VehicleKind::Hatchback,
            VehicleKind::Sport,
            VehicleKind::Minivan,
            VehicleKind::Pickup,
        ]
        .map(|kind| Design::standard(kind).params()),
    );
    cars.push(Design::ioniq5().params());
    cars
}
fn count(world: &World, kind: SensorKind) -> usize {
    world.sensors.iter().filter(|s| s.kind == kind).count()
}

#[test]
fn every_layout_is_valid_on_every_car_and_step() {
    for params in cars() {
        let car = Outline::of(&params);
        for layout in Layout::ALL {
            for step in [250, 700, 1000, 4000] {
                let mut world = World::default();
                layouts::apply(&mut world, &params, step, layout).unwrap();
                world.validate(step).unwrap();
                assert!((1..=MAX_SENSORS).contains(&world.sensors.len()));
                for s in &world.sensors {
                    let [x, y, z] = s.position_m;
                    assert!(
                        x <= car.front_m + 1e-9 && x >= car.rear_m - 1e-9,
                        "{}",
                        s.id
                    );
                    assert!(y.abs() <= 0.5 * car.width_m + 0.1, "{}", s.id);
                    assert!(z > 0.3 && z <= car.height_m + 0.11, "{}", s.id);
                }
                // Both sides of the car are equipped alike.
                for s in world.sensors.iter().filter(|s| s.position_m[1].abs() > 0.1) {
                    assert!(
                        world.sensors.iter().any(|o| o.kind == s.kind
                            && o.position_m
                                == [s.position_m[0], -s.position_m[1], s.position_m[2]]
                            && (o.yaw_deg + s.yaw_deg).rem_euclid(360.) == 0.),
                        "{}",
                        s.id
                    );
                }
            }
        }
    }
}

#[test]
fn reference_layouts_have_the_documented_counts() {
    let world = |layout| {
        let mut world = World::default();
        layouts::apply(&mut world, &Params::default(), STEP, layout).unwrap();
        world
    };
    use SensorKind::{Camera, Lidar, Radar, Ultrasonic};
    for (layout, counts) in [
        (Layout::TeslaModel3, [0, 8, 0, 0]),
        (Layout::TeslaModel3Current, [0, 7, 0, 0]),
        (Layout::TeslaModel3CurrentBumper, [0, 8, 0, 0]),
        (Layout::HyundaiIoniq5Drive, [5, 1, 0, 0]),
        (Layout::HyundaiIoniq5Around, [5, 5, 0, 0]),
        (Layout::HyundaiIoniq5Parking, [0, 0, 0, 12]),
    ] {
        let w = world(layout);
        let found = [Radar, Camera, Lidar, Ultrasonic].map(|k| count(&w, k));
        assert_eq!(found, counts, "{layout:?}");
        let info = layout.info();
        assert!(info.url.starts_with("https://"));
        assert!(!info.confirmed.is_empty() && !info.assumed.is_empty());
    }
    // The option only adds its camera. The earlier model has a third one at
    // the windshield instead.
    let [plain, option, earlier] = [
        Layout::TeslaModel3Current,
        Layout::TeslaModel3CurrentBumper,
        Layout::TeslaModel3,
    ]
    .map(|layout| world(layout).sensors);
    assert_eq!(option[..7], plain);
    assert_eq!(option[7].id, "front-bumper-camera");
    assert!(earlier.iter().any(|s| s.id == "front-narrow-camera"));
    // The general layout must reproduce old experiments.
    let general = Layout::General.sensors(&Params::default());
    assert_eq!(general, default_sensors(12, &Params::default()));
}

#[test]
fn names_can_be_parsed_and_errors_list_them() {
    for layout in Layout::ALL {
        assert_eq!(layout.id().parse(), Ok(layout));
    }
    for spot in Spot::ALL {
        assert_eq!(spot.id().parse(), Ok(spot));
    }
    let error = "model-3".parse::<Layout>().unwrap_err();
    assert!(error.contains("tesla-model-3"), "{error}");
    assert!("nose".parse::<Spot>().unwrap_err().contains("windshield"));
}

#[test]
fn every_kind_fits_every_spot() {
    use SensorKind::{Camera, Lidar, Radar, Ultrasonic};
    for params in cars() {
        for kind in [Radar, Camera, Lidar, Ultrasonic] {
            for spot in Spot::ALL {
                let mut world = World::default();
                let id = layouts::add(&mut world, &params, STEP, kind, spot).unwrap();
                assert!(id.starts_with(spot.id()));
                assert_eq!(world.sensors[0].kind, kind);
            }
        }
    }
}

#[test]
fn an_edit_touches_only_its_sensor() {
    let params = Params::default();
    let mut world = Example::HardBraking.world(&params, 60., 3, true);
    let old = world.clone();
    let add = |w: &mut World| layouts::add(w, &params, STEP, SensorKind::Radar, Spot::LeftMirror);
    let first = add(&mut world).unwrap();
    let second = add(&mut world).unwrap();
    assert_eq!(
        (first.as_str(), second.as_str()),
        ("left-mirror-radar", "left-mirror-radar-2")
    );
    assert_eq!(world.sensors[..3], old.sensors);

    let change = Change {
        x_m: Some(1.25),
        yaw_deg: Some(75.),
        range_m: Some(42.),
        vertical_fov_deg: Some(21.),
        period_us: Some(35_000),
        delay_us: Some(0),
        ..Change::default()
    };
    layouts::edit(&mut world, STEP, &first, &change).unwrap();
    let edited = world.sensors[3].clone();
    assert_eq!(
        (edited.position_m[0], edited.yaw_deg, edited.range_m),
        (1.25, 75., 42.)
    );
    assert_eq!(
        (edited.vertical_fov_deg, edited.period_us, edited.delay_us),
        (21., 35_000, 0)
    );
    // Removing a neighbour keeps the place and the settings.
    layouts::remove(&mut world, "roof-lidar").unwrap();
    layouts::remove(&mut world, &second).unwrap();
    assert_eq!(world.sensors[2], edited);
    // Moving keeps everything but place and direction.
    layouts::place(&mut world, &params, STEP, &first, Spot::Rear).unwrap();
    let moved = &world.sensors[2];
    assert_eq!((moved.yaw_deg, moved.range_m), (180., 42.));
    assert_eq!(
        (world.seed, &world.traffic, &world.acc),
        (old.seed, &old.traffic, &old.acc)
    );

    let camera = Change {
        kind: Some(SensorKind::Camera),
        ..Change::default()
    };
    layouts::edit(&mut world, STEP, &first, &camera).unwrap();
    assert_eq!(world.sensors[2].kind, SensorKind::Camera);
    assert_eq!(world.sensors[2].yaw_deg, 180.);
}

#[test]
fn the_acc_always_keeps_a_usable_sensor() {
    let params = Params::default();
    let mut world = Example::Following.world(&params, 60., 3, true);
    world.acc.as_mut().unwrap().time_gap_s = 2.3;
    let turn = Change {
        yaw_deg: Some(90.),
        ..Change::default()
    };
    let old = world.clone();
    assert!(layouts::remove(&mut world, "front-radar").is_err());
    assert!(layouts::edit(&mut world, STEP, "front-radar", &turn).is_err());
    let short = Change {
        kind: Some(SensorKind::Ultrasonic),
        ..Change::default()
    };
    assert!(layouts::edit(&mut world, STEP, "front-radar", &short).is_err());
    assert!(layouts::place(&mut world, &params, STEP, "front-radar", Spot::Rear).is_err());
    assert!(layouts::apply(&mut world, &params, STEP, Layout::HyundaiIoniq5Parking).is_err());
    assert_eq!(world, old);

    // Cameras only: the ACC moves to the main one with its settings.
    layouts::apply(&mut world, &params, STEP, Layout::TeslaModel3).unwrap();
    let acc = world.acc.clone().unwrap();
    assert_eq!((acc.sensor.as_str(), acc.time_gap_s), ("front-camera", 2.3));
    world.validate(STEP).unwrap();
    layouts::apply(&mut world, &params, STEP, Layout::HyundaiIoniq5Drive).unwrap();
    assert_eq!(world.acc.as_ref().unwrap().sensor, "front-camera");

    // A slow sensor lengthens a short timeout instead of failing.
    world.acc.as_mut().unwrap().timeout_us = 120_000;
    let lidar = Change {
        kind: Some(SensorKind::Lidar),
        ..Change::default()
    };
    layouts::edit(&mut world, STEP, "front-camera", &lidar).unwrap();
    assert_eq!(world.acc.as_ref().unwrap().timeout_us, 150_000);

    world.acc = None;
    layouts::apply(&mut world, &params, STEP, Layout::HyundaiIoniq5Parking).unwrap();
}

#[test]
fn the_acc_prefers_radar_then_lidar_then_camera() {
    let forward = |kind: SensorKind| Sensor::new(kind.id(), kind, [2., 0., 0.5], 0.);
    let mut sensors: Vec<_> = SensorKind::ALL.into_iter().rev().map(forward).collect();
    for wanted in ["radar", "lidar", "camera"] {
        assert_eq!(layouts::best_for_acc(&sensors).unwrap().id, wanted);
        sensors.retain(|s| s.id != wanted);
    }
    assert_eq!(sensors.len(), 1);
    assert!(layouts::best_for_acc(&sensors).is_none());
    let side = Sensor::new("side", SensorKind::Radar, [2., 0., 0.5], 60.);
    assert!(layouts::best_for_acc(&[side]).is_none());
}

#[test]
fn bad_requests_change_nothing() {
    let params = Params::default();
    let mut world = World::default();
    layouts::apply(&mut world, &params, STEP, Layout::General).unwrap();
    let old = world.clone();
    let full = layouts::add(&mut world, &params, STEP, SensorKind::Radar, Spot::Front);
    assert!(full.unwrap_err().contains("at most 12"));
    assert!(
        layouts::remove(&mut world, "x")
            .unwrap_err()
            .contains("roof-lidar")
    );
    for change in [
        Change {
            y_m: Some(3.5),
            ..Change::default()
        },
        Change {
            yaw_deg: Some(f64::NAN),
            ..Change::default()
        },
        Change {
            range_m: Some(0.),
            ..Change::default()
        },
        Change {
            period_us: Some(1500),
            ..Change::default()
        },
        Change {
            delay_us: Some(u32::MAX),
            ..Change::default()
        },
    ] {
        assert!(layouts::edit(&mut world, STEP, "roof-lidar", &change).is_err());
    }
    assert!(layouts::apply(&mut world, &params, 0, Layout::General).is_err());
    assert_eq!(world, old);
}

#[test]
fn a_mirror_image_is_on_the_other_side() {
    let params = Params::default();
    let mut world = World::default();
    let id = layouts::add(
        &mut world,
        &params,
        STEP,
        SensorKind::Camera,
        Spot::LeftFender,
    );
    assert_eq!(id.as_deref(), Ok("left-fender-camera"));
    let twin = layouts::mirrored(&world.sensors, &world.sensors[0]).unwrap();
    let spot = Spot::RightFender.mount(&params, SensorKind::Camera);
    assert_eq!(twin.id, "right-fender-camera");
    assert_eq!(
        (twin.position_m, twin.yaw_deg),
        (spot.position_m, spot.yaw_deg)
    );
    let middle = layouts::fresh(&[], &params, STEP, SensorKind::Radar, Spot::Front);
    assert!(layouts::mirrored(&world.sensors, &middle).is_none());
}

// Closed loop with the 14-DOF model, as in tests/world.rs.
#[test]
fn reference_layouts_stop_behind_a_braking_car() {
    let mut case = vms_runner::full::Case::default();
    case.input.speed_kmh = 60.;
    case.input.road.height_m = 0.;
    for layout in [
        Layout::TeslaModel3,
        Layout::TeslaModel3Current,
        Layout::TeslaModel3CurrentBumper,
        Layout::HyundaiIoniq5Around,
    ] {
        let mut world = Example::HardBraking.world(&case.params, 60., 1, true);
        layouts::apply(&mut world, &case.params, case.step_us, layout).unwrap();
        let (p, u) = (&case.params, &case.input);
        let mut rig = Rig::new(&world, p, case.step_us).unwrap();
        let mut state = vms_vehicle::initial(p, u);
        let mut least = f64::INFINITY;
        let step = u64::from(case.step_us);
        for tick in 0..=20_000_000 / step {
            let target = rig.step(tick * step, &state).unwrap().targets[0].unwrap();
            assert!(!target.overlap, "{layout:?}");
            least = least.min(target.gap_m);
            let time = (tick * step) as f64 * 1e-6;
            let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
            let base = u.controls.commands_at(time, p, spin);
            let env = Environment {
                commands: Some(rig.commands(base, &state)),
                ..case.environment()
            };
            vms_vehicle::try_step_with(p, u, time, step as f64 * 1e-6, &mut state, env).unwrap();
        }
        println!("{layout:?}: least gap {least:.2} m");
    }
}
