use serde_json::json;
use std::sync::Arc;
use vms_lab::{
    experiment::{Driver, Ecu, Error, Lab, MAX_BUFFER_BYTES, Pedals, simulate},
    map::{Map, Road, Route},
    world::{Example, Traffic, World, default_sensors},
};
use vms_runner::full::{self, Case};
use vms_vehicle::{Environment, VehicleKind, catalog::Design, idx};

fn car() -> Case {
    let mut case = Case {
        params: Design::standard(VehicleKind::Suv).params(),
        duration_us: 120_000,
        ..Case::default()
    };
    case.input.road.height_m = 0.;
    case
}

#[test]
fn observation_only_is_bit_identical_including_internal_stages() {
    for data in [
        &include_bytes!("../../../examples/full/aero.json")[..],
        &include_bytes!("../../../examples/full/advanced.json")[..],
        &include_bytes!("../../../examples/full/steer.json")[..],
    ] {
        let mut c = full::parse(data).unwrap();
        if c.model() == full::MODEL {
            c.method = vms_vehicle::Method::Rk4
        }
        let (base, limited) = full::preview_with_warning(&c).unwrap();
        for world in [
            Default::default(),
            Example::Following.world(&c.params, c.input.speed_kmh, 2, false),
        ] {
            let result = simulate(
                &c,
                &Lab {
                    world,
                    ..Lab::default()
                },
                || false,
            )
            .unwrap();
            assert_eq!(result.refinement_limited, limited);
            assert_eq!(result.samples.len(), base.len());
            assert_eq!(result.frames.len(), base.len());
            for (a, b) in result.samples.iter().zip(&base) {
                assert_eq!(a.time_s.to_bits(), b.time_s.to_bits());
                assert_eq!(a.state.map(f64::to_bits), b.state.map(f64::to_bits));
                assert_eq!(
                    a.obs.channels().map(f64::to_bits),
                    b.obs.channels().map(f64::to_bits)
                );
            }
        }
    }
}

#[test]
fn ecu_alone_queues_across_periods_and_applies_late_commands() {
    let mut c = Case {
        duration_us: 14_000,
        ..Case::default()
    };
    c.input.controls.front_steer_deg = 3.;
    c.input.controls.start_s = 0.;
    c.input.controls.ramp_s = 0.01;
    let lab = Lab {
        ecu: Some(Ecu {
            period_us: 4000,
            delay_us: 6000,
            deadline_us: 4000,
        }),
        ..Lab::default()
    };
    let out = simulate(&c, &lab, || false).unwrap();
    assert_eq!(
        (
            out.stats.computations,
            out.stats.applications,
            out.stats.deadline_misses
        ),
        (4, 3, 4)
    );
    assert!(out.frames[..6].iter().all(|f| f.applied_from_us.is_none()));
    assert_eq!(out.frames[6].applied_from_us, Some(0));
    assert_eq!(out.frames[9].commands.steer_rad[0], 0.);
    assert_eq!(out.frames[10].applied_from_us, Some(4000));
    assert_eq!(out.frames[10].commands, out.frames[13].commands);
    assert_eq!(
        out.frames[10].commands,
        c.input.controls.commands_at(0.004, &c.params, [0.; 4])
    );
    assert_eq!(
        out.samples[10].obs.steer_rad,
        out.frames[10].commands.steer_rad
    );
    assert!(out.frames[14].commands.steer_rad[0] > out.frames[10].commands.steer_rad[0]);
    assert!(!out.warnings.is_empty());
    assert!(out.timing.elapsed_s >= out.timing.solver_s);
}

