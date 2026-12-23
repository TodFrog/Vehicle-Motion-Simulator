mod common;
use common::*;
use vms_vehicle::{idx::*, *};

fn maneuver() -> Input {
    let mut input = Input {
        speed_kmh: 50.0,
        ..Input::default()
    };
    // Smooth and in contact throughout, so the formal order is observable.
    input.road = Road {
        track: Track::Left,
        front_distance_m: 5.0,
        height_m: 0.02,
        length_m: 3.0,
    };
    input.controls = Controls {
        program: None,
        front_steer_deg: 2.0,
        rear_steer_deg: -0.5,
        front_drive_nm: 0.0,
        rear_drive_nm: 150.0,
        brake_nm: 0.0,
        start_s: 0.1,
        ramp_s: 0.5,
    };
    input
}

/// Pose, velocity and wheel-speed error in units of m, rad, m/s.
fn error(a: &State, b: &State) -> f64 {
    (0..36)
        .filter(|i| !(WHEEL_ANGLE..WHEEL_ANGLE + 4).contains(i))
        .map(|i| (a[i] - b[i]).abs() * if i >= SPIN { 0.32 } else { 1.0 })
        .fold(0.0, f64::max)
}

#[test]
fn error_falls_with_the_square_of_the_step() {
    let v = Params::default();
    let reference = run(&v, &maneuver(), 25, 1.0);
    let errors = [1000, 500, 250].map(|us| error(&run(&v, &maneuver(), us, 1.0), &reference));
    println!("errors at 1000, 500, 250 us: {errors:?}");
    assert!(errors[0] < 1e-3);
    assert!(
        errors[0] / errors[1] > 3.3 && errors[1] / errors[2] > 3.3,
        "{errors:?}"
    );
}

#[test]
fn hard_events_converge_at_supported_steps() {
    let v = Params::default();
    let bump = Input::default();
    let mut stop = flat(50.0);
    stop.controls.brake_nm = 3000.0;
    stop.controls.ramp_s = 0.1;
    for (name, input, seconds, bound) in [("bump", bump, 1.5, 0.02), ("stop", stop, 1.2, 0.02)] {
        let reference = run(&v, &input, 25, seconds);
        let errors = [1000, 500, 250].map(|us| error(&run(&v, &input, us, seconds), &reference));
        println!("{name} errors at 1000, 500, 250 us: {errors:?}");
        assert!(
            errors[0] < bound && errors[2] < 0.5 * errors[0],
            "{name}: {errors:?}"
        );
    }
}

/// Time at which a 1.5 s run leaves the model range; panics on divergence.
fn exit_time(v: &Params, input: &Input, step_us: u32) -> Option<f64> {
    let dt = f64::from(step_us) * 1e-6;
    let mut s = initial(v, input);
    for n in 0..1_500_000 / step_us {
        step(v, input, f64::from(n) * dt, dt, &mut s);
        assert!(s.iter().all(|x| x.is_finite()), "{input:?} {v:?}");
        if check_state(&s).is_err() {
            return Some(f64::from(n + 1) * dt);
        }
    }
    None
}

