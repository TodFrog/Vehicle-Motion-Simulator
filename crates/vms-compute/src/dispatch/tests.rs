use super::{
    audit::{audit, full_audit, require_tolerance, sampled_rows, selected},
    cpu::cpu,
    policy::{pilot_eligible, pilot_size, prefer_gpu},
    *,
};
use crate::{Cases, Deviation, quarter};
use vms_vehicle::{Input, Params};

fn full(n: usize, step_us: u32, steps: u32) -> Batch {
    Batch {
        cases: Cases::Full(
            (0..n)
                .map(|i| {
                    (
                        Params::default(),
                        Input {
                            speed_kmh: 40. + (i % 60) as f64,
                            ..Input::default()
                        },
                    )
                })
                .collect(),
        ),
        step_us,
        steps,
    }
}

/// Quarter cars that are still moving at the end.
fn quarter(n: usize) -> Batch {
    let case = |i| quarter::Case {
        params: Default::default(),
        speed_kmh: 30. + i as f64,
        front_distance_m: 0.,
        height_m: 0.05,
        length_m: 1.5,
    };
    Batch {
        cases: Cases::Quarter((0..n).map(case).collect()),
        step_us: 1000,
        steps: 400,
    }
}

#[test]
fn cpu_order_is_thread_independent_and_cancel_discards_partial_results() {
    let batch = full(70, 1000, 34);
    let mut go = |_: Progress| Decision::Proceed;
    let serial = cpu(&batch, 70, 1, Phase::Cpu, &mut go).unwrap();
    let parallel = cpu(&batch, 70, 3, Phase::Cpu, &mut go).unwrap();
    assert_eq!(serial, parallel);
    assert_ne!(serial[0].final_state, serial[1].final_state);
    let err = cpu(&batch, 70, 1, Phase::Cpu, &mut |p| {
        if p.done > 0 {
            assert!(p.done < p.total);
            Decision::Cancel
        } else {
            Decision::Proceed
        }
    })
    .unwrap_err();
    assert_eq!(err.code, Code::Cancelled);
}

#[test]
fn only_a_cancelled_run_is_reported_as_cancelled() {
    assert_eq!(
        Failure::gpu(vms_gpu::Error::Cancelled).code,
        Code::Cancelled
    );
    let failed = Failure::gpu("CANCELLED".into());
    assert_eq!(failed.code, Code::GpuExecutionFailed);
}

#[test]
fn choices_have_the_same_name_in_commands_and_results() {
    // Results use the names of the variants in lower case.
    for backend in Backend::ALL {
        assert_eq!(format!("{backend:?}").to_lowercase(), backend.id());
    }
    for budget in Budget::ALL {
        assert_eq!(format!("{budget:?}").to_lowercase(), budget.id());
    }
}

#[test]
fn preflight_distinguishes_invalid_and_cpu_only() {
    for batch in [full(1, 99, 200), full(1, 1000, 15001), full(1, 100, 40001)] {
        for b in [Backend::Cpu, Backend::Auto] {
            preflight(&batch, b).unwrap();
        }
        assert_eq!(
            preflight(&batch, Backend::Gpu).unwrap_err().code,
            Code::InvalidInput
        );
        let no_device = |_: Progress| panic!("must not initialize hardware");
        assert!(benchmark(&batch, 1, Budget::Throughput, &mut { no_device }).is_err());
        assert!(
            execute(
                &batch,
                Options {
                    backend: Backend::Gpu,
                    ..Default::default()
                },
                &mut { no_device }
            )
            .is_err()
        );
    }
    let tiny = Batch {
        cases: Cases::Quarter(vec![quarter::Case {
            params: Default::default(),
            speed_kmh: 36.,
            front_distance_m: 0.,
            length_m: 1.,
            height_m: 1e-50,
        }]),
        step_us: 1000,
        steps: 200,
    };
    preflight(&tiny, Backend::Cpu).unwrap();
    assert!(preflight(&tiny, Backend::Gpu).is_err());
    for b in [Backend::Cpu, Backend::Auto, Backend::Gpu] {
        assert!(preflight(&full(0, 1000, 100), b).is_err());
        assert!(preflight(&full(1, 1000, 200001), b).is_err());
        assert!(preflight(&full(1, 1001, 100), b).is_err());
        preflight(&full(1, 1000, 10000), b).unwrap();
    }
}

