//! Run explicitly on a real hardware adapter. No CPU or WARP substitute.
use vms_compute::{Backend, Batch, Budget, Cases, Code, Decision, Options, execute};
use vms_vehicle::{Input, Params};

#[test]
#[ignore = "requires a compute GPU"]
fn adaptive_braking_with_lift_and_speed_dependent_relaxation() {
    use vms_vehicle::{
        Controls, Environment, Method, Suspension, Tire, initial, profile::Profile, try_step_with,
    };
    let profile = Profile::from_nodes(
        0.5,
        vec![
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.; 4],
            [0.045, 0.12, -0.025, -0.05],
            [0.085, 0., -0.035, 0.],
            [0.04, -0.12, -0.015, 0.05],
            [0.; 4],
            [0.; 4],
        ],
    )
    .unwrap();
    let mut cases = vec![];
    for speed_kmh in [72., 144.] {
        for (front, rear) in [(0., 0.), (0.12, 0.20)] {
            let params = Params {
                tire: Some([
                    Tire {
                        relaxation_speed_y_s_per_m: front,
                        relaxation_cap_mps: 15.,
                        ..Default::default()
                    },
                    Tire {
                        relaxation_speed_y_s_per_m: rear,
                        relaxation_cap_mps: 30.,
                        ..Default::default()
                    },
                ]),
                suspension: Some([Suspension::default(); 2]),
                ..Default::default()
            };
            let input = Input {
                speed_kmh,
                controls: Controls {
                    front_steer_deg: 1.,
                    rear_steer_deg: -0.2,
                    brake_nm: 1800.,
                    ramp_s: 0.05,
                    ..Default::default()
                },
                ..Default::default()
            };
            cases.push((params, input));
        }
    }
    let profile = std::sync::Arc::new(profile);
    for step_us in [1000, 500, 250] {
        let steps = 500000 / step_us;
        let dt = f64::from(step_us) * 1e-6;
        let mut expected = Vec::new();
        for (p, u) in &cases {
            let env = Environment {
                profile: Some(&profile),
                ..Default::default()
            };
            env.validate(p, u, step_us, Method::Ros2w).unwrap();
            let mut s = initial(p, u);
            let mut most = 0;
            let mut warnings = 0;
            let mut min_fz = f64::INFINITY;
            for i in 0..steps {
                let t = f64::from(i) * dt;
                let obs = vms_vehicle::observe_with(p, u, t, &s, env);
                min_fz = obs.tire_fz_n.into_iter().fold(min_fz, f64::min);
                let check = try_step_with(p, u, t, dt, &mut s, env).unwrap();
                most = most.max(check.accepted);
                warnings += u32::from(check.limit_reached);
            }
            eprintln!(
                "{} km/h {step_us} us most={most} min_fz={min_fz}",
                u.speed_kmh
            );
            assert!(most > 1 && most <= vms_vehicle::MAX_SUBDIVISIONS);
            assert_eq!(min_fz, 0.);
            expected.push(warnings);
        }
        let batch = Batch {
            cases: Cases::Profiled(cases.clone(), profile.clone()),
            step_us,
            steps,
        };
        let report =
            vms_compute::benchmark(&batch, 1, Budget::Balanced, &mut |_| Decision::Proceed)
                .unwrap();
        eprintln!("limits {:?}", report.refinement_warnings);
        let mut cpu = vec![0; cases.len()];
        let mut gpu = cpu.clone();
        for warning in &report.refinement_warnings {
            cpu[warning.index] = warning.cpu_intervals_at_limit;
            gpu[warning.index] = warning.gpu_intervals_at_limit;
        }
        assert_eq!(cpu, expected);
        // Test the trend, not exact f32/f64 counter equality.
        if step_us == 1000 {
            assert!(cpu.iter().chain(&gpu).all(|&n| n > 0 && n < steps));
        } else if step_us == 250 {
            assert!(report.refinement_warnings.is_empty());
        }
        eprintln!("{step_us} us max error {:?}", report.max_abs_error);
        assert!(report.within_tolerance, "{:?}", report.outside_indices);
    }
    // Fill a tile with the same contact transitions. Bound each submission
    // even when all lanes must subdivide at once. Report timing separately.
    let batch = Batch {
        cases: Cases::Profiled(vec![cases[3]; 8192], profile),
        step_us: 1000,
        steps: 250,
    };
    let mut previous = 0;
    let report = execute(
        &batch,
        Options {
            backend: Backend::Gpu,
            budget: Budget::Balanced,
        },
        &mut |p| {
            if p.phase == "gpu" {
                assert!(p.done - previous <= 16384);
                previous = p.done;
            }
            Decision::Proceed
        },
    )
    .unwrap();
    assert_eq!(previous, batch.total_steps());
    assert!(report.results[0].intervals_at_limit > 0);
    assert_eq!(report.rechecks_passed, Some(true));
    assert!(
        report
            .results
            .iter()
            .all(|m| m.min_fz_n == 0. && m == &report.results[0])
    );
    eprintln!("8192 simultaneous lift cases: {:?}", report.timings);
}

