//! Checks of `vehicle.wgsl` against the Rust side that need no GPU.
use super::*;
use crate::WORKGROUP;
use std::mem::offset_of;
use vms_vehicle::{
    Environment, Suspension, Tire, VehicleKind,
    catalog::Design,
    check_state,
    idx::*,
    split,
    wave::{GripChange, Program, Wave},
};
use wgpu::naga::{
    Expression, Literal, Module, Statement, SwitchValue, TypeInner,
    back::pipeline_constants::process_overrides,
    front::wgsl,
    valid::{Capabilities, ModuleInfo, ValidationFlags, Validator},
};

fn shader() -> (Module, ModuleInfo) {
    let module = wgsl::parse_str(include_str!("../vehicle.wgsl")).unwrap();
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
    (module, info)
}

/// Size of a WGSL struct with the name and offset of each member.
fn layout<'a>(module: &'a Module, name: &str) -> (usize, Vec<(&'a str, usize)>) {
    let mut types = module.types.iter().map(|(_, t)| t);
    let found = types.find(|t| t.name.as_deref() == Some(name));
    let Some(TypeInner::Struct { members, span }) = found.map(|t| &t.inner) else {
        panic!("no struct {name}");
    };
    let members = members
        .iter()
        .map(|m| (m.name.as_deref().unwrap(), m.offset as usize));
    (*span as usize, members.collect())
}

/// Float constants of one function in source order, as short decimals:
/// literals, and overrides with the value that the pipeline gives them.
fn constants(module: &Module, name: &str) -> Vec<f64> {
    let values = Features {
        advanced: true,
        programmed: true,
    }
    .constants();
    let mut functions = module.functions.iter().map(|(_, f)| f);
    let function = functions.find(|f| f.name.as_deref() == Some(name)).unwrap();
    let floats = function.expressions.iter().filter_map(|(_, e)| match e {
        Expression::Literal(Literal::F32(x)) => Some(x.to_string().parse().unwrap()),
        Expression::Override(o) => {
            let name = module.overrides[*o].name.as_deref().unwrap();
            // The switches between the models are no numbers.
            (!["ADVANCED", "PROGRAMMED"].contains(&name)).then(|| values[name])
        }
        _ => None,
    });
    floats.collect()
}

#[test]
fn every_pipeline_variant_is_valid_and_uses_all_bindings() {
    let (module, info) = shader();
    for (advanced, programmed) in [(false, false), (true, false), (false, true), (true, true)] {
        let constants = Features {
            advanced,
            programmed,
        }
        .constants();
        let mut names: Vec<_> = module
            .overrides
            .iter()
            .map(|(_, o)| o.name.clone().unwrap())
            .collect();
        names.retain(|name| !constants.contains_key(name));
        assert!(names.is_empty(), "no value for {names:?}");
        assert_eq!(constants.len(), module.overrides.len());
        process_overrides(&module, &info, &constants).unwrap();
    }
    let [main] = &module.entry_points[..] else {
        panic!("one entry point expected");
    };
    assert_eq!(main.name, "main");
    assert_eq!(main.workgroup_size, [WORKGROUP, 1, 1]);
    // The layout comes from the shader, so an unused binding would make the
    // bind group of the tile invalid.
    let used = module
        .global_variables
        .iter()
        .filter(|(handle, _)| !info.get_entry_point(0)[*handle].is_empty())
        .map(|(_, v)| v.binding.as_ref().map(|b| (b.group, b.binding)).unwrap());
    assert!(used.eq((0..5).map(|binding| (0, binding))));
}

#[test]
fn storage_layouts_match() {
    let (module, _) = shader();
    let (size, members) = layout(&module, "Record");
    assert_eq!(size, size_of::<Record>());
    macro_rules! offsets {
        ($($field:ident)+) => { [$((stringify!($field), offset_of!(Record, $field))),+] };
    }
    assert_eq!(
        members,
        offsets!(state peaks min_fz compression completed failed
            fractional_motion fractional_angle intervals_at_limit)
    );
    // Every member of the state has a slot of its own, also the vec3 ones.
    let (size, members) = layout(&module, "State");
    assert_eq!(size, offset_of!(Record, peaks));
    assert!(members.iter().map(|m| m.1).eq((0..10).map(|i| 16 * i)));
    assert_eq!(layout(&module, "Packet").0, size_of::<Packet>());
    assert_eq!(layout(&module, "Program").0, size_of::<ProgramPacket>());
    // The interval is written as [u32; 4].
    let (size, members) = layout(&module, "Interval");
    assert_eq!(size, 16);
    assert_eq!(
        members,
        [("count", 0), ("start", 4), ("ticks", 8), ("step_us", 12)]
    );
}

/// Compares the first value of every WGSL member with the packed one.
fn check_rows(module: &Module, name: &str, packed: &[f32], expected: &[(&str, f64)]) {
    let members = layout(module, name).1;
    assert!(members.iter().map(|m| m.0).eq(expected.iter().map(|e| e.0)));
    for ((member, offset), (_, value)) in members.into_iter().zip(expected) {
        assert_eq!(packed[offset / 4], *value as f32, "{name}.{member}");
        let same = expected.iter().filter(|other| other.1 == *value).count();
        assert_eq!(same, 1, "{name}.{member} needs a value of its own");
    }
}

#[test]
fn packed_rows_reach_the_member_of_that_name() {
    let (module, _) = shader();
    let tire = Tire {
        stiffness_load_x: 0.06,
        curvature_x: 0.25,
        relaxation_speed_y_s_per_m: 0.12,
        ..Tire::default()
    };
    let suspension = Suspension {
        spring_n_per_m: 31_000.0,
        ..Suspension::default()
    };
    let design = Design::standard(VehicleKind::Sedan);
    let params = Params {
        design: Some(design),
        tire: Some([tire; 2]),
        suspension: Some([suspension; 2]),
        ..Params::default()
    };
    let wave = |start_s, frequency_hz| Wave::Sine {
        start_s,
        frequency_hz,
        cycles: 0.5,
    };
    let program = Program {
        steer_wave: Some(Wave::Ramp {
            start_s: 0.1,
            rise_s: 0.2,
        }),
        drive_wave: Some(Wave::Pulse {
            start_s: 0.1,
            rise_s: 0.2,
            hold_s: 0.3,
            fall_s: 0.4,
        }),
        brake_wave: Some(wave(0.1, 2.0)),
        rear_brake_ratio: 0.7,
        pedal: 0.4,
        grip: [0.9, 0.8],
        grip_after: Some(GripChange {
            start_s: 0.35,
            rise_s: 0.45,
            grip: [0.6, 0.5],
        }),
    };
    let input = Input {
        controls: Controls {
            start_s: 0.3,
            front_drive_nm: 90.0,
            program: Some(program),
            ..Controls::default()
        },
        ..Input::default()
    };
    let packet = Packet::new(&params, &input, 0.05).unwrap();
    check_rows(
        &module,
        "Packet",
        bytemuck::cast_slice(bytemuck::bytes_of(&packet)),
        &[
            ("geometry", params.a_m),
            ("wheel", params.sprung_mass_kg),
            ("inertia", params.roll_inertia_kg_m2),
            ("suspension", params.spring_n_per_m),
            ("stiffness", params.longitudinal_stiffness_per_load),
            ("road", input.road.front_distance_m),
            ("controls", input.controls.start_s),
            ("torque", input.controls.front_drive_nm),
            ("constants", vms_vehicle::GRAVITY),
            ("nominal", tire.nominal_load_n),
            ("peak", tire.peak_x),
            ("peak_load", tire.peak_load_x),
            ("stiffness_xy", tire.stiffness_x),
            ("stiffness_load", tire.stiffness_load_x),
            ("shape", tire.shape_x),
            ("curvature", tire.curvature_x),
            ("carcass", tire.carcass_x_n_per_m),
            ("damping", tire.damping_x_n_s_per_m),
            ("rolling", tire.rolling_constant),
            ("quartic", tire.rolling_quartic_s4_per_m4),
            ("spring", suspension.spring_n_per_m),
            ("low", suspension.compression_low_n_s_per_m),
            ("high", suspension.compression_high_n_s_per_m),
            ("knee", suspension.compression_knee_mps),
            ("gap", suspension.bump_gap_m),
            ("stop", suspension.bump_stop_n_per_m),
            ("blend", suspension.stop_blend_m),
            ("enabled", 1.0),
            ("relaxation", tire.relaxation_speed_y_s_per_m),
        ],
    );
    let packet = ProgramPacket::new(&params, &input).unwrap();
    check_rows(
        &module,
        "Program",
        bytemuck::cast_slice(bytemuck::bytes_of(&packet)),
        &[
            // The shape codes of the three waves.
            ("steer", 1.0),
            ("drive", 2.0),
            ("brake", 3.0),
            ("grip", 0.9),
            ("settings", 0.35),
            ("sources", design.powertrain().torque_nm[0]),
            ("limits", design.powertrain().total_power_w),
        ],
    );
}

/// Without a branch of its own the shader would take a wave for zero.
#[test]
fn every_wave_has_its_branch() {
    let (module, _) = shader();
    let mut functions = module.functions.iter().map(|(_, f)| f);
    let function = functions.find(|f| f.name.as_deref() == Some("wave"));
    let branches = function.unwrap().body.iter().find_map(|s| match s {
        Statement::Switch { cases, .. } => Some(cases.iter().map(|case| case.value)),
        _ => None,
    });
    let start_s = 0.1;
    let frequency_hz = 1.;
    // One wave per shape. A new one belongs into the list as well.
    let code = |wave: Wave| match wave {
        Wave::Ramp { .. }
        | Wave::Pulse { .. }
        | Wave::Sine { .. }
        | Wave::PairedSine { .. }
        | Wave::SineDwell { .. }
        | Wave::Chirp { .. } => SwitchValue::U32(wave.packed()[0] as u32),
    };
    let codes = [
        Wave::Ramp {
            start_s,
            rise_s: 1.,
        },
        Wave::Pulse {
            start_s,
            rise_s: 1.,
            hold_s: 1.,
            fall_s: 1.,
        },
        Wave::Sine {
            start_s,
            frequency_hz,
            cycles: 1.,
        },
        Wave::PairedSine {
            start_s,
            frequency_hz,
            gap_s: 1.,
        },
        Wave::SineDwell {
            start_s,
            frequency_hz,
            dwell_s: 1.,
        },
        Wave::Chirp {
            start_s,
            from_hz: 1.,
            to_hz: 2.,
            length_s: 1.,
            taper_s: 0.1,
        },
    ]
    .map(code);
    let default = [SwitchValue::Default];
    assert!(branches.unwrap().eq(codes.into_iter().chain(default)));
}

#[test]
fn state_limits_match_the_cpu() {
    let (module, _) = shader();
    // Position, yaw and the wheel angles are only required to be finite.
    let groups = [
        Z..Z + 1,
        ROLL..ROLL + 2,
        WHEEL_Z..WHEEL_Z + 4,
        VX..VX + 1,
        VY..VY + 1,
        VZ..VZ + 1,
        P..P + 3,
        WHEEL_VZ..WHEEL_VZ + 4,
        SPIN..SPIN + 4,
        TIRE_UX..TIRE_UX + 4,
        TIRE_UY..TIRE_UY + 4,
    ];
    let limits = constants(&module, "in_range");
    assert_eq!(limits.len(), groups.len());
    for (group, limit) in groups.into_iter().zip(limits) {
        for i in group {
            let mut state = [0.0; 36];
            state[i] = -limit;
            check_state(&state).unwrap();
            state[i] = limit.next_up();
            assert!(check_state(&state).is_err(), "state {i} beyond {limit}");
        }
    }
}

#[test]
fn split_and_contact_thresholds_match_the_cpu() {
    let (module, _) = shader();
    assert_eq!(
        constants(&module, "needs_split"),
        [
            split::STIFF,
            split::STIFF,
            split::CHANGE,
            split::CHANGE,
            split::CHANGE,
            split::COUPLING,
            split::SLOPE,
        ]
    );
    let evaluate = constants(&module, "evaluate");
    let count = |value: f64| evaluate.iter().filter(|&&x| x == value).count();
    assert_eq!(count(vms_vehicle::tire::SMALL_SLIP), 2);

    // The stop depth is behind `check_step` on the CPU: once per direction.
    let depth = 0.1;
    assert_eq!(count(depth), 2);
    let suspension = Suspension::default();
    let params = Params {
        suspension: Some([suspension; 2]),
        ..Params::default()
    };
    let env = Environment::default();
    for (edge, sign) in [
        (suspension.bump_gap_m, 1.0),
        (suspension.rebound_gap_m, -1.0),
    ] {
        let mut state = [0.0; 36];
        state[WHEEL_Z] = sign * (edge + depth);
        env.check_step(&params, &state, 1e-3).unwrap();
        state[WHEEL_Z] = sign * (edge + depth).next_up();
        assert!(env.check_step(&params, &state, 1e-3).is_err());
    }
}