#[test]
fn extended_full_car_gpu_requires_complete_cancellable_verification() {
    let short = full(6, 1000, 10_000);
    let long = full(6, 1000, 10_001);
    for b in [&short, &long, &full(1, 375, 40_000), &full(1, 1000, 15_000)] {
        preflight(b, Backend::Gpu).unwrap();
    }
    assert!(!full_audit(&short));
    assert!(full_audit(&long));
    let mut go = |_: Progress| Decision::Proceed;
    let mut values = cpu(&long, long.count(), 2, Phase::Cpu, &mut go).unwrap();
    let missing = audit(&long, &values[..5], 2, &mut go).unwrap_err();
    assert_eq!(missing.code, Code::GpuExecutionFailed);
    let cancelled = audit(&long, &values, 1, &mut |p| {
        assert_eq!(p.phase, "recheck");
        if p.done > 0 {
            assert!(p.done < p.total);
            Decision::Cancel
        } else {
            Decision::Proceed
        }
    })
    .unwrap_err();
    assert_eq!(cancelled.code, Code::Cancelled);
    // A case outside the former first/middle/last/selected sample.
    let bad = if selected(&values) == 1 { 2 } else { 1 };
    values[bad].final_state[0] += 0.02;
    let checked = audit(&long, &values, 2, &mut go).unwrap();
    assert!(checked.iter().map(|c| c.index).eq(0..long.count()));
    assert_eq!(
        require_tolerance(&checked).unwrap_err().code,
        Code::GpuToleranceFailed
    );
    let report = execute(&long, Options::default(), &mut |p| {
        assert_eq!(p.phase, "cpu");
        Decision::Proceed
    })
    .unwrap();
    assert_eq!(report.backend, Backend::Cpu);
    assert_eq!(report.reason, "long_full_car_direct_cpu");
    assert_eq!(report.timings.pilot_cases, 0);
    let err = execute(&full(2048, 1000, 13_000), Options::default(), &mut |p| {
        assert_eq!(p.phase, "cpu");
        Decision::Cancel
    })
    .unwrap_err();
    assert_eq!(err.code, Code::Cancelled);
}

#[test]
fn smaller_pilots_only_for_large_transient_tire_workloads() {
    let mut batch = full(1024, 500, 4800);
    assert!(!pilot_eligible(&batch));
    let Cases::Full(rows) = &mut batch.cases else {
        unreachable!()
    };
    for (params, _) in rows {
        params.tire = Some(Default::default());
    }
    assert!(pilot_eligible(&batch));
    batch.steps = 1900;
    assert!(!pilot_eligible(&batch));
    assert!(pilot_eligible(&full(2048, 1000, 1000)));
}
#[test]
fn ineligible_auto_skips_both_pilots() {
    let batch = full(2048, 50, 1000);
    let err = execute(&batch, Options::default(), &mut |p| {
        assert_eq!(p.phase, "cpu");
        Decision::Cancel
    })
    .unwrap_err();
    assert_eq!(err.code, Code::Cancelled);
}

#[test]
fn pilot_counts_setup_repeated_work_and_serial_rechecks() {
    let mut t = Timings {
        pilot_cases: 256,
        pilot_cpu_ms: 100.,
        pilot_gpu_ms: 40.,
        device_setup_ms: 200.,
        ..Default::default()
    };
    assert_eq!(pilot_size(&full(2048, 1000, 1000)), 256);
    assert!(prefer_gpu(&mut t, 2048, 4, 4));
    assert_eq!(t.estimated_cpu_direct_ms, Some(800.));
    assert_eq!(t.estimated_auto_gpu_ms, Some(666.25));
    assert!(!prefer_gpu(&mut t, 2048, 8, 4));
    t.device_setup_ms = 0.;
    assert!(prefer_gpu(&mut t, 2048, 8, 4));
}

