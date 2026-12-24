use super::*;
use crate::{Record as _, adapter_info};
use vms_vehicle::{Controls, Environment, Method, Road, Stepper, Track, validate};

mod shader;

/// Optional throughput probe. Device initialization and pipeline compilation
/// are timed separately. Dispatch timing includes packing and readback.
#[test]
#[ignore = "requires hardware compute adapter"]
fn timing() {
    use std::time::Instant;
    if adapter_info().is_err() {
        eprintln!("skipped: no hardware compute adapter");
        return;
    }
    let init = Instant::now();
    let mut gpu = Gpu::new().unwrap();
    eprintln!("{} setup {:?}", gpu.name(), init.elapsed());
    for n in [1, 256, 2048, 8192] {
        let cases = vec![(Params::default(), Input::default()); n];
        let start = Instant::now();
        let mut previous = start;
        let mut longest = std::time::Duration::ZERO;
        let output = gpu
            .run(&cases, 1000, 1024, &mut |_, _| {
                let now = Instant::now();
                longest = longest.max(now - previous);
                previous = now;
                true
            })
            .unwrap();
        let elapsed = start.elapsed();
        eprintln!("{n} cases x 1024: {elapsed:?} total, {longest:?} longest progress interval");
        compare(&output[n - 1], &reference(&cases[n - 1], 1000, 1024));
    }
}

fn reference((p, u): &(Params, Input), step_us: u32, steps: u32) -> Outcome {
    Stepper::new(p, u, Method::Ros2w, step_us)
        .run(Environment::default(), steps)
        .unwrap()
}

fn compare(actual: &Outcome, expected: &Outcome) {
    assert_eq!(actual.intervals_at_limit, 0); // Legacy brush cases.
    let near = |a: f64, b: f64, tol: f64, what: &str| {
        assert!(
            (a - b).abs() <= tol + 0.001 * b.abs(),
            "{what}: GPU {a} CPU {b}"
        )
    };
    near(actual.peak_heave_m, expected.peak_heave_m, 1e-4, "heave");
    near(actual.peak_roll_rad, expected.peak_roll_rad, 1e-4, "roll");
    near(
        actual.peak_pitch_rad,
        expected.peak_pitch_rad,
        1e-4,
        "pitch",
    );
    near(actual.peak_az_mps2, expected.peak_az_mps2, 0.01, "az");
    near(actual.min_fz_n, expected.min_fz_n, 1., "min Fz");
    near(
        actual.max_compression_m,
        expected.max_compression_m,
        1e-4,
        "compression",
    );
    for (i, (&a, &b)) in actual.state.iter().zip(&expected.state).enumerate() {
        let tol = match i {
            0 | 1 | 10..=13 => 0.01,
            2..=9 => 1e-4,
            24..=27 => 0.02,
            28.. => 1e-5,
            _ => 0.002,
        };
        near(a, b, tol, &format!("state {i}"));
    }
}

#[test]
fn every_command_makes_progress() {
    let design = vms_vehicle::catalog::Design::standard(vms_vehicle::VehicleKind::Suv);
    for params in [Params::default(), design.params()] {
        let cases = [(params, Input::default())];
        let bounds = Bounds::of(&cases, Features::for_cases(&cases));
        for count in [1, TILE as u32, u32::MAX] {
            assert!(bounds.ticks(count) > 0, "{count} cases");
        }
    }
}

#[test]
fn the_stop_depth_is_reported_like_on_the_cpu() {
    use bytemuck::Zeroable;
    let mut rec = Record::zeroed();
    rec.failed = 3;
    let error = rec.decode(1).unwrap_err();
    let reason = "damped suspension stop depth exceeds 0.10 m";
    assert!(error.ends_with(reason), "{error}");

    let params = Params {
        suspension: Some(Default::default()),
        ..Params::default()
    };
    let mut state = [0.; 36];
    state[vms_vehicle::idx::Z] = -1.;
    let error = Environment::default().check_step(&params, &state, 0.001);
    let reason = "wheel 0 exceeds the 0.10 m damped stop penetration bound";
    assert_eq!(error.unwrap_err(), reason);
}

#[test]
fn record_layout_and_failure_detection() {
    use bytemuck::Zeroable;
    assert_eq!(size_of::<Record>(), 240);
    let mut rec = Record::zeroed();
    assert!(rec.decode(1).is_err());
    rec.completed = 1;
    rec.intervals_at_limit = 2;
    assert!(rec.decode(1).is_err());
    rec.intervals_at_limit = 1;
    rec.state[4][0] = 4.0;
    rec.state[7][3] = 17.0;
    rec.state[9][3] = 0.015625;
    let out = rec.decode(1).unwrap();
    assert_eq!(out.intervals_at_limit, 1);
    assert_eq!(out.state[14], 4.);
    assert_eq!(out.state[27], 17.);
    assert_eq!(out.state[35], 0.015625);
    rec.failed = 1;
    assert!(rec.decode(1).is_err());
    rec.failed = 0;
    rec.peaks[2] = f32::NAN;
    assert!(rec.decode(1).is_err());
}

#[test]
#[ignore = "requires hardware compute adapter"]
fn the_first_device_error_is_reported() {
    if adapter_info().is_err() {
        eprintln!("skipped: no hardware compute adapter");
        return;
    }
    let gpu = Gpu::new().unwrap();
    for label in ["cause", "consequence"] {
        let _invalid = gpu.device.raw.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: 16,
            usage: wgpu::BufferUsages::empty(),
            mapped_at_creation: false,
        });
    }
    let error = gpu.device.check().unwrap_err();
    eprintln!("{error}");
    assert!(error.contains("'cause'"), "{error}");
}

