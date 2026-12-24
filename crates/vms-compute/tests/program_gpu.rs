//! Check every programmed case against CPU f64, including mixed legacy lanes.
use vms_compute::{Backend, Batch, Budget, Cases, Decision, benchmark, preflight};
use vms_vehicle::{
    Controls, Input, Params, VehicleKind,
    catalog::{Design, Driven, Power},
    wave::{GripChange, Program, Wave},
};

fn cases() -> Vec<(Params, Input)> {
    let pulse = Wave::Pulse {
        start_s: 0.02,
        rise_s: 0.06,
        hold_s: 0.12,
        fall_s: 0.05,
    };
    let waves = [
        Wave::Ramp {
            start_s: 0.05,
            rise_s: 0.2,
        },
        pulse,
        Wave::Sine {
            start_s: 0.04,
            frequency_hz: 3.,
            cycles: 1.5,
        },
        Wave::PairedSine {
            start_s: 0.02,
            frequency_hz: 4.,
            gap_s: 0.03,
        },
        Wave::SineDwell {
            start_s: 0.02,
            frequency_hz: 3.,
            dwell_s: 0.12,
        },
        Wave::Chirp {
            start_s: 0.02,
            from_hz: 1.,
            to_hz: 8.,
            length_s: 0.55,
            taper_s: 0.06,
        },
    ];
    let mut cases = vec![(Params::default(), Input::default())];
    // Exercise constant torque, power-limited and top-speed fade regions.
    const SPEEDS: [f64; VehicleKind::ALL.len()] = [30., 85., 168., 190., 120., 100., 70.];
    for (i, kind) in VehicleKind::ALL.into_iter().enumerate() {
        let steer = waves[i % waves.len()];
        let mut input = Input::default();
        input.road.height_m = 0.;
        input.speed_kmh = 65.;
        input.controls = Controls {
            front_steer_deg: 1.7,
            rear_steer_deg: -0.4,
            front_drive_nm: 120.,
            rear_drive_nm: 60.,
            brake_nm: 350.,
            program: Some(Program {
                steer_wave: Some(steer),
                drive_wave: Some(pulse),
                brake_wave: Some(Wave::Sine {
                    start_s: 0.26,
                    frequency_hz: 2.,
                    cycles: 0.5,
                }),
                rear_brake_ratio: 0.55,
                pedal: 0.,
                grip: [1., 0.6],
                grip_after: Some(GripChange {
                    start_s: 0.28,
                    rise_s: 0.1,
                    grip: [0.23, 1.],
                }),
            }),
            ..Controls::default()
        };
        if i < waves.len() {
            cases.push((Params::default(), input));
        }
        let mut d = Design::standard(kind);
        d.power = Power::ALL[i % Power::ALL.len()];
        d.driven = Driven::ALL[i % Driven::ALL.len()];
        input.controls.front_drive_nm = 0.;
        input.controls.rear_drive_nm = 0.;
        input.controls.program.as_mut().unwrap().pedal = 0.4;
        input.speed_kmh = SPEEDS[i];
        cases.push((d.params(), input));
    }
    cases
}

fn batch(cases: Vec<(Params, Input)>) -> Batch {
    Batch {
        cases: Cases::Full(cases),
        step_us: 1000,
        steps: 600,
    }
}

#[test]
fn check_programs_without_adapter() {
    let mut all = cases();
    preflight(&batch(all.clone()), Backend::Gpu).unwrap();
    all[1].1.controls.program.as_mut().unwrap().rear_brake_ratio = 1e-60;
    let tiny = batch(all);
    preflight(&tiny, Backend::Cpu).unwrap();
    assert!(
        preflight(&tiny, Backend::Gpu)
            .unwrap_err()
            .message
            .contains("normal f32")
    );
}

#[test]
#[ignore = "requires a compute GPU"]
fn extended_full_car_audit() {
    use vms_compute::{Options, execute};
    let mut grid = batch(cases()[..6].to_vec());
    grid.steps = 15_000;
    let options = Options {
        backend: Backend::Gpu,
        budget: Budget::Background,
    };
    let report = execute(&grid, options, &mut |_| Decision::Proceed).unwrap();
    assert_eq!(report.backend, Backend::Gpu);
    assert_eq!(report.rechecks_passed, Some(true));
    assert!(
        report
            .cpu_rechecks
            .iter()
            .map(|c| c.index)
            .eq(0..grid.count())
    );
    let b = benchmark(&grid, 1, Budget::Background, &mut |_| Decision::Proceed).unwrap();
    assert!(b.within_tolerance, "{:?}", b.outside_indices);
    assert!(b.speedup_scope.is_some());
}

#[test]
#[ignore = "requires a compute GPU"]
fn programmed_trajectories() {
    let all = cases();
    // Both tire paths with and without programs exercise all pipeline keys.
    let mut advanced = all[2];
    advanced.1.controls.program = None;
    for grid in [all[..1].to_vec(), vec![advanced], all[..2].to_vec(), all] {
        let report = benchmark(&batch(grid), 1, Budget::Background, &mut |_| {
            Decision::Proceed
        })
        .unwrap();
        eprintln!(
            "{} cases {} max errors {:?}",
            report.cases, report.adapter, report.max_abs_error
        );
        assert!(report.within_tolerance, "{:?}", report.outside_indices);
    }
}
