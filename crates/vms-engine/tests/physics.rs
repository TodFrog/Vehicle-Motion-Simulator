use std::f64::consts::TAU;
use vms_engine::{Error, G, Params, State, observe, step_rk4};

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual {actual}, expected {expected}, tolerance {tolerance}"
    );
}

fn simulate(p: &Params, mut s: State, dt: f64, steps: u32, road: impl Fn(f64) -> f64) -> State {
    for i in 0..steps {
        let t = f64::from(i) * dt;
        let t_end = f64::from(i + 1) * dt;
        s = step_rk4(p, &s, dt, [road(t), road(t + 0.5 * dt), road(t_end)]).unwrap();
    }
    s
}

#[test]
fn static_equilibrium_is_exact() {
    let p = Params::default();
    let s = simulate(&p, State::default(), 0.001, 10_000, |_| 0.0);
    assert_eq!(s, State::default());
    let out = observe(&p, &s, 0.0).unwrap();
    close(out.tire_fz_n, 3334.261, 1e-9);
    assert_eq!(out.body_az_mps2, 0.0);
    assert_eq!(out.wheel_az_mps2, 0.0);
    assert_eq!(out.susp_compression_m, 0.0);
}

#[test]
fn one_centimetre_step_settles_on_new_height() {
    let p = Params::default();
    let first = observe(&p, &State::default(), 0.01).unwrap();
    close(first.tire_fz_n, 3334.261 + 2000.0, 1e-9);
    close(first.wheel_az_mps2, 50.0, 1e-9);
    assert_eq!(first.body_az_mps2, 0.0);

    let s = simulate(&p, State::default(), 0.001, 20_000, |_| 0.01);
    close(s.body_z_m, 0.01, 1e-10);
    close(s.wheel_z_m, 0.01, 1e-10);
    close(observe(&p, &s, 0.01).unwrap().tire_fz_n, 3334.261, 1e-5);
}

#[test]
fn suspension_forces_have_correct_sign_and_balance() {
    let p = Params::default();
    let s = State {
        wheel_z_m: 0.002,
        wheel_vz_mps: 0.1,
        ..State::default()
    };
    // Road follows the wheel, so only the suspension acts: 40 N + 150 N.
    let out = observe(&p, &s, 0.002).unwrap();
    close(out.susp_compression_m, 0.002, 1e-15);
    close(out.body_az_mps2, 190.0 / 300.0, 1e-12);
    close(out.wheel_az_mps2, -190.0 / 40.0, 1e-10);
}

#[test]
fn airborne_vehicle_has_no_tension_and_falls_with_gravity() {
    let p = Params::default();
    let road = -0.1;
    let mut s = State::default();
    let mut airborne_steps = 0;
    for _ in 0..20_000 {
        let out = observe(&p, &s, road).unwrap();
        assert!(out.tire_fz_n >= 0.0);
        if out.tire_fz_n == 0.0 {
            airborne_steps += 1;
            let mean_az = (p.sprung_mass_kg * out.body_az_mps2
                + p.unsprung_mass_kg * out.wheel_az_mps2)
                / (p.sprung_mass_kg + p.unsprung_mass_kg);
            close(mean_az, -G, 1e-10);
        }
        s = step_rk4(&p, &s, 0.001, [road; 3]).unwrap();
    }
    assert!(airborne_steps > 10, "airborne for {airborne_steps} steps");
    // Contact is recovered and the car settles at the lower road.
    close(s.body_z_m, road, 1e-9);
    close(s.wheel_z_m, road, 1e-9);
    close(observe(&p, &s, road).unwrap().tire_fz_n, 3334.261, 1e-4);
}

#[test]
fn smooth_contact_converges_at_fourth_order() {
    let p = Params::default();
    let road = |t: f64| 0.0025 * (1.0 - (TAU * 2.0 * t).cos());
    let run = |steps: u32| {
        let dt = 1.0 / f64::from(steps);
        let mut s = State::default();
        for i in 0..steps {
            let t = f64::from(i) * dt;
            assert!(observe(&p, &s, road(t)).unwrap().tire_fz_n > 0.0);
            s = step_rk4(&p, &s, dt, [road(t), road(t + 0.5 * dt), road(t + dt)]).unwrap();
        }
        s
    };
    let reference = run(12_800);
    let error = |steps| {
        let s = run(steps);
        [
            s.body_z_m - reference.body_z_m,
            (s.body_vz_mps - reference.body_vz_mps) / 10.0,
            s.wheel_z_m - reference.wheel_z_m,
            (s.wheel_vz_mps - reference.wheel_vz_mps) / 100.0,
        ]
        .iter()
        .map(|e| e * e)
        .sum::<f64>()
        .sqrt()
    };
    let errors = [error(200), error(400), error(800)];
    for pair in errors.windows(2) {
        let order = (pair[0] / pair[1]).log2();
        assert!((3.7..4.3).contains(&order), "order {order}, {errors:?}");
    }
}

#[test]
fn undamped_contact_conserves_energy() {
    let p = Params {
        damper_n_s_m: 0.0,
        ..Params::default()
    };
    let energy = |s: &State| {
        0.5 * (p.sprung_mass_kg * s.body_vz_mps.powi(2)
            + p.unsprung_mass_kg * s.wheel_vz_mps.powi(2)
            + p.spring_n_m * (s.wheel_z_m - s.body_z_m).powi(2)
            + p.tire_n_m * s.wheel_z_m.powi(2))
    };
    let start = State {
        body_z_m: 0.01,
        ..State::default()
    };
    let end = simulate(&p, start, 0.0001, 50_000, |_| 0.0);
    close(energy(&end) / energy(&start), 1.0, 1e-8);
}