/// The car follows the commands that the frames record, also if only one
/// controller runs.
#[test]
fn every_controller_alone_reaches_the_car() {
    let mut c = car();
    c.duration_us = 500_000;
    c.input.controls.front_steer_deg = 1.;
    let world = Example::Following.world(&c.params, c.input.speed_kmh, 1, true);
    // A setting that acts on the car needs a row below.
    let Lab {
        world:
            World {
                seed: _,
                sensors: _,
                traffic: _,
                acc: _,
            },
        map: _,
        follow_route: _,
        ecu: _,
        driver: _,
    } = Lab::default();
    let mut long = recording();
    long.samples[2].time_s = 0.5;
    let road = Road::straight("r".into(), [-1., -1.], [100., 0.]);
    for (name, lab) in [
        (
            "ecu",
            Lab {
                ecu: Some(Ecu::default()),
                ..Lab::default()
            },
        ),
        (
            "driver",
            Lab {
                driver: Some(long),
                ..Lab::default()
            },
        ),
        (
            "acc",
            Lab {
                world,
                ..Lab::default()
            },
        ),
        (
            "route",
            Lab {
                map: Some(Map {
                    roads: vec![road],
                    ..Map::default()
                }),
                follow_route: Some(Route {
                    road_id: "r".into(),
                    reverse: false,
                }),
                ..Lab::default()
            },
        ),
    ] {
        let out = simulate(&c, &lab, || false).unwrap();
        let stepper = c.stepper();
        let mut own = 0;
        for (sample, frame) in out.samples.iter().zip(&out.frames) {
            let forces = |commands| {
                let env = Environment {
                    commands,
                    ..c.environment()
                };
                let stage = stepper.evaluate(env, sample.time_s, &sample.state);
                stage.observations().channels()
            };
            let felt = sample.obs.channels();
            assert_eq!(felt, forces(Some(frame.commands)), "{name}");
            own += usize::from(felt != forces(None));
        }
        assert!(own > 100, "{name} only acts on {own} ticks");
    }
}

fn recording() -> Driver {
    Driver {
        samples: vec![
            Pedals::default(),
            Pedals {
                time_s: 0.0025,
                steering: -0.2,
                throttle: 0.3,
                brake: 0.1,
            },
            Pedals {
                time_s: 0.12,
                steering: 0.1,
                throttle: 0.,
                brake: 0.,
            },
        ],
        ..Driver::default()
    }
}

#[test]
fn driver_is_causal_and_uses_both_pedals_and_live_wheel_speeds() {
    let c = car();
    let lab = Lab {
        driver: Some(recording()),
        ..Lab::default()
    };
    let result = simulate(&c, &lab, || false).unwrap();
    assert_eq!(result.frames[2].commands, Default::default());
    let cmd = result.frames[3].commands;
    assert_eq!(
        cmd.steer_rad,
        [(-5f64).to_radians(), (-5f64).to_radians(), 0., 0.]
    );
    assert_eq!(cmd.brake_nm, [150., 150., 90., 90.]);
    let spin = std::array::from_fn(|i| result.samples[3].state[idx::SPIN + i]);
    assert_eq!(
        cmd.drive_nm,
        c.params
            .design
            .unwrap()
            .powertrain()
            .wheel_torque_nm(0.3, spin)
    );
    assert!(cmd.drive_nm[0] > 0.);
    assert!(result.frames[120].commands.steer_rad[0] > 0.);
    let ecu = Lab {
        ecu: Some(Ecu {
            period_us: 10_000,
            delay_us: 2_000,
            deadline_us: 2_000,
        }),
        ..lab
    };
    let result = simulate(&c, &ecu, || false).unwrap();
    assert_eq!(result.stats.deadline_misses, 0);
    assert_eq!(result.frames[11].commands, Default::default());
    assert_eq!(result.frames[12].commands.steer_rad, cmd.steer_rad);
}