#[test]
fn accepted_corner_cases_stay_finite_and_bounded() {
    let mut cases = 0;
    let mut left_range = 0;
    let mut worst_gap: f64 = 0.0;
    for speed in [0.0, 1.0, 20.0, 120.0, 250.0] {
        for mu in [0.05, 0.95, 2.0] {
            for steer in [0.0, 5.0, -45.0] {
                for (drive, brake) in [
                    (0.0, 0.0),
                    (0.0, 6_000.0),
                    (3_000.0, 0.0),
                    (-1_000.0, 500.0),
                ] {
                    for slip_speed in [0.9, 3.0] {
                        let v = Params {
                            mu,
                            slip_speed_mps: slip_speed,
                            ..Params::default()
                        };
                        let mut input = Input {
                            speed_kmh: speed,
                            ..Input::default()
                        };
                        input.road.track = Track::Left;
                        input.road.front_distance_m = 0.5;
                        input.controls.front_steer_deg = steer;
                        input.controls.rear_drive_nm = drive;
                        input.controls.brake_nm = brake;
                        input.controls.ramp_s = 0.01;
                        validate(&v, &input, 1000).unwrap();
                        cases += 1;
                        let coarse = exit_time(&v, &input, 1000);
                        if let Some(coarse) = coarse {
                            // A real rollover or wheelspin does not depend on
                            // the step size; a numerical one would.
                            let fine = exit_time(&v, &input, 125);
                            let gap = fine.map_or(f64::INFINITY, |fine| (fine - coarse).abs());
                            worst_gap = worst_gap.max(gap);
                            assert!(gap < 0.02, "{coarse} {fine:?} {v:?} {input:?}");
                            left_range += 1;
                        }
                    }
                }
            }
        }
    }
    println!("{cases} cases, {left_range} left the range, exit times agree within {worst_gap} s");
}

#[test]
fn standstill_is_quiet_at_the_stiffest_accepted_slip_setting() {
    // Lower the regularization speed to just inside the accepted limit.
    let mut v = Params::default();
    while validate(
        &Params {
            slip_speed_mps: v.slip_speed_mps * 0.99,
            ..v
        },
        &flat(0.0),
        1000,
    )
    .is_ok()
    {
        v.slip_speed_mps *= 0.99;
    }
    assert!(v.slip_speed_mps < 1.0);
    let input = flat(0.0);
    let mut s = initial(&v, &input);
    (s[VX], s[VY], s[R], s[P]) = (0.05, 0.05, 0.05, 0.02);
    for n in 0..5000 {
        step(&v, &input, n as f64 * 1e-3, 1e-3, &mut s);
    }
    for i in [VY, R, P, Q, VZ] {
        close("quiet", s[i], 0.0, 1e-6)
    }
}

#[test]
fn identical_inputs_reproduce_identical_bits() {
    let v = Params::default();
    let bits = || run(&v, &maneuver(), 1000, 1.0).map(f64::to_bits);
    assert_eq!(bits(), bits());
}

