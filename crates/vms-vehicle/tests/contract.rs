use vms_vehicle::{idx::*, *};

#[test]
fn inputs_round_trip_and_reject_unknown_fields() {
    let input = Input::default();
    let text = serde_json::to_string(&input).unwrap();
    assert!(text.contains(r#""track":"both""#));
    assert_eq!(serde_json::from_str::<Input>(&text).unwrap(), input);
    assert_eq!(
        serde_json::from_str::<Params>("{}").unwrap(),
        Params::default()
    );
    assert_eq!(
        serde_json::from_str::<Params>(r#"{"mu":0.4}"#).unwrap().mu,
        0.4
    );
    assert!(serde_json::from_str::<Params>(r#"{"grip":1}"#).is_err());
    assert!(serde_json::from_str::<Controls>(r#"{"steer":1}"#).is_err());
    assert!(serde_json::from_str::<Input>(r#"{"kind":"car"}"#).is_err());
    assert!(serde_json::from_str::<Road>(r#"{"track":"left"}"#).is_err());
}

#[test]
fn defaults_are_valid_at_every_supported_step() {
    for step_us in [1000, 500, 250] {
        validate(&Params::default(), &Input::default(), step_us).unwrap();
    }
}

#[test]
fn invalid_requests_name_the_problem() {
    let (v, input) = (Params::default(), Input::default());
    let reject = |v: Params, input: Input, us: u32, word: &str| {
        let message = validate(&v, &input, us).unwrap_err();
        assert!(message.contains(word), "{message} should mention {word}");
    };
    reject(v, input, 0, "step_us");
    reject(v, input, 1001, "step_us");
    for bad in [f64::NAN, f64::INFINITY, -1.0, 0.0] {
        reject(
            Params {
                sprung_mass_kg: bad,
                ..v
            },
            input,
            1000,
            "sprung_mass_kg",
        );
        reject(Params { mu: bad, ..v }, input, 1000, "mu");
    }
    reject(
        v,
        Input {
            speed_kmh: f64::NAN,
            ..input
        },
        1000,
        "speed_kmh",
    );
    reject(
        v,
        Input {
            road: Road {
                height_m: 0.15,
                length_m: 0.5,
                ..input.road
            },
            ..input
        },
        1000,
        "steep",
    );
    reject(
        v,
        Input {
            speed_kmh: 250.0,
            road: Road {
                height_m: 0.01,
                length_m: 0.5,
                ..input.road
            },
            ..input
        },
        1000,
        "ten steps",
    );
    reject(
        v,
        Input {
            controls: Controls {
                brake_nm: -1.0,
                ..input.controls
            },
            ..input
        },
        1000,
        "brake_nm",
    );
    reject(
        v,
        Input {
            controls: Controls {
                ramp_s: 0.0,
                ..input.controls
            },
            ..input
        },
        1000,
        "ramp_s",
    );
    reject(
        Params {
            unsprung_mass_kg: 5.0,
            tire_n_per_m: 5e6,
            ..v
        },
        input,
        1000,
        "wheel hop",
    );
    reject(
        Params {
            damper_n_s_per_m: 1e5,
            ..v
        },
        input,
        1000,
        "damping",
    );
    reject(
        Params {
            slip_speed_mps: 0.1,
            ..v
        },
        input,
        1000,
        "low-speed",
    );
    reject(
        Params {
            spring_n_per_m: 1000.0,
            cg_height_m: 1.5,
            ..v
        },
        input,
        1000,
        "too soft",
    );
}

#[test]
fn brake_limits_scale_with_wheel_and_body_inertia() {
    let v = Params::default();
    let brake = |brake_nm: f64| Input {
        controls: Controls {
            brake_nm,
            ..Controls::default()
        },
        ..Input::default()
    };
    validate(&v, &brake(6_000.0), 1000).unwrap();
    let light_wheel = Params {
        wheel_spin_inertia_kg_m2: 0.05,
        ..v
    };
    validate(&light_wheel, &brake(250.0), 1000).unwrap();
    assert!(
        validate(&light_wheel, &brake(20_000.0), 1000)
            .unwrap_err()
            .contains("brake_nm")
    );
    // A heavy wheel passes the spin limit, so the body limit must act.
    let light_body = Params {
        pitch_inertia_kg_m2: 200.0,
        wheel_spin_inertia_kg_m2: 10.0,
        ..v
    };
    let message = validate(&light_body, &brake(20_000.0), 1000).unwrap_err();
    assert!(message.contains("brake reaction"), "{message}");
}

#[test]
fn state_check_reports_divergence_and_range() {
    let good = initial(&Params::default(), &Input::default());
    check_state(&good).unwrap();
    for (i, value) in [
        (X, f64::NAN),
        (Z, 1.0),
        (ROLL, 0.3),
        (PITCH, -0.3),
        (VX, 200.0),
        (R, 20.0),
        (SPIN + 3, 2000.0),
    ] {
        let mut bad = good;
        bad[i] = value;
        assert!(check_state(&bad).is_err(), "state {i}");
    }
    let mut turned = good;
    turned[YAW] = 50.0;
    check_state(&turned).unwrap();
}

#[test]
fn rk4_substeps_and_restrictions_are_explicit() {
    assert_eq!(
        [1, 50, 51, 250, 500, 1000].map(rk4_substeps),
        [1, 1, 2, 5, 10, 20]
    );
    let (v, mut input) = (Params::default(), Input::default());
    for step_us in [1000, 500, 250] {
        validate_rk4(&v, &input, step_us).unwrap();
    }
    input.controls.brake_nm = 3000.0;
    validate_rk4(&v, &input, 1000).unwrap();
    input.controls.brake_nm = 20_000.0;
    assert!(validate(&v, &input, 1000).unwrap_err().contains("brake_nm"));
    validate(&v, &input, 250).unwrap();
    assert!(validate_rk4(&v, &input, 250).unwrap_err().contains("rk4"));
}
