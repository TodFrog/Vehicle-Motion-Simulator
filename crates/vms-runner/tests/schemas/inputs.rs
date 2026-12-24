//! Cases that together use every input of every version.
use super::with;
use serde_json::{Value, json};
use vms_runner::full::Case;
use vms_vehicle::profile::{Component, ProfileSpec};
use vms_vehicle::wave::{GripChange, Program, Wave};
use vms_vehicle::{
    Params, VehicleKind,
    catalog::{Design, Variant},
};

/// One wave of each shape.
fn waves() -> [Wave; 6] {
    [
        Wave::Ramp {
            start_s: 0.1,
            rise_s: 0.5,
        },
        Wave::Pulse {
            start_s: 0.1,
            rise_s: 0.5,
            hold_s: 0.2,
            fall_s: 0.5,
        },
        Wave::Sine {
            start_s: 0.1,
            frequency_hz: 0.5,
            cycles: 0.5,
        },
        Wave::PairedSine {
            start_s: 0.1,
            frequency_hz: 0.5,
            gap_s: 0.2,
        },
        Wave::SineDwell {
            start_s: 0.1,
            frequency_hz: 0.5,
            dwell_s: 0.2,
        },
        Wave::Chirp {
            start_s: 0.1,
            from_hz: 0.2,
            to_hz: 2.,
            length_s: 2.,
            taper_s: 0.2,
        },
    ]
}

fn programs() -> Vec<Program> {
    let mut all: Vec<_> = waves()
        .map(|wave| Program {
            steer_wave: Some(wave),
            ..Program::default()
        })
        .into();
    for wave in &waves()[..3] {
        all.push(Program {
            drive_wave: Some(*wave),
            brake_wave: Some(*wave),
            rear_brake_ratio: 0.5,
            pedal: 0.2,
            grip: [0.9, 0.8],
            grip_after: Some(GripChange {
                start_s: 1.,
                rise_s: 0.5,
                grip: [0.7, 0.6],
            }),
            ..Program::default()
        });
    }
    all
}

/// Every kind of road and of its components, on the finest grid, whose limits
/// are the widest.
fn roads() -> [ProfileSpec; 3] {
    let spacing_m = 0.001;
    let components = vec![
        Component::Roughness {
            start_m: 0.,
            length_m: 1.,
            taper_m: 0.1,
            psd_m3: 1e-7,
            coherence_cutoff_per_m: 1.,
            reference_per_m: 0.1,
            waviness: 2.,
            min_per_m: 1.,
            max_per_m: 2.,
        },
        Component::Sine {
            start_m: 0.,
            length_m: 1.,
            taper_m: 0.5,
            wavelength_m: 1.,
            amplitudes_m: [0.001, 0.002],
            phases_deg: [0., 90.],
        },
        Component::Chirp {
            start_m: 0.,
            length_m: 1.,
            taper_m: 0.5,
            start_wavelength_m: 1.,
            end_wavelength_m: 0.5,
            amplitudes_m: [0.001, 0.002],
            phases_deg: [0., 90.],
        },
        Component::SmoothStep {
            start_m: 0.,
            length_m: 1.,
            heights_m: [0.01, 0.02],
        },
        Component::Trapezoid {
            start_m: 0.,
            rise_m: 0.5,
            plateau_m: 0.1,
            fall_m: 0.4,
            heights_m: [0.01, 0.02],
        },
    ];
    let roads = [
        ProfileSpec::samples(spacing_m, vec![[0., 0.], [0.0001, 0.], [0.0001, 0.0001]]),
        ProfileSpec::table(
            spacing_m,
            vec![[0.; 4], [0.0001, 0.1, 0., 0.], [0.0002, 0., 0., 0.]],
        ),
        ProfileSpec::Synthetic {
            spacing_m,
            components,
        },
    ];
    for road in &roads {
        // A new kind of road belongs into the list above.
        match road {
            ProfileSpec::Samples { .. }
            | ProfileSpec::Table { .. }
            | ProfileSpec::Synthetic { .. } => {}
        }
    }
    roads
}

/// Cases that together use every input of every version.
pub fn cases() -> Vec<Value> {
    let plain = Case {
        step_us: 100,
        duration_us: 1_000_000,
        ..Case::default()
    };
    let car = |design: Design, drag: bool| {
        let mut case = plain.clone();
        case.params = Params {
            aero: drag.then(|| design.aero()),
            ..design.params()
        };
        case
    };
    let mut axles = plain.clone();
    axles.params.tire = Some(Default::default());
    axles.params.suspension = Some(Default::default());
    let (mut tire, mut suspension) = (axles.clone(), axles.clone());
    tire.params.suspension = None;
    suspension.params.tire = None;

    let mut all = vec![plain.clone(), axles.clone(), tire, suspension];
    let mut cars: Vec<_> = VehicleKind::ALL.map(Design::standard).into();
    cars.extend(Variant::ALL.map(Design::reference));
    all.extend(
        cars.iter()
            .flat_map(|&design| [car(design, false), car(design, true)]),
    );
    let sedan = Design::standard(VehicleKind::Sedan);
    let commanded = [
        car(sedan, false),
        car(sedan, true),
        car(Design::ioniq5(), true),
    ];
    for case in &commanded {
        for program in programs() {
            let mut case = case.clone();
            case.input.controls.program = Some(program);
            all.push(case);
        }
    }
    let mut out: Vec<_> = all.iter().map(Case::to_json).collect();
    for case in commanded.iter().chain([&axles]) {
        out.extend(roads().map(|road| with(&case.to_json(), "/road", json!(road))));
    }
    out
}