#[test]
fn sinusoidal_response_matches_transfer_function() {
    type C = (f64, f64);
    let mul = |a: C, b: C| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let div = |a: C, b: C| {
        let n = b.0 * b.0 + b.1 * b.1;
        ((a.0 * b.0 + a.1 * b.1) / n, (a.1 * b.0 - a.0 * b.1) / n)
    };
    let p = Params::default();
    let amplitude = 0.002;
    for hz in [1.0, 4.0, 10.0] {
        let w = TAU * hz;
        let q = (p.spring_n_m, w * p.damper_n_s_m);
        let a = (q.0 - p.sprung_mass_kg * w * w, q.1);
        let b = (q.0 + p.tire_n_m - p.unsprung_mass_kg * w * w, q.1);
        let (ab, qq) = (mul(a, b), mul(q, q));
        let det = (ab.0 - qq.0, ab.1 - qq.1);
        let body = div((p.tire_n_m * q.0, p.tire_n_m * q.1), det);
        let wheel = div((p.tire_n_m * a.0, p.tire_n_m * a.1), det);

        // 20 s is an integer number of periods, so the phase is zero:
        // z = amplitude * Im(H), v = amplitude * w * Re(H).
        let s = simulate(&p, State::default(), 0.0005, 40_000, |t| {
            amplitude * (w * t).sin()
        });
        close(s.body_z_m, amplitude * body.1, 1e-8);
        close(s.body_vz_mps, amplitude * w * body.0, 1e-6);
        close(s.wheel_z_m, amplitude * wheel.1, 1e-8);
        close(s.wheel_vz_mps, amplitude * w * wheel.0, 1e-6);
    }
}

#[test]
fn invalid_parameters_are_rejected() {
    type Setter = fn(&mut Params, f64);
    let set: [(&str, Setter); 5] = [
        ("sprung_mass_kg", |p, v| p.sprung_mass_kg = v),
        ("unsprung_mass_kg", |p, v| p.unsprung_mass_kg = v),
        ("spring_n_m", |p, v| p.spring_n_m = v),
        ("damper_n_s_m", |p, v| p.damper_n_s_m = v),
        ("tire_n_m", |p, v| p.tire_n_m = v),
    ];
    for (expected, apply) in set {
        for value in [-1.0, f64::NAN, f64::INFINITY] {
            let mut p = Params::default();
            apply(&mut p, value);
            assert!(matches!(
                p.validate(),
                Err(Error::InvalidParameter { name, .. }) if name == expected
            ));
            assert!(observe(&p, &State::default(), 0.0).is_err());
            assert!(step_rk4(&p, &State::default(), 0.001, [0.0; 3]).is_err());
        }
        let mut p = Params::default();
        apply(&mut p, 0.0);
        assert_eq!(p.validate().is_ok(), expected == "damper_n_s_m");
    }
}

#[test]
fn non_finite_inputs_and_overflow_are_rejected() {
    let p = Params::default();
    let bad = State {
        wheel_vz_mps: f64::NAN,
        ..State::default()
    };
    let state_error = Error::NonFiniteInput { name: "state" };
    assert_eq!(observe(&p, &bad, 0.0), Err(state_error));
    assert_eq!(step_rk4(&p, &bad, 0.001, [0.0; 3]), Err(state_error));
    assert_eq!(
        observe(&p, &State::default(), f64::NAN),
        Err(Error::NonFiniteInput { name: "road_z_m" })
    );
    for i in 0..3 {
        let mut road = [0.0; 3];
        road[i] = f64::NAN;
        assert_eq!(
            step_rk4(&p, &State::default(), 0.001, road),
            Err(Error::NonFiniteInput { name: "road_m" })
        );
    }
    let huge = State {
        body_z_m: f64::MAX,
        ..State::default()
    };
    assert_eq!(observe(&p, &huge, 0.0), Err(Error::NonFiniteResult));
    assert_eq!(
        step_rk4(&p, &huge, 0.001, [0.0; 3]),
        Err(Error::NonFiniteResult)
    );
}

#[test]
fn invalid_and_unstable_time_steps_are_rejected() {
    let p = Params::default();
    let s = State::default();
    for dt in [0.0, -0.001, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            step_rk4(&p, &s, dt, [0.0; 3]),
            Err(Error::InvalidTimeStep { .. })
        ));
    }
    let limit = p.max_stable_dt_s().unwrap();
    assert!(matches!(
        step_rk4(&p, &s, limit * 1.001, [0.0; 3]),
        Err(Error::UnstableTimeStep { .. })
    ));

    // At the accepted limit a disturbance decays, for soft and heavy damping.
    for damper_n_s_m in [500.0, 1_500.0, 10_000.0] {
        let p = Params {
            damper_n_s_m,
            ..Params::default()
        };
        let start = State {
            body_z_m: 0.01,
            wheel_z_m: -0.005,
            ..State::default()
        };
        let end = simulate(&p, start, p.max_stable_dt_s().unwrap(), 50_000, |_| 0.0);
        close(end.body_z_m, 0.0, 1e-9);
        close(end.wheel_z_m, 0.0, 1e-9);
    }
}