#[test]
#[ignore = "requires hardware compute adapter"]
fn trajectories() {
    let Ok(name) = adapter_info() else {
        eprintln!("skipped: no hardware compute adapter");
        return;
    };
    let mut gpu = Gpu::new().unwrap();
    eprintln!("testing {name}");
    let flat = Input {
        speed_kmh: 54.,
        road: Road {
            height_m: 0.,
            ..Default::default()
        },
        controls: Controls {
            front_steer_deg: 0.,
            rear_steer_deg: 0.,
            front_drive_nm: 0.,
            rear_drive_nm: 0.,
            brake_nm: 0.,
            ..Default::default()
        },
    };
    let bump = Input {
        road: Road {
            height_m: 0.03,
            length_m: 2.,
            front_distance_m: 5.,
            track: Track::Left,
        },
        ..flat
    };
    let steering = Controls {
        program: None,
        front_steer_deg: 2.,
        rear_steer_deg: -0.5,
        front_drive_nm: 90.,
        rear_drive_nm: 60.,
        brake_nm: 0.,
        start_s: 0.2,
        ramp_s: 0.5,
    };
    let turning = Input {
        controls: steering,
        ..bump
    };
    let braking = Input {
        controls: Controls {
            front_drive_nm: 0.,
            rear_drive_nm: 0.,
            brake_nm: 80.,
            ..steering
        },
        road: Road {
            track: Track::Right,
            ..bump.road
        },
        ..bump
    };
    let p = Params::default();
    let sample = [
        (p, flat),
        (p, bump),
        (p, turning),
        (p, braking),
        (
            Params {
                a_m: 1.35,
                b_m: 1.45,
                track_m: 1.7,
                damper_n_s_per_m: 2200.,
                spring_n_per_m: 36000.,
                tire_n_per_m: 195000.,
                mu: 0.7,
                ..p
            },
            Input {
                road: Road {
                    height_m: -0.04,
                    ..bump.road
                },
                ..turning
            },
        ),
        (
            p,
            Input {
                speed_kmh: 0.,
                controls: steering,
                ..flat
            },
        ),
        (
            p,
            Input {
                road: Road {
                    track: Track::Both,
                    ..bump.road
                },
                ..bump
            },
        ),
    ];
    let mut yes = |_, _| true;
    for (dt, ticks) in [(99, 1), (100, 40_001), (1000, 15_001)] {
        assert!(gpu.run(&sample, dt, ticks, &mut yes).is_err());
    }
    assert!(
        packet::check_mass(&Params {
            sprung_mass_kg: 100.,
            unsprung_mass_kg: 500.,
            ..p
        })
        .is_err()
    );
    let coast = (
        p,
        Input {
            speed_kmh: 237.,
            ..flat
        },
    );
    for (dt, ticks) in [(1000, 10_000), (250, 40_000), (375, 40_000), (1000, 15_000)] {
        let got = gpu.run(&[coast], dt, ticks, &mut yes).unwrap()[0];
        let expected = 237. / 3.6 * f64::from(dt * ticks) * 1e-6;
        assert!(
            (got.state[0] - expected).abs() < 0.01,
            "{ticks} ticks at {dt} us, position {:?}",
            got.state
        );
        assert!((got.state[10] - expected / p.wheel_radius_m).abs() < 0.01);
    }
    assert!(gpu.run(&[], 1000, 100, &mut yes).is_err());
    assert!(gpu.run(&sample, 1000, 0, &mut yes).is_err());
    assert!(gpu.run(&sample, 0, 100, &mut yes).is_err());
    let invalid = (Params { mu: f64::NAN, ..p }, flat);
    assert!(gpu.run(&[sample[0], invalid], 1000, 1, &mut yes).is_err());
    // Legal inputs, but excessive forward torque sends the front wheels
    // outside the spin limit. A failed lane must invalidate its whole batch.
    let runaway = Input {
        controls: Controls {
            start_s: 0.,
            ramp_s: 0.01,
            front_drive_nm: 10_000.,
            ..flat.controls
        },
        ..flat
    };
    validate(&p, &runaway, 1000).unwrap();
    let err = gpu
        .run(&[sample[0], (p, runaway)], 1000, 500, &mut yes)
        .unwrap_err()
        .to_string();
    assert!(err.contains("case 1: invalid GPU trajectory"), "{err}");
    assert_eq!(
        gpu.run(&sample, 1000, 500, &mut |done, _| done == 0)
            .unwrap_err(),
        Error::Cancelled
    );
    for (n, dt, steps) in [
        (1, 1000, 1),
        (67, 1000, 2001),
        (sample.len(), 500, 10000),
        (TILE + 1, 1000, 3),
    ] {
        let cases: Vec<_> = sample.iter().copied().cycle().take(n).collect();
        let mut done = 0;
        let output = gpu
            .run(&cases, dt, steps, &mut |k, total| {
                assert!(done <= k && k <= total);
                done = k;
                true
            })
            .unwrap();
        assert_eq!(done, n as u64 * u64::from(steps));
        assert_eq!(output.len(), n);
        let expected = sample.map(|case| reference(&case, dt, steps));
        for (i, result) in output.iter().enumerate() {
            compare(result, &expected[i % sample.len()]);
        }
    }
}