#[test]
#[ignore = "requires a compute GPU"]
fn physical_step_guards_reject_a_batch_after_successful_preflight() {
    use vms_vehicle::{Controls, Road, Suspension, profile::Profile};
    let stop = Suspension {
        bump_gap_m: 0.,
        rebound_gap_m: 0.,
        bump_stop_n_per_m: 10000.,
        rebound_stop_n_per_m: 10000.,
        ..Default::default()
    };
    let bump = Input {
        speed_kmh: 60.,
        road: Road {
            front_distance_m: 0.,
            height_m: 0.15,
            length_m: 1.2,
            ..Default::default()
        },
        ..Default::default()
    };
    let stopped = Batch {
        cases: Cases::Full(vec![
            (Params::default(), Input::default()),
            (
                Params {
                    suspension: Some([stop; 2]),
                    ..Default::default()
                },
                bump,
            ),
        ]),
        step_us: 500,
        steps: 200,
    };
    let driven = Input {
        speed_kmh: 35.99,
        controls: Controls {
            front_drive_nm: 220.,
            ramp_s: 0.05,
            ..Default::default()
        },
        ..Default::default()
    };
    let accelerated = Batch {
        cases: Cases::Profiled(
            vec![
                (Params::default(), Input::default()),
                (Params::default(), driven),
            ],
            Profile::from_nodes(0.005, vec![[0.; 4]; 1024])
                .unwrap()
                .into(),
        ),
        step_us: 500,
        steps: 200,
    };
    for (batch, reason) in [(stopped, "stop depth"), (accelerated, "profile spacing")] {
        for backend in [Backend::Cpu, Backend::Gpu] {
            vms_compute::preflight(&batch, backend).unwrap();
            let err = execute(
                &batch,
                Options {
                    backend,
                    ..Default::default()
                },
                &mut |_| Decision::Proceed,
            )
            .unwrap_err();
            eprintln!("{backend:?}: {err:?}");
            assert!(err.message.contains("case 1:"), "{err:?}");
            if backend == Backend::Gpu {
                assert_eq!(err.code, Code::GpuExecutionFailed);
                assert!(err.message.contains(reason), "{err:?}");
            } else {
                assert_eq!(err.code, Code::NumericalFailure);
            }
        }
    }
}

#[test]
#[ignore = "requires a compute GPU"]
fn mixed_axles_and_profiles_agree_during_and_after_contact() {
    use vms_vehicle::{Controls, Suspension, Tire, profile::Profile};
    let road = Profile::from_nodes(
        0.5,
        vec![
            [0.; 4],
            [0.015, 0.08, -0.012, -0.04],
            [0.055, 0., -0.02, 0.],
            [0., -0.06, 0.02, 0.035],
            [-0.01, 0., 0.03, 0.],
            [0.005, 0., -0.005, 0.],
        ],
    )
    .unwrap();
    let mut cases = Vec::new();
    for mask in 0..4 {
        let p = Params {
            tire: (mask & 1 != 0).then_some([
                Tire::default(),
                Tire {
                    peak_x: 0.99,
                    shape_y: 1.48,
                    stiffness_y: 15.,
                    curvature_x: 0.25,
                    rolling_linear_s_per_m: 0.0002,
                    ..Default::default()
                },
            ]),
            suspension: (mask & 2 != 0).then_some([
                Suspension::default(),
                Suspension {
                    spring_n_per_m: 35000.,
                    anti_roll_n_per_m: 6000.,
                    bump_gap_m: 0.02,
                    rebound_gap_m: 0.025,
                    ..Default::default()
                },
            ]),
            ..Default::default()
        };
        for (speed_kmh, drive, brake) in [(0., 160., 0.), (48., 120., 0.), (70., 0., 180.)] {
            cases.push((
                p,
                Input {
                    speed_kmh,
                    controls: Controls {
                        front_steer_deg: 2.,
                        rear_steer_deg: -0.4,
                        front_drive_nm: drive,
                        rear_drive_nm: 0.5 * drive,
                        brake_nm: brake,
                        ramp_s: 0.12,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ));
        }
    }
    let road = std::sync::Arc::new(road);
    for (profiled, steps) in [(true, 333), (true, 1250), (true, 4000), (false, 4000)] {
        let batch = Batch {
            cases: if profiled {
                Cases::Profiled(cases.clone(), road.clone())
            } else {
                Cases::Full(cases.clone())
            },
            step_us: 250,
            steps,
        };
        let report =
            vms_compute::benchmark(&batch, 1, Budget::Balanced, &mut |_| Decision::Proceed)
                .unwrap();
        eprintln!(
            "{} profile={profiled} steps={steps} {:?}",
            report.adapter, report.max_abs_error
        );
        assert!(report.within_tolerance, "{:?}", report.outside_indices);
    }
}

#[test]
#[ignore = "requires a compute GPU"]
fn concurrent_submission_is_rejected_and_cancellation_releases_the_lease() {
    let batch = Batch {
        cases: Cases::Full(vec![(Params::default(), Input::default()); 65]),
        step_us: 1000,
        steps: 2400,
    };
    let opts = Options {
        backend: Backend::Gpu,
        budget: Budget::Balanced,
    };
    let mut nested = false;
    let first = execute(&batch, opts, &mut |progress| {
        if progress.phase == "gpu" && progress.done > 0 {
            assert!(progress.done < progress.total);
            let other = execute(&batch, opts, &mut |_| Decision::Proceed).unwrap_err();
            assert_eq!(other.code, Code::GpuBusy);
            nested = true;
            return Decision::Cancel;
        }
        Decision::Proceed
    })
    .unwrap_err();
    assert!(nested);
    assert_eq!(first.code, Code::Cancelled);
    let second = execute(&batch, opts, &mut |p| {
        if p.phase == "gpu" && p.done > 0 && p.done < p.total {
            Decision::Yield
        } else {
            Decision::Proceed
        }
    })
    .unwrap();
    assert_eq!(second.backend, Backend::Gpu);
    assert!(second.timings.yields > 0);
    assert_eq!(second.rechecks_passed, Some(true));
    assert_eq!(second.results.len(), 65);
}
