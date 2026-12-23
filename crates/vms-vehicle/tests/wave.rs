//! Time programs: shapes, strict input, unchanged defaults and grip.
mod common;

use common::*;
use vms_vehicle::{
    catalog::{Design, Driven, Power},
    ports::Commands,
    wave::{GripChange, Program, Wave},
    *,
};

const SHAPES: [Wave; 6] = [
    Wave::Ramp {
        start_s: 0.5,
        rise_s: 0.2,
    },
    Wave::Pulse {
        start_s: 0.5,
        rise_s: 0.2,
        hold_s: 0.7,
        fall_s: 0.4,
    },
    Wave::Sine {
        start_s: 0.5,
        frequency_hz: 0.8,
        cycles: 2.5,
    },
    Wave::PairedSine {
        start_s: 0.5,
        frequency_hz: 0.8,
        gap_s: 0.6,
    },
    Wave::SineDwell {
        start_s: 0.5,
        frequency_hz: 0.7,
        dwell_s: 0.5,
    },
    Wave::Chirp {
        start_s: 0.5,
        from_hz: 0.2,
        to_hz: 3.0,
        length_s: 4.0,
        taper_s: 0.5,
    },
];

fn with(program: Program) -> Input {
    let mut input = flat(80.0);
    input.controls.program = Some(program);
    input
}

fn rejects(params: &Params, input: &Input, first_word: &str) {
    let error = validate(params, input, 1000).unwrap_err();
    assert!(
        error.split_whitespace().next() == Some(first_word),
        "expected {first_word}, got: {error}"
    );
}

#[test]
fn shapes_start_and_settle_at_rest_and_stay_bounded_and_continuous() {
    for wave in SHAPES {
        let settled = wave.settled_s();
        let last = if matches!(wave, Wave::Ramp { .. }) {
            1.0
        } else {
            0.0
        };
        for t in [-1.0, 0.0, 0.25, 0.5] {
            assert_eq!(wave.value(t), 0.0, "{wave:?} at {t}");
        }
        close("settled", wave.value(settled + 1e-9), last, 1e-6);
        assert_eq!(wave.value(settled + 0.1), last);
        assert_eq!(wave.value(1e5), last);

        let h = 1e-4;
        let (mut low, mut high, mut jump) = (0.0_f64, 0.0_f64, 0.0_f64);
        let mut previous = 0.0;
        for n in 0..=((settled + 0.5) / h) as u32 {
            let value = wave.value(f64::from(n) * h);
            (low, high) = (low.min(value), high.max(value));
            jump = jump.max((value - previous).abs());
            previous = value;
        }
        assert!(low >= -1.0 && high <= 1.0, "{wave:?}: {low}..{high}");
        assert!(high > 0.95, "{wave:?} never reaches its amplitude: {high}");
        // The steepest edge here is 1.5 / 0.2 per second, a sine 2 pi f.
        assert!(jump < 20.0 * h, "{wave:?} jumps by {jump}");
        assert_eq!(wave.is_nonnegative(), low >= 0.0, "{wave:?}");
    }
    let half = Wave::Sine {
        start_s: 0.0,
        frequency_hz: 1.0,
        cycles: 0.5,
    };
    assert!(half.is_nonnegative());
    close("half sine", half.value(0.25), 1.0, 1e-15);
}