#[test]
fn acc_uses_delivered_measurements_while_ecu_holds_prior_commands() {
    let c = car();
    let mut world = Example::Following.world(&c.params, c.input.speed_kmh, 1, true);
    world.acc.as_mut().unwrap().set_speed_kmh = 45.;
    let lab = Lab {
        world,
        ecu: Some(Ecu {
            delay_us: 3000,
            ..Ecu::default()
        }),
        driver: None,
        ..Default::default()
    };
    let out = simulate(&c, &lab, || false).unwrap();
    assert_eq!(out.stats.deliveries, 2);
    assert_eq!(out.stats.detections, 2);
    assert!(out.frames[0].targets[0].is_some());
    assert_eq!(out.frames[59].sensors[0].captured_us, None);
    assert_eq!(out.frames[40].acc.unwrap().gap_m, None);
    let first = &out.frames[60];
    assert!(first.sensors[0].fresh);
    assert_eq!(first.sensors[0].captured_us, Some(0));
    assert!(first.acc.unwrap().gap_m.is_some());
    assert_eq!(first.applied_from_us, Some(40_000));
    assert_eq!(out.frames[63].applied_from_us, Some(60_000));
    let held = &out.frames[61].sensors[0];
    assert!(Arc::ptr_eq(&first.sensors[0].detections, &held.detections));
    assert!(json!(held).get("detections").is_none());
    assert_eq!(
        json!(first)["sensors"][0]["detections"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(out.frames, simulate(&c, &lab, || false).unwrap().frames);
}

#[test]
fn acc_needs_a_sensor_but_can_receive_empty_reports() {
    let c = car();
    let mut lab = Lab {
        world: Example::Following.world(&c.params, c.input.speed_kmh, 1, true),
        ..Lab::default()
    };
    lab.world.traffic.clear();
    let result = simulate(&c, &lab, || false).unwrap();
    assert_eq!(result.stats.deliveries, 2);
    assert_eq!(result.stats.detections, 0);
    assert_eq!(result.stats.min_gap_m, None);
    assert!(
        result
            .frames
            .iter()
            .all(|frame| frame.acc.unwrap().gap_m.is_none())
    );
    assert_eq!(
        json!(result.frames[60])["sensors"][0]["detections"],
        json!([])
    );
    lab.world.sensors.clear();
    assert!(lab.validate(&c).unwrap_err().contains("acc/sensor"));
}

#[test]
fn reject_missing_or_ambiguous_input_and_support_cancellation() {
    let c = car();
    for bad in [
        json!({"driver":null}),
        json!({"ecu":{"typo":20}}),
        json!({"unknown":0}),
    ] {
        assert!(serde_json::from_value::<Lab>(bad).is_err());
    }
    for invalid in [
        json!({"driver":{}}),
        json!({"ecu":{"period_us":0}}),
        json!({"ecu":{"period_us":1500}}),
        json!({"ecu":{"delay_us":1}}),
        json!({"ecu":{"deadline_us":30000}}),
    ] {
        assert!(
            serde_json::from_value::<Lab>(invalid)
                .unwrap()
                .validate(&c)
                .is_err()
        );
    }
    let valid = Lab {
        driver: Some(recording()),
        ..Lab::default()
    };
    assert_eq!(valid, serde_json::from_value(json!(valid)).unwrap());
    assert!(
        valid
            .validate(&Case {
                duration_us: c.duration_us,
                ..Case::default()
            })
            .is_err()
    );
    assert!(
        Lab {
            world: Example::Following.world(&c.params, c.input.speed_kmh, 1, true),
            ..valid.clone()
        }
        .validate(&c)
        .is_err()
    );
    for (i, key, value) in [
        (0, "time_s", 0.001),
        (1, "time_s", 0.),
        (2, "time_s", 0.119),
        (0, "throttle", 1.1),
        (1, "steering", -1.01),
        (2, "brake", -0.1),
    ] {
        let mut v = json!(valid);
        v["driver"]["samples"][i][key] = json!(value);
        assert!(
            serde_json::from_value::<Lab>(v)
                .unwrap()
                .validate(&c)
                .is_err()
        );
    }
    let mut calls = 0;
    assert_eq!(
        simulate(&c, &valid, || {
            calls += 1;
            calls == 4
        })
        .unwrap_err(),
        Error::Cancelled
    );
    assert_eq!(calls, 4);
}

#[test]
fn dense_scene_is_rejected_before_allocation_and_display_cap_does_not_hide_statistics() {
    let mut c = Case {
        duration_us: 40_000_000,
        ..Case::default()
    };
    let mut lab = Lab::default();
    lab.world.sensors = default_sensors(12, &c.params);
    lab.world.traffic = (0..16)
        .map(|i| Traffic::leading(&format!("target-{i}"), 25. - f64::from(i), 30.))
        .collect();
    let estimate = lab.estimated_bytes(&c).unwrap();
    assert!(estimate < MAX_BUFFER_BYTES);
    {
        let full = simulate(&c, &lab, || false).unwrap();
        assert_eq!(full.frames.len(), 40_001);
        assert_eq!(full.samples.len(), 40_001);
        assert_eq!(full.frames[40_000].sensors.len(), 12);
        assert!(full.stats.deliveries > 0);
        eprintln!(
            "buffer estimate = {estimate} bytes, timing = {:?}",
            full.timing
        );
    }
    for s in &mut lab.world.sensors {
        s.period_us = c.step_us;
    }
    assert!(lab.validate(&c).unwrap_err().contains("buffer"));
    c.duration_us = 1000;
    let result = simulate(&c, &lab, || false).unwrap();
    assert_eq!(result.frames[0].targets.len(), 4);
    assert!((result.stats.min_gap_m.unwrap() - 10.).abs() < 1e-8);
}