#[test]
fn the_error_names_the_first_failing_case_however_long_it_runs() {
    let mut batch = full(40, 1000, 900);
    let Cases::Full(rows) = &mut batch.cases else {
        unreachable!()
    };
    // All of these spin their wheels out of range, the first one last.
    for (case, start_s) in [(7, 0.6), (8, 0.), (9, 0.), (30, 0.)] {
        rows[case].1.controls.front_drive_nm = 10_000.;
        rows[case].1.controls.start_s = start_s;
        rows[case].1.controls.ramp_s = 0.01;
    }
    for threads in [1, 4] {
        for _ in 0..5 {
            let mut go = |_: Progress| Decision::Proceed;
            let err = cpu(&batch, 40, threads, Phase::Cpu, &mut go).unwrap_err();
            assert_eq!(err.code, Code::NumericalFailure);
            assert!(err.message.starts_with("case 7: step "), "{}", err.message);
        }
    }
}

#[test]
fn every_audit_names_the_case_that_fails_on_the_cpu() {
    // Accepted inputs, but the last car spins its wheels out of range.
    for steps in [500, 10_001] {
        let mut batch = full(5, 1000, steps);
        let Cases::Full(rows) = &mut batch.cases else {
            unreachable!()
        };
        rows[4].1.controls.front_drive_nm = 10_000.;
        rows[4].1.controls.ramp_s = 0.01;
        preflight(&batch, Backend::Gpu).unwrap();
        let values = vec![full(1, 1000, 100).reference(0).unwrap(); 5];
        let mut go = |_: Progress| Decision::Proceed;
        let err = audit(&batch, &values, 2, &mut go).unwrap_err();
        assert_eq!(err.code, Code::NumericalFailure);
        assert!(err.message.starts_with("case 4: step "), "{}", err.message);
    }
}

#[test]
fn rejected_gpu_values_leave_the_report_of_a_cpu_run() {
    let batch = full(9, 1000, 100);
    let mut go = |_: Progress| Decision::Proceed;
    let good = cpu(&batch, 9, 2, Phase::Cpu, &mut go).unwrap();
    let mut report = Report::new(&batch, Options::default());
    adopt(&mut report, &batch, good.clone(), &mut go).unwrap();
    assert_eq!((report.backend, report.precision), (Backend::Gpu, "f32"));
    assert_eq!(report.rechecks_passed, Some(true));
    assert!(!report.cpu_rechecks.is_empty());

    // The dispatcher recomputes everything in f64 after this error, so
    // the delivered report must not carry the verdict on other values.
    let mut bad = good;
    bad[8].final_state[0] += 0.02;
    let mut report = Report::new(&batch, Options::default());
    let err = adopt(&mut report, &batch, bad, &mut go).unwrap_err();
    assert_eq!(err.code, Code::GpuToleranceFailed);
    assert!(err.message.contains("case 8:"), "{}", err.message);
    assert_eq!((report.backend, report.precision), (Backend::Cpu, "f64"));
    assert_eq!(report.rechecks_passed, None);
    assert!(report.cpu_rechecks.is_empty() && report.results.is_empty());
}