#[test]
fn shapes_have_their_defining_features() {
    let [_, pulse, sine, pair, dwell, chirp] = SHAPES;
    for t in [0.7, 1.0, 1.4] {
        assert_eq!(pulse.value(t), 1.0);
    }
    close("pulse falls", pulse.value(1.6), 0.5, 1e-12);
    // The fifth half cycle is positive.
    close("sine", sine.value(0.5 + 2.25 / 0.8), 1.0, 1e-12);
    // The second cycle mirrors the first one.
    let shift = 1.0 / 0.8 + 0.6;
    for t in [0.6, 0.9, 1.3, 1.7] {
        close("mirror", pair.value(t + shift), -pair.value(t), 1e-12);
    }
    assert_eq!(pair.value(0.5 + 1.0 / 0.8 + 0.3), 0.0);
    let peak = 0.5 + 0.75 / 0.7;
    for t in [peak, peak + 0.2, peak + 0.5] {
        close("dwell", dwell.value(t), -1.0, 1e-12);
    }
    // Upward zero crossings are where the integrated frequency is whole.
    let turns = |t: f64| t * (0.2 + 0.5 * 2.8 * t / 4.0);
    let (mut low, mut high) = (0.0, 4.0);
    for _ in 0..60 {
        let middle = 0.5 * (low + high);
        if turns(middle) < 3.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    close("chirp", chirp.value(0.5 + low), 0.0, 1e-9);
    assert!(chirp.value(0.5 + low + 0.01) > 0.0);
}

#[test]
fn packing_keeps_every_field_in_order() {
    let codes = SHAPES.map(|wave| wave.packed()[0]);
    assert_eq!(codes, [1., 2., 3., 4., 5., 6.]);
    for wave in SHAPES {
        assert_eq!(wave.packed()[1], 0.5);
    }
    assert_eq!(SHAPES[5].packed(), [6., 0.5, 0.2, 3., 4., 0.5, 0., 0.]);
}

#[test]
fn default_program_changes_no_bit() {
    let mut transient = Params {
        tire: Some([Tire::default(); 2]),
        ..Params::default()
    };
    transient.mu = 0.8;
    for params in [Params::default(), transient] {
        let mut input = flat(70.0);
        input.controls = Controls {
            front_steer_deg: 3.0,
            rear_steer_deg: -0.5,
            front_drive_nm: 90.0,
            rear_drive_nm: 40.0,
            brake_nm: 700.0,
            start_s: 0.1,
            ramp_s: 0.3,
            program: None,
        };
        let mut same = input;
        same.controls.program = Some(Program::default());
        let ramp = Wave::Ramp {
            start_s: 0.1,
            rise_s: 0.3,
        };
        let mut explicit = input;
        // The common ramp must not matter once every wave is given.
        explicit.controls.start_s = 7.0;
        explicit.controls.program = Some(Program {
            steer_wave: Some(ramp),
            drive_wave: Some(ramp),
            brake_wave: Some(ramp),
            ..Program::default()
        });
        let expected = run(&params, &input, 1000, 1.5);
        assert_eq!(expected, run(&params, &same, 1000, 1.5));
        assert_eq!(expected, run(&params, &explicit, 1000, 1.5));
        for (t, n) in [(0.0, 0), (0.17, 1), (0.25, 2), (3.0, 3)] {
            let phase = ((t - 0.1) / 0.3_f64).clamp(0.0, 1.0);
            let s = phase * phase * (3.0 - 2.0 * phase);
            let c = input.controls.commands_at(t, &params, [20.0; 4]);
            let (front, rear) = ((s * 3.0).to_radians(), (s * -0.5).to_radians());
            assert_eq!(c.steer_rad, [front, front, rear, rear], "{n}");
            assert_eq!(c.drive_nm, [s * 90.0, s * 90.0, s * 40.0, s * 40.0]);
            assert_eq!(c.brake_nm, [s * 700.0; 4]);
        }
    }
}

#[test]
fn json_is_strict_and_omits_unused_parts() {
    let plain = serde_json::to_string(&Controls::default()).unwrap();
    assert!(!plain.contains("program"), "{plain}");
    let text = serde_json::to_string(&Program::default()).unwrap();
    assert!(
        !text.contains("wave") && !text.contains("grip_after"),
        "{text}"
    );
    for wave in SHAPES {
        let program = Program {
            steer_wave: Some(wave),
            grip_after: Some(GripChange {
                start_s: 1.0,
                rise_s: 0.1,
                grip: [0.3, 1.0],
            }),
            ..Program::default()
        };
        let text = serde_json::to_string(&program).unwrap();
        assert_eq!(serde_json::from_str::<Program>(&text).unwrap(), program);
    }
    // Integers are fine for every number, as in the other inputs.
    let sine = r#"{"shape":"sine","start_s":1,"frequency_hz":1,"cycles":2}"#;
    assert!(serde_json::from_str::<Wave>(sine).is_ok());
    for bad in [
        r#"{"shape":"square","start_s":1}"#,
        r#"{"start_s":1,"rise_s":1}"#,
        r#"{"shape":"ramp","start_s":1}"#,
        r#"{"shape":"ramp","start_s":1,"rise_s":1,"hold_s":1}"#,
        r#"{"shape":"ramp","start_s":1,"start_s":2,"rise_s":1}"#,
        r#"{"shape":"ramp","start_s":null,"rise_s":1}"#,
        r#"{"shape":"ramp","start_s":"1","rise_s":1}"#,
    ] {
        assert!(serde_json::from_str::<Wave>(bad).is_err(), "{bad}");
    }
    for bad in [
        r#"{"steer_wave":null}"#,
        r#"{"grip_after":null}"#,
        r#"{"grip":[1]}"#,
        r#"{"grip":[1,1,1]}"#,
        r#"{"rear_ratio":0.5}"#,
        r#"{"grip_after":{"start_s":1,"rise_s":1}}"#,
    ] {
        assert!(serde_json::from_str::<Program>(bad).is_err(), "{bad}");
    }
}

#[test]
fn validation_names_the_field() {
    let params = Params::default();
    let base = Program::default();
    for wave in SHAPES {
        validate(
            &params,
            &with(Program {
                steer_wave: Some(wave),
                drive_wave: Some(wave),
                ..base
            }),
            1000,
        )
        .unwrap();
    }
    let sine = |start_s, frequency_hz, cycles| Wave::Sine {
        start_s,
        frequency_hz,
        cycles,
    };
    for (wave, field) in [
        (sine(f64::NAN, 1.0, 1.0), "start_s"),
        (sine(-0.1, 1.0, 1.0), "start_s"),
        (sine(0.0, 20.1, 1.0), "frequency_hz"),
        (sine(0.0, 0.0, 1.0), "frequency_hz"),
        (sine(0.0, 1.0, 0.7), "cycles"),
        (sine(0.0, 1.0, f64::INFINITY), "cycles"),
        (
            Wave::Ramp {
                start_s: 0.0,
                rise_s: 0.0,
            },
            "rise_s",
        ),
        (
            Wave::Chirp {
                start_s: 0.0,
                from_hz: 1.0,
                to_hz: 2.0,
                length_s: 1.0,
                taper_s: 0.6,
            },
            "taper_s",
        ),
    ] {
        let input = with(Program {
            steer_wave: Some(wave),
            ..base
        });
        rejects(&params, &input, &format!("program/steer_wave/{field}"));
    }
    let change = |rise_s, grip| Program {
        grip_after: Some(GripChange {
            start_s: 1.0,
            rise_s,
            grip,
        }),
        ..base
    };
    for (program, first_word) in [
        (
            Program {
                brake_wave: Some(SHAPES[2]),
                ..base
            },
            "program/brake_wave",
        ),
        (
            Program {
                rear_brake_ratio: 1.1,
                ..base
            },
            "program/rear_brake_ratio",
        ),
        (
            Program {
                grip: [1.0, 0.05],
                ..base
            },
            "program/grip/1",
        ),
        (
            Program {
                grip: [f64::NAN, 1.0],
                ..base
            },
            "program/grip/0",
        ),
        (change(0.0, [1.0; 2]), "program/grip_after/rise_s"),
        (change(0.1, [2.0, 1.0]), "program/grip_after/grip/0"),
        (Program { pedal: 1.5, ..base }, "program/pedal"),
        // There is no powertrain without a design.
        (Program { pedal: 0.5, ..base }, "program/pedal"),
    ] {
        rejects(&params, &with(program), first_word);
    }
    // The floor applies to the product, in either phase.
    let slippery = Params { mu: 0.2, ..params };
    rejects(&slippery, &with(change(0.1, [1.0, 0.2])), "program/grip");
    validate(&slippery, &with(change(0.1, [1.0, 0.25])), 1000).unwrap();
}

#[test]
fn low_grip_tightens_the_explicit_tire_bound() {
    let params = Params {
        tire: Some([Tire::default(); 2]),
        ..Params::default()
    };
    let first_failure = |grip: f64| {
        (0..250).map(f64::from).find(|&speed| {
            let mut input = with(Program {
                grip: [1.0, grip],
                ..Program::default()
            });
            input.speed_kmh = speed;
            validate_rk4(&params, &input, 50).is_err()
        })
    };
    let (dry, icy) = (first_failure(1.0), first_failure(0.1));
    assert!(icy.is_some(), "low grip must limit the explicit method");
    assert!(dry.is_none_or(|dry| icy.unwrap() < dry), "{icy:?} {dry:?}");
}

#[test]
fn split_grip_turns_toward_the_side_that_grips() {
    let transient = Params {
        tire: Some([Tire::default(); 2]),
        ..Params::default()
    };
    for params in [Params::default(), transient] {
        for (grip, sign) in [([1.0, 0.3], 1.0), ([0.3, 1.0], -1.0)] {
            let mut input = with(Program {
                grip,
                ..Program::default()
            });
            input.controls.brake_nm = 900.0;
            input.controls.ramp_s = 0.1;
            let state = run(&params, &input, 1000, 0.8);
            assert!(sign * state[idx::YAW] > 0.01, "{}", state[idx::YAW]);
            let o = observe(&params, &input, 0.8, &state);
            for i in 0..4 {
                let force = o.tire_fx_n[i].hypot(o.tire_fy_n[i]);
                let peak = match &params.tire {
                    None => params.mu * o.tire_fz_n[i],
                    Some(tires) => {
                        let [x, y] = tires[i / 2].peak_n(o.tire_fz_n[i], params.mu);
                        x.max(y)
                    }
                };
                assert!(
                    force <= grip[i % 2] * peak * (1.0 + 1e-9),
                    "wheel {i}: {force} of {peak}"
                );
            }
        }
        // Mirroring the grip mirrors the motion.
        let end = |grip| {
            let mut input = with(Program {
                grip,
                ..Program::default()
            });
            input.controls.brake_nm = 900.0;
            run(&params, &input, 1000, 0.8)
        };
        let (a, b) = (end([1.0, 0.3]), end([0.3, 1.0]));
        close("mirrored yaw", a[idx::YAW], -b[idx::YAW], 1e-9);
        close("mirrored y", a[idx::Y], -b[idx::Y], 1e-9);
        close("same x", a[idx::X], b[idx::X], 1e-9);
    }
}

#[test]
fn grip_changes_smoothly_and_survives_external_commands() {
    let program = Program {
        grip: [1.0, 0.8],
        grip_after: Some(GripChange {
            start_s: 1.0,
            rise_s: 0.2,
            grip: [0.3, 0.8],
        }),
        ..Program::default()
    };
    assert_eq!(program.grip_at(1.0), [1.0, 0.8]);
    close("half way", program.grip_at(1.1)[0], 0.65, 1e-12);
    close("after", program.grip_at(1.2)[0], 0.3, 1e-12);
    assert_eq!(program.min_grip(), 0.3);

    // An external controller replaces every command, but not the road.
    let params = Params::default();
    let mut input = with(program);
    input.controls.front_steer_deg = 10.0;
    let env = Environment {
        commands: Some(Commands {
            brake_nm: [2000.0; 4],
            ..Commands::default()
        }),
        ..Environment::default()
    };
    env.validate(&params, &input, 1000, Method::Ros2w).unwrap();
    let mut state = initial(&params, &input);
    for n in 0..1500 {
        let t = f64::from(n) * 1e-3;
        try_step_with(&params, &input, t, 1e-3, &mut state, env).unwrap();
    }
    let o = observe_with(&params, &input, 1.5, &state, env);
    assert_eq!(o.steer_rad, [0.0; 4]);
    // Locked wheels: the force over the load is the friction of each side.
    for i in 0..4 {
        let used = o.tire_fx_n[i].hypot(o.tire_fy_n[i]) / o.tire_fz_n[i];
        close(
            "friction",
            used,
            params.mu * [0.3, 0.8][i % 2],
            0.01 * params.mu,
        );
    }
    input.controls.program.as_mut().unwrap().grip[0] = 0.0;
    assert!(env.validate(&params, &input, 1000, Method::Ros2w).is_err());
}

#[test]
fn front_biased_brakes_keep_the_car_straight() {
    let params = Params::default();
    let end = |brake_nm: f64, ratio: f64| {
        let mut input = with(Program {
            steer_wave: Some(Wave::Ramp {
                start_s: 0.0,
                rise_s: 0.01,
            }),
            brake_wave: Some(Wave::Ramp {
                start_s: 0.5,
                rise_s: 0.2,
            }),
            rear_brake_ratio: ratio,
            ..Program::default()
        });
        input.controls.front_steer_deg = 0.3;
        input.controls.brake_nm = brake_nm;
        let c = input.controls.commands_at(2.0, &params, [0.0; 4]);
        let rear = ratio * brake_nm;
        assert_eq!(c.brake_nm, [brake_nm, brake_nm, rear, rear]);
        run(&params, &input, 1000, 4.0)[idx::YAW].to_degrees()
    };
    // Both apply 4000 N m in total. The even split locks the rear first.
    let (even, biased) = (end(1000.0, 1.0), end(1400.0, 600.0 / 1400.0));
    assert!(even.abs() > 45.0, "{even}");
    assert!(biased.abs() < 20.0, "{biased}");
}

#[test]
fn lane_change_returns_to_the_original_heading() {
    let params = Params::default();
    let mut input = with(Program {
        steer_wave: Some(Wave::Sine {
            start_s: 0.5,
            frequency_hz: 0.4,
            cycles: 1.0,
        }),
        ..Program::default()
    });
    input.controls.front_steer_deg = 1.5;
    let one = run(&params, &input, 1000, 5.0);
    assert!((3.0..5.0).contains(&one[idx::Y]), "{}", one[idx::Y]);
    close("heading", one[idx::YAW], 0.0, 0.01);
    input.controls.program = Some(Program {
        steer_wave: Some(Wave::PairedSine {
            start_s: 0.5,
            frequency_hz: 0.4,
            gap_s: 0.5,
        }),
        ..Program::default()
    });
    let back = run(&params, &input, 1000, 7.5);
    close("lane", back[idx::Y], 0.0, 0.3);
    close("heading", back[idx::YAW], 0.0, 0.01);
}

#[test]
fn waves_keep_second_order_accuracy_and_match_rk4() {
    let params = Params::default();
    for wave in SHAPES {
        let mut input = with(Program {
            steer_wave: Some(wave),
            grip_after: Some(GripChange {
                start_s: 0.8,
                rise_s: 0.5,
                grip: [0.7, 0.9],
            }),
            ..Program::default()
        });
        input.controls.front_steer_deg = 1.5;
        let mut reference = initial(&params, &input);
        validate_rk4(&params, &input, 250).unwrap();
        for n in 0..8000 {
            step_rk4(
                &params,
                &input,
                f64::from(n) * 2.5e-4,
                2.5e-4,
                &mut reference,
            );
        }
        let error = |step_us| {
            let end = run(&params, &input, step_us, 2.0);
            [idx::Y, idx::YAW, idx::ROLL, idx::R]
                .map(|i| (end[i] - reference[i]).abs())
                .into_iter()
                .fold(0.0, f64::max)
        };
        let (coarse, fine) = (error(1000), error(500));
        println!("{wave:?}: {coarse:.2e} {fine:.2e}");
        assert!(coarse < 1e-4, "{wave:?}: {coarse}");
        assert!(coarse / fine > 3.0, "{wave:?}: {coarse} {fine}");
    }
}

/// Every class with every energy source and driven axle.
fn designs() -> impl Iterator<Item = Design> {
    VehicleKind::ALL.into_iter().flat_map(|kind| {
        Power::ALL.into_iter().flat_map(move |power| {
            Driven::ALL.into_iter().map(move |driven| Design {
                power,
                driven,
                ..Design::standard(kind)
            })
        })
    })
}

fn pedal(pedal: f64, speed_kmh: f64) -> Input {
    let mut input = with(Program {
        pedal,
        drive_wave: Some(Wave::Ramp {
            start_s: 0.1,
            rise_s: 0.1,
        }),
        ..Program::default()
    });
    input.speed_kmh = speed_kmh;
    input
}

#[test]
fn pedal_uses_the_powertrain_and_excludes_direct_torques() {
    let design = Design::standard(VehicleKind::Sport);
    let params = design.params();
    let input = pedal(0.6, 50.0);
    validate(&params, &input, 1000).unwrap();
    let spins = [40.0, 42.0, 55.0, 51.0];
    let c = input.controls.commands_at(0.15, &params, spins);
    let demand = 0.6 * input.controls.waves()[1].value(0.15);
    close("demand", demand, 0.3, 1e-12);
    assert_eq!(
        c.drive_nm,
        design.powertrain().wheel_torque_nm(demand, spins)
    );
    assert_eq!(&c.drive_nm[..2], &[0.0; 2]);
    assert!(c.drive_nm[2] > 100.0);
    assert_eq!(
        input.controls.commands_at(0.05, &params, spins).drive_nm,
        [0.0; 4]
    );

    let mut both = input;
    both.controls.rear_drive_nm = 1.0;
    rejects(&params, &both, "program/pedal");
    let mut negative = input;
    negative.controls.program.as_mut().unwrap().drive_wave = Some(SHAPES[2]);
    rejects(&params, &negative, "program/drive_wave");
    // Without a pedal a design changes nothing about direct torques.
    let mut direct = flat(50.0);
    direct.controls.front_drive_nm = 100.0;
    direct.controls.ramp_s = 0.1;
    let c = direct.controls.commands_at(1.0, &params, spins);
    assert_eq!(c.drive_nm, [100.0, 100.0, 0.0, 0.0]);
}

#[test]
fn full_pedal_is_stable_for_every_vehicle() {
    for design in designs() {
        let mut params = design.params();
        // Wheelspin on ice, launch on asphalt and the end of the speed range.
        for (mu, speed) in [(0.2, 5.0), (1.0, 0.0), (1.0, 170.0)] {
            params.mu = mu;
            let input = pedal(1.0, speed);
            validate(&params, &input, 1000).unwrap_or_else(|e| panic!("{design:?}: {e}"));
            let start = initial(&params, &input);
            let end = |step_us: u32| {
                let dt = f64::from(step_us) * 1e-6;
                let mut state = start;
                for n in 0..1_500_000 / step_us {
                    let t = f64::from(n) * dt;
                    try_step_with(&params, &input, t, dt, &mut state, Environment::default())
                        .unwrap_or_else(|e| panic!("{design:?} mu {mu} at {t}: {e}"));
                }
                state
            };
            let (coarse, fine) = (end(1000), end(500));
            assert!(coarse[idx::VX] > start[idx::VX] - 1.0, "{design:?}");
            for i in [idx::VX, idx::PITCH, idx::SPIN, idx::SPIN + 2] {
                let error = (coarse[i] - fine[i]).abs();
                assert!(
                    error < 2e-3 * fine[i].abs().max(1.0),
                    "{design:?} mu {mu} v {speed} state {i}: {error} of {}",
                    fine[i]
                );
            }
        }
    }
}

#[test]
fn a_drive_that_is_too_stiff_for_the_step_is_rejected() {
    let mut params = Design::standard(VehicleKind::Pickup).params();
    params.wheel_spin_inertia_kg_m2 = 0.05;
    let error = validate(&params, &pedal(1.0, 50.0), 1000).unwrap_err();
    assert!(error.contains("drive torque"), "{error}");
    validate(&params, &pedal(0.0, 50.0), 1000).unwrap();
}
