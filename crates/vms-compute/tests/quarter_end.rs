//! The end state of quarter cars on a real hardware adapter. No CPU or WARP substitute.
use vms_compute::{
    Backend, Batch, Budget, Cases, Code, Decision, Options, benchmark, execute, quarter,
};
use vms_engine::Params;

/// The default car with each damper at each of `speeds` speeds from 10 to 100 km/h, 1 ms steps.
fn sweep(dampers: &[f64], speeds: usize, height_m: f64, steps: u32) -> Batch {
    let mut cases = Vec::new();
    for &damper_n_s_m in dampers {
        for i in 0..speeds {
            cases.push(quarter::Case {
                params: Params {
                    damper_n_s_m,
                    ..Default::default()
                },
                speed_kmh: 10. + 90. * i as f64 / speeds as f64,
                front_distance_m: 2.,
                height_m,
                length_m: 1.5,
            });
        }
    }
    Batch {
        cases: Cases::Quarter(cases),
        step_us: 1000,
        steps,
    }
}

fn on(backend: Backend) -> Options {
    Options {
        backend,
        budget: Budget::Throughput,
    }
}

#[test]
#[ignore = "requires a compute GPU"]
fn a_drifting_end_state_is_refused_although_the_peaks_agree() {
    // Hardly damped cars that bounce for 20 s. Each landing enlarges the
    // rounding of f32.
    let batch = sweep(&[5.], 256, 0.1, 20_000);
    let all = benchmark(&batch, 1, Budget::Throughput, &mut |_| Decision::Proceed).unwrap();
    let error = &all.max_abs_error;
    eprintln!("{} of 256 outside, {error:?}", all.cases_outside_tolerance);
    assert!(error.peak_az_mps2 < 0.001 && error.peak_heave_m < 1e-5);
    assert!(error.min_fz_n < 1. && error.max_compression_m < 1e-5);
    assert!(error.final_velocity_mps.unwrap() > 0.02);

    let err = execute(&batch, on(Backend::Gpu), &mut |_| Decision::Proceed).unwrap_err();
    eprintln!("{}", err.message);
    assert_eq!(err.code, Code::GpuToleranceFailed);
    assert!(err.message.starts_with("case ") && err.message.contains(" in final "));

    // The first eighth, which auto tries out, is well damped.
    let dampers: Vec<f64> = (0..32).map(|i| 5. + 100. * f64::from(31 - i)).collect();
    let batch = sweep(&dampers, 256, 0.1, 20_000);
    let report = execute(&batch, on(Backend::Auto), &mut |_| Decision::Proceed).unwrap();
    eprintln!("{}", report.reason);
    assert_eq!((report.backend, report.precision), (Backend::Cpu, "f64"));
    assert!(report.cpu_rechecks.is_empty() && report.rechecks_passed.is_none());
    assert!(
        report.reason == "pilot_no_clear_speedup"
            || report
                .reason
                .starts_with("cpu_fallback: GPU_TOLERANCE_FAILED: case ")
    );
}

#[test]
#[ignore = "requires a compute GPU"]
fn usual_sweeps_stay_on_the_gpu() {
    let dampers: Vec<f64> = (0..16).map(|i| 500. + 200. * f64::from(i)).collect();
    for (height_m, steps) in [(0.02, 2400), (0.1, 5000), (0.1, 20_000)] {
        let batch = sweep(&dampers, 128, height_m, steps);
        let all = benchmark(&batch, 1, Budget::Throughput, &mut |_| Decision::Proceed).unwrap();
        let used = all.max_abs_error.max_scaled_error;
        eprintln!("{height_m} m, {steps} steps: {used:.1e} of the limits");
        // Far from the limits, so another driver does not change the verdict.
        assert!(used < 0.05, "{:?}", all.max_abs_error);
        let report = execute(&batch, on(Backend::Gpu), &mut |_| Decision::Proceed).unwrap();
        assert_eq!(report.rechecks_passed, Some(true));
        assert!((5..=8).contains(&report.cpu_rechecks.len()));
    }
}
