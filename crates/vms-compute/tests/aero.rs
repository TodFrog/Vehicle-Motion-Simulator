//! Full-car hardware comparison with optional, signed aerodynamic drag.
use vms_compute::{Backend, Batch, Budget, Cases, Decision, Options, execute, preflight};
use vms_vehicle::{Aero, Controls, Input, Params, VehicleKind, catalog::Design, idx};

fn test_grid() -> Batch {
    let mut flat = Input {
        speed_kmh: 144.,
        ..Default::default()
    };
    flat.road.height_m = 0.;
    let mut reverse = flat;
    reverse.speed_kmh = 0.;
    reverse.controls = Controls {
        front_drive_nm: -650.,
        rear_drive_nm: -650.,
        ..Default::default()
    };
    let p = Params::default();
    let drag = Params {
        aero: Some(VehicleKind::Pickup.aero()),
        ..p
    };
    let mut cases = vec![(p, flat), (drag, flat), (p, reverse), (drag, reverse)];
    for kind in VehicleKind::ALL {
        let p = Params {
            aero: Some(kind.aero()),
            ..Design::standard(kind).params()
        };
        cases.push((p, flat));
    }
    Batch {
        cases: Cases::Full(cases),
        step_us: 1000,
        steps: 5000,
    }
}

#[test]
fn validate_mixed_drag_and_legacy_cases_before_device_setup() {
    let mut grid = test_grid();
    preflight(&grid, Backend::Gpu).unwrap();
    let Cases::Full(rows) = &mut grid.cases else {
        unreachable!()
    };
    rows[0].0.aero = Some(Aero {
        cd: 1e-60,
        ..VehicleKind::Sedan.aero()
    });
    preflight(&grid, Backend::Cpu).unwrap();
    assert!(preflight(&grid, Backend::Gpu).is_err());
}

#[test]
#[ignore = "requires a compute GPU"]
fn drag_slows_forward_and_reverse_motion_on_hardware() {
    let grid = test_grid();
    let run = |backend| {
        execute(
            &grid,
            Options {
                backend,
                budget: Budget::Background,
            },
            &mut |_| Decision::Proceed,
        )
        .unwrap()
    };
    let cpu = run(Backend::Cpu);
    let gpu = run(Backend::Gpu);
    assert_eq!(gpu.backend, Backend::Gpu);
    assert_eq!(gpu.results.len(), grid.count());
    let mut worst = 0.0_f64;
    for (a, b) in cpu.results.iter().zip(&gpu.results) {
        let diff = vms_compute::Deviation::between(a, b);
        assert!(diff.within_limits(), "{diff:?}");
        worst = worst.max(diff.max_scaled_error);
    }
    let vx = |i: usize| gpu.results[i].final_state[idx::VX];
    assert!(vx(0) > vx(1) && vx(1) > 0.);
    assert!(vx(2) < vx(3) && vx(3) < 0.);
    eprintln!(
        "{:?} worst={worst} forward {} -> {}, reverse {} -> {} m/s",
        gpu.adapter,
        vx(0),
        vx(1),
        vx(2),
        vx(3)
    );
}