#[test]
fn default_step_converges_to_independent_rk4() {
    let v = Params::default();
    let mut stop = flat(50.0);
    stop.controls.brake_nm = 3000.0;
    stop.controls.ramp_s = 0.1;
    for (name, input, seconds) in [
        ("maneuver", maneuver(), 1.0),
        ("bump", Input::default(), 1.5),
        ("stop", stop, 3.0),
    ] {
        validate_rk4(&v, &input, 1000).unwrap();
        let mut reference = initial(&v, &input);
        for n in 0..(seconds * 1000.0) as u32 {
            step_rk4(&v, &input, f64::from(n) * 1e-3, 1e-3, &mut reference);
        }
        let errors = [1000, 500, 250].map(|us| error(&run(&v, &input, us, seconds), &reference));
        println!("{name} against RK4 at 1000, 500, 250 us: {errors:?}");
        assert!(
            errors[0] < 2e-3 && errors[2] < errors[0] / 8.0,
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn rk4_is_stable_at_its_stiffest_accepted_brake() {
    let v = Params::default();
    let mut input = Input {
        speed_kmh: 15.0,
        ..Input::default()
    };
    input.controls.ramp_s = 0.1;
    input.controls.start_s = 0.5;
    while validate_rk4(&v, &input, 250).is_ok() {
        input.controls.brake_nm += 100.0;
    }
    input.controls.brake_nm -= 100.0;
    let mut state = initial(&v, &input);
    for n in 0..12_000 {
        step_rk4(&v, &input, f64::from(n) * 2.5e-4, 2.5e-4, &mut state);
        check_state(&state).unwrap();
    }
    println!("stiffest accepted brake: {} N m", input.controls.brake_nm);
    close("stopped", state[VX], 0.0, 5e-3);
    let default = run(&v, &input, 250, 3.0);
    close("same stopping point", default[X], state[X], 2e-3);
}

#[test]
fn heave_relaxation_sets_the_pitch_stability_limit() {
    let tipping = |spring_n_per_m: f64| {
        let v = Params {
            a_m: 0.3,
            b_m: 1.5,
            track_m: 3.0,
            cg_height_m: 1.5,
            slip_speed_mps: 5.0,
            spring_n_per_m,
            ..Params::default()
        };
        let input = flat(0.0);
        let mut s = initial(&v, &input);
        s[PITCH] = 1e-4;
        for n in 0..20_000 {
            step(&v, &input, f64::from(n) * 1e-3, 1e-3, &mut s);
            if check_state(&s).is_err() {
                break;
            }
        }
        (validate(&v, &input, 1000), s[PITCH].abs())
    };
    // Softer than overturning allows, though 2 k (a^2 + b^2) would pass.
    let (verdict, pitch) = tipping(4_000.0);
    assert!(
        verdict.unwrap_err().contains("too soft") && pitch > 0.1,
        "{pitch}"
    );
    // Barely stable: still rejected, because the margin is below 1.5.
    let (verdict, pitch) = tipping(8_000.0);
    assert!(
        verdict.unwrap_err().contains("too soft") && pitch < 1e-4,
        "{pitch}"
    );
    let (verdict, pitch) = tipping(12_000.0);
    assert!(verdict.is_ok() && pitch < 1e-5, "{pitch}");
}

#[test]
fn random_accepted_vehicles_do_not_leave_the_range_numerically() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut uniform = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1_u64 << 53) as f64
    };
    let (mut accepted, mut exits, mut worst) = (0, 0, 0.0_f64);
    for _ in 0..3000 {
        let mut near = |value: f64| value * 4.0_f64.powf(2.0 * uniform() - 1.0);
        let d = Params::default();
        let v = Params {
            a_m: near(d.a_m),
            b_m: near(d.b_m),
            track_m: near(d.track_m),
            cg_height_m: near(d.cg_height_m),
            sprung_mass_kg: near(d.sprung_mass_kg),
            unsprung_mass_kg: near(d.unsprung_mass_kg),
            roll_inertia_kg_m2: near(d.roll_inertia_kg_m2),
            pitch_inertia_kg_m2: near(d.pitch_inertia_kg_m2),
            yaw_inertia_kg_m2: near(d.yaw_inertia_kg_m2),
            wheel_spin_inertia_kg_m2: near(d.wheel_spin_inertia_kg_m2),
            wheel_radius_m: near(d.wheel_radius_m),
            spring_n_per_m: near(d.spring_n_per_m),
            damper_n_s_per_m: near(d.damper_n_s_per_m),
            tire_n_per_m: near(d.tire_n_per_m),
            mu: near(d.mu),
            slip_speed_mps: near(d.slip_speed_mps),
            ..d
        };
        let mut input = Input {
            speed_kmh: near(30.0),
            ..Input::default()
        };
        input.road.track = Track::Left;
        input.road.front_distance_m = 1.0;
        input.controls.front_steer_deg = near(3.0);
        input.controls.brake_nm = near(2_000.0);
        input.controls.ramp_s = 0.05;
        if validate(&v, &input, 1000).is_err() {
            continue;
        }
        accepted += 1;
        if let Some(coarse) = exit_time(&v, &input, 1000) {
            exits += 1;
            let gap = exit_time(&v, &input, 125).map_or(f64::INFINITY, |t| (t - coarse).abs());
            worst = worst.max(gap);
            assert!(gap < 0.05, "gap {gap} at {coarse}: {v:?} {input:?}");
        }
    }
    println!("random cases: {accepted} accepted, {exits} left the range, gap {worst} s");
    assert!(accepted > 100);
}
