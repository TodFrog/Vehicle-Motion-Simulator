//! Run explicitly on a real hardware adapter. No CPU or WARP substitute.
use vms_compute::{Backend, Batch, Budget, Cases, Decision, Options, execute};
use vms_vehicle::{Input, Params};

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
            assert_eq!(other.code, "GPU_BUSY");
            nested = true;
            return Decision::Cancel;
        }
        Decision::Proceed
    })
    .unwrap_err();
    assert!(nested);
    assert_eq!(first.code, "CANCELLED");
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