#[test]
fn a_wrong_end_state_of_a_quarter_car_is_refused() {
    let batch = quarter(9);
    let mut go = |_: Progress| Decision::Proceed;
    let good = cpu(&batch, 9, 2, Phase::Cpu, &mut go).unwrap();
    // The peaks stay right, as in a run whose phase drifts away.
    for (state, name, allowance) in [
        (0, "body_z_m", 1e-4),
        (1, "body_vz_mps", 0.002),
        (2, "wheel_z_m", 1e-4),
        (3, "wheel_vz_mps", 0.002),
    ] {
        let allowed = allowance + 0.005 * good[8].final_state[state].abs();
        let mut values = good.clone();
        values[8].final_state[state] += 0.9 * allowed;
        let mut report = Report::new(&batch, Options::default());
        adopt(&mut report, &batch, values.clone(), &mut go).unwrap();

        values[8].final_state[state] += 0.2 * allowed;
        let mut report = Report::new(&batch, Options::default());
        let err = adopt(&mut report, &batch, values, &mut go).unwrap_err();
        assert_eq!(err.code, Code::GpuToleranceFailed);
        let named = err.message.starts_with("case 8: ") && err.message.contains(name);
        assert!(named, "{}", err.message);
        assert_eq!(
            (report.backend, report.rechecks_passed),
            (Backend::Cpu, None)
        );
    }
}

#[test]
fn quarter_cars_with_a_restless_wheel_are_checked() {
    let mut batch = quarter(100);
    batch.steps = 3000;
    let Cases::Quarter(rows) = &mut batch.cases else {
        unreachable!()
    };
    // Four cars swing on while the others have come to rest.
    let swinging = [12, 37, 38, 71];
    for row in swinging {
        rows[row].params.damper_n_s_m = 30.;
    }
    let mut go = |_: Progress| Decision::Proceed;
    let good = cpu(&batch, 100, 2, Phase::Cpu, &mut go).unwrap();
    for row in swinging {
        let mut values = good.clone();
        values[row].final_state[0] += 0.002;
        let checks = audit(&batch, &values, 2, &mut go).unwrap();
        assert!(checks.len() <= sampled_rows(&batch));
        assert!(checks.is_sorted_by(|a, b| a.index < b.index));
        for always in [0, 50, 99, selected(&values)] {
            assert!(checks.iter().any(|c| c.index == always), "row {always}");
        }
        let err = require_tolerance(&checks).unwrap_err();
        let case = format!("case {row}: ");
        assert!(err.message.starts_with(&case), "{}", err.message);
    }
    // The rows of a full car stay the four of before.
    let batch = full(100, 1000, 100);
    let values = cpu(&batch, 100, 2, Phase::Cpu, &mut go).unwrap();
    let checks = audit(&batch, &values, 2, &mut go).unwrap();
    assert!(checks.len() <= 4 && sampled_rows(&batch) == 4);
}

#[test]
fn failed_rechecks_cannot_be_ranked() {
    let cpu = full(1, 1000, 100).reference(0).unwrap();
    let make = |index, offset| {
        let mut gpu = cpu.clone();
        gpu.final_state[0] += offset;
        Check {
            index,
            cpu_f64: cpu.clone(),
            delta: Deviation::between(&cpu, &gpu),
        }
    };
    require_tolerance(&[make(0, 0.009)]).unwrap();
    let err = require_tolerance(&[make(1, 0.02), make(7, 0.04)]).unwrap_err();
    assert_eq!(err.code, Code::GpuToleranceFailed);
    assert!(err.message.contains("case 7:"));
    for i in 0..36 {
        let mut corrupted = cpu.clone();
        corrupted.final_state[i] += 1.;
        assert!(
            !Deviation::between(&cpu, &corrupted).within_limits(),
            "state {i}"
        );
    }
    let mut warned = cpu.clone();
    assert_eq!(cpu.intervals_at_limit, 0);
    warned.intervals_at_limit = 1;
    assert!(Deviation::between(&cpu, &warned).within_limits());
    let mut bad = cpu.clone();
    bad.peak_az_mps2 = f64::NAN;
    assert!(!Deviation::between(&cpu, &bad).within_limits());
    bad = cpu.clone();
    bad.final_state.clear();
    assert!(!Deviation::between(&cpu, &bad).within_limits());
}
