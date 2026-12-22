//! The whole car with the transient tire and the nonlinear suspension.
mod common;
use common::*;
use vms_vehicle::{idx::*, ports::Commands, profile::Profile, *};

fn car() -> Params {
    Params {
        tire: Some([Tire::default(); 2]),
        suspension: Some([Suspension::default(); 2]),
        ..Params::default()
    }
}

fn total_mass(v: &Params) -> f64 {
    v.sprung_mass_kg + 4.0 * v.unsprung_mass_kg
}

/// Largest difference in m, rad, m/s and rad/s, wheel spins as rim speed.
fn gap(a: &State, b: &State) -> f64 {
    (0..36)
        .filter(|i| !(WHEEL_ANGLE..WHEEL_ANGLE + 4).contains(i))
        .map(|i| {
            let scale = if (SPIN..SPIN + 4).contains(&i) {
                0.32
            } else {
                1.0
            };
            (a[i] - b[i]).abs() * scale
        })
        .fold(0.0, f64::max)
}

fn maneuver() -> Input {
    let mut input = Input {
        speed_kmh: 50.0,
        ..Input::default()
    };
    input.road = Road {
        track: Track::Left,
        front_distance_m: 5.0,
        height_m: 0.02,
        length_m: 3.0,
    };
    input.controls = Controls {
        front_steer_deg: 3.0,
        rear_steer_deg: -0.5,
        rear_drive_nm: 150.0,
        start_s: 0.1,
        ..Controls::default()
    };
    input
}

fn stop() -> Input {
    let mut input = flat(50.0);
    input.controls.brake_nm = 3000.0;
    input.controls.ramp_s = 0.1;
    input
}

/// Lifts wheels while braking and steering.
fn jump() -> Input {
    let mut input = flat(60.0);
    input.road = Road {
        track: Track::Left,
        front_distance_m: 5.0,
        height_m: 0.1,
        length_m: 1.0,
    };
    input.controls.front_steer_deg = 4.0;
    input.controls.brake_nm = 900.0;
    input.controls.ramp_s = 0.1;
    input
}

#[test]
fn brush_model_never_touches_the_tire_states() {
    let end = run(&Params::default(), &jump(), 1000, 1.0);
    assert_eq!(end[TIRE_UX..], [0.0; 8]);
}

#[test]
fn rest_is_exact_and_coasting_matches_rolling_resistance() {
    let v = car();
    let end = run(&v, &flat(0.0), 1000, 2.0);
    assert!(end.iter().all(|x| x.abs() < 1e-9), "{end:?}");
    let input = flat(60.0);
    let end = run(&v, &input, 1000, 3.0);
    let o = observe(&v, &input, 3.0, &end);
    let mass = total_mass(&v);
    let inertia = mass + 4.0 * v.wheel_spin_inertia_kg_m2 / v.wheel_radius_m.powi(2);
    let coefficient = 0.010 + 1e-9 * end[VX].powi(4);
    let expected = -coefficient * mass * GRAVITY / inertia;
    close("coasting", o.body_ax_mps2, expected, 0.01 * expected.abs());
}

#[test]
fn error_falls_with_the_square_of_the_step() {
    let v = car();
    let reference = run(&v, &maneuver(), 25, 1.0);
    let errors = [1000, 500, 250].map(|us| gap(&run(&v, &maneuver(), us, 1.0), &reference));
    println!("maneuver errors at 1000, 500, 250 us: {errors:?}");
    assert!(errors[0] < 2e-3);
    assert!(
        errors[0] / errors[1] > 3.0 && errors[1] / errors[2] > 3.0,
        "{errors:?}"
    );
}

#[test]
fn default_step_converges_to_rk4_in_hard_events() {
    let v = car();
    for (name, input, seconds, bound) in [
        ("maneuver", maneuver(), 1.0, 2e-3),
        ("bump", Input::default(), 1.5, 2e-2),
        ("stop", stop(), 1.0, 2e-2),
        ("rest", stop(), 3.0, 2e-2),
        ("jump", jump(), 1.5, 5e-2),
    ] {
        validate_rk4(&v, &input, 1000).unwrap();
        let mut reference = initial(&v, &input);
        for n in 0..(seconds * 1000.0) as u32 {
            step_rk4(&v, &input, f64::from(n) * 1e-3, 1e-3, &mut reference);
        }
        let errors = [1000, 500, 250].map(|us| gap(&run(&v, &input, us, seconds), &reference));
        println!("{name} against RK4 at 1000, 500, 250 us: {errors:?}");
        assert!(
            errors[0] < bound && errors[2] < 0.5 * errors[0],
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn hard_braking_stops_and_holds_without_creeping() {
    let v = car();
    let mut stopped = None;
    let end = run_with(&v, &stop(), 1000, 6.0, |t, s| {
        if stopped.is_none() && s[VX] < 0.05 {
            stopped = Some((t, s[X]));
        }
    });
    let (time, distance) = stopped.expect("the car must stop");
    let speed = 50.0_f64 / 3.6;
    let friction = speed * speed / (2.0 * distance * GRAVITY);
    println!("stops after {time:.3} s, {distance:.3} m, mean friction {friction:.3}");
    assert!((0.6..1.05).contains(&friction));
    for i in [VX, VY, R, SPIN, SPIN + 3] {
        close("holds", end[i], 0.0, 1e-3);
    }
}

/// A 5 percent grade under all four wheels.
#[test]
fn braked_car_holds_on_a_grade() {
    let mut nodes = vec![[0.0; 4]];
    nodes.extend((1..7).map(|i| {
        let z = 0.05 * f64::from(i - 1) + 0.025;
        [z, 0.05, z, 0.05]
    }));
    nodes.push([0.3, 0.0, 0.3, 0.0]);
    let grade = Profile::from_nodes(1.0, nodes).unwrap();
    let v = car();
    let input = flat(0.0);
    let env = Environment {
        profile: Some(&grade),
        commands: Some(Commands {
            brake_nm: [3000.0; 4],
            ..Commands::default()
        }),
        ..Environment::default()
    };
    let mut s = initial(&v, &input);
    // Front axle at 5 m, rear axle at 2.2 m, both on the uniform grade.
    s[X] = 5.0;
    for (i, d) in [5.0, 5.0, 2.2, 2.2].into_iter().enumerate() {
        s[WHEEL_Z + i] = grade.sample(d, true).0;
    }
    s[PITCH] = -0.05;
    s[Z] = s[WHEEL_Z] - 1.2 * 0.05;
    let mut run = |from: u32, to: u32| {
        for n in from..to {
            step_with(&v, &input, f64::from(n) * 1e-3, 1e-3, &mut s, env);
            check_state(&s).unwrap();
        }
        (s[X], observe_with(&v, &input, 0.0, &s, env))
    };
    let (start, _) = run(0, 4000);
    let (end, o) = run(4000, 14_000);
    let weight = total_mass(&v) * GRAVITY;
    close(
        "grade force",
        o.tire_fx_n.iter().sum(),
        0.05 * weight,
        0.01 * weight,
    );
    // The brake torque is proportional to spin near rest, which sets the creep.
    let torque = 0.05 * weight * v.wheel_radius_m / 4.0;
    let creep = torque / (3000.0 / BRAKE_SPIN) * v.wheel_radius_m;
    let speed = (start - end) / 10.0;
    println!("creep {speed:e} m/s, {creep:e} from the brake alone");
    assert!(speed > 0.0 && speed < 1.5 * creep, "{speed} {creep}");
}

#[test]
fn mirrored_inputs_give_mirrored_motion() {
    let v = car();
    let left = jump();
    let mut right = left;
    right.road.track = Track::Right;
    right.controls.front_steer_deg *= -1.0;
    let (a, b) = (run(&v, &left, 1000, 1.5), run(&v, &right, 1000, 1.5));
    for i in 0..6 {
        let sign = if [Y, ROLL, YAW].contains(&i) {
            -1.0
        } else {
            1.0
        };
        close("pose", b[i], sign * a[i], 1e-7);
    }
    for i in 0..4 {
        close("ux", b[TIRE_UX + i], a[TIRE_UX + (i ^ 1)], 1e-8);
        close("uy", b[TIRE_UY + i], -a[TIRE_UY + (i ^ 1)], 1e-8);
    }
}

#[test]
fn anti_roll_bar_reduces_roll_and_moves_load_to_its_axle() {
    let turn = |front: f64, rear: f64| {
        let mut v = car();
        let axles = v.suspension.as_mut().unwrap();
        axles[0].anti_roll_n_per_m = front;
        axles[1].anti_roll_n_per_m = rear;
        let mut input = flat(50.0);
        input.controls.front_steer_deg = 2.0;
        let end = run(&v, &input, 1000, 5.0);
        let o = observe(&v, &input, 5.0, &end);
        (
            end[ROLL],
            o.tire_fz_n[1] - o.tire_fz_n[0],
            o.tire_fz_n[3] - o.tire_fz_n[2],
        )
    };
    let (none, front) = (turn(0.0, 0.0), turn(15_000.0, 0.0));
    assert!(front.0 < 0.9 * none.0, "{none:?} {front:?}");
    assert!(front.1 > none.1 && front.2 < none.2, "{none:?} {front:?}");
}

#[test]
fn external_inputs_replace_the_built_in_ones() {
    for v in [Params::default(), car()] {
        let input = jump();
        let mut ramped = input;
        ramped.controls.start_s = 0.0;
        let steer = 4.0_f64.to_radians();
        let direct = Environment {
            commands: Some(Commands {
                steer_rad: [steer, steer, 0.0, 0.0],
                drive_nm: [0.0; 4],
                brake_nm: [900.0; 4],
            }),
            ..Environment::default()
        };
        let mut a = initial(&v, &input);
        let mut b = a;
        for n in 0..500 {
            // The ramp is complete at this time.
            step(&v, &ramped, 10.0 + f64::from(n) * 1e-3, 1e-3, &mut a);
            step_with(&v, &flat(60.0), 0.0, 1e-3, &mut b, direct);
            if a[X] > 5.0 {
                break;
            }
        }
        assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits));

        let s = initial(&v, &flat(30.0));
        let plates = Environment {
            road_m: Some([0.01, 0.0, 0.0, -0.01]),
            actuator_n: [100.0, 0.0, -50.0, 0.0],
            ..Environment::default()
        };
        let o = observe_with(&v, &flat(30.0), 0.0, &s, plates);
        let base = observe(&v, &flat(30.0), 0.0, &s);
        for (i, (load, force)) in [(2100.0, 100.0), (0.0, 0.0), (0.0, -50.0), (-2100.0, 0.0)]
            .into_iter()
            .enumerate()
        {
            close("plate", o.tire_fz_n[i] - base.tire_fz_n[i], load, 1e-9);
            close(
                "actuator",
                o.suspension_n[i] - base.suspension_n[i],
                force,
                1e-9,
            );
        }
        close("az", o.body_az_mps2, 50.0 / v.sprung_mass_kg, 1e-12);
    }
}

/// State after 1.2 s, or the first time outside the model range; panics on a
/// non-finite state.
fn outcome(v: &Params, input: &Input, step_us: u32) -> Result<State, f64> {
    let dt = f64::from(step_us) * 1e-6;
    let mut s = initial(v, input);
    for n in 0..1_200_000 / step_us {
        step(v, input, f64::from(n) * dt, dt, &mut s);
        assert!(s.iter().all(|x| x.is_finite()), "{input:?} {v:?}");
        if check_state(&s).is_err() {
            return Err(f64::from(n + 1) * dt);
        }
    }
    Ok(s)
}

#[test]
fn corner_cases_leave_the_range_only_physically() {
    let (mut cases, mut exits, mut worst) = (0, 0, 0.0_f64);
    for speed in [0.0, 1.0, 20.0, 120.0, 250.0] {
        for mu in [0.05, 1.0, 1.5] {
            for steer in [0.0, 5.0, -45.0] {
                for (drive, brake) in [(0.0, 0.0), (0.0, 6000.0), (3000.0, 0.0), (-1000.0, 500.0)] {
                    let v = Params { mu, ..car() };
                    let mut input = flat(speed);
                    input.road = Road {
                        track: Track::Left,
                        front_distance_m: 0.5,
                        ..Road::default()
                    };
                    input.controls.front_steer_deg = steer;
                    input.controls.rear_drive_nm = drive;
                    input.controls.brake_nm = brake;
                    input.controls.ramp_s = 0.01;
                    validate(&v, &input, 1000).unwrap();
                    cases += 1;
                    if let Err(coarse) = outcome(&v, &input, 1000) {
                        let fine = outcome(&v, &input, 125).err();
                        let gap = fine.map_or(f64::INFINITY, |fine| (fine - coarse).abs());
                        worst = worst.max(gap);
                        exits += 1;
                        assert!(gap < 0.03, "{coarse} {fine:?} {v:?} {input:?}");
                    }
                }
            }
        }
    }
    println!("{cases} cases, {exits} left the range, exit times agree within {worst} s");
}

/// Fitted coefficients can be far from the defaults, so sample them widely.
#[test]
fn random_accepted_coefficients_do_not_diverge_numerically() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut near = |value: f64, factor: f64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        value * factor.powf(2.0 * (seed >> 11) as f64 / (1_u64 << 53) as f64 - 1.0)
    };
    let (mut accepted, mut exits, mut worst, mut change) = (0, 0, 0.0_f64, 0.0_f64);
    for _ in 0..400 {
        let mut v = car();
        v.mu = near(0.6, 2.5);
        v.wheel_spin_inertia_kg_m2 = near(1.2, 2.0);
        for t in v.tire.as_mut().unwrap() {
            t.stiffness_x = near(22.0, 2.5);
            t.stiffness_y = near(18.0, 2.5);
            t.carcass_x_n_per_m = near(3e5, 4.0);
            t.carcass_y_n_per_m = near(1.5e5, 4.0);
            t.damping_x_n_s_per_m = near(1000.0, 4.0);
            t.damping_y_n_s_per_m = near(1500.0, 4.0);
            t.shape_x = near(1.4, 1.35);
            t.shape_y = near(1.4, 1.35);
            t.low_speed_mps = near(0.02, 10.0);
        }
        for u in v.suspension.as_mut().unwrap() {
            u.compression_low_n_s_per_m = near(2200.0, 2.0);
            u.rebound_low_n_s_per_m = near(3600.0, 2.0);
            u.bump_stop_n_per_m = near(2e5, 4.0);
            u.bump_gap_m = near(0.04, 2.0);
            u.stop_damping_s_per_m = near(0.3, 3.0);
            u.anti_roll_n_per_m = near(8000.0, 3.0);
        }
        let mut input = jump();
        input.speed_kmh = near(40.0, 4.0);
        input.road.length_m = 2.0;
        input.road.front_distance_m = 1.0;
        input.controls.front_steer_deg = near(4.0, 3.0);
        input.controls.brake_nm = near(1200.0, 4.0);
        if validate(&v, &input, 1000).is_err() {
            continue;
        }
        accepted += 1;
        match (outcome(&v, &input, 1000), outcome(&v, &input, 125)) {
            (Ok(coarse), Ok(fine)) => {
                let gap = gap(&coarse, &fine);
                change = change.max(gap);
                assert!(gap < 0.1, "{gap} {v:?} {input:?}");
            }
            (Err(coarse), Err(fine)) => {
                exits += 1;
                worst = worst.max((fine - coarse).abs());
                assert!(worst < 0.05, "{coarse} {fine}: {v:?} {input:?}");
            }
            (coarse, fine) => panic!("{coarse:?} {fine:?}: {v:?} {input:?}"),
        }
    }
    println!(
        "random cases: {accepted} accepted, {exits} left the range, gap {worst} s, end states within {change}"
    );
    assert!(accepted > 100);
}

#[test]
fn unusable_coefficients_are_named() {
    let input = Input::default();
    let reject = |change: fn(&mut Tire, &mut Suspension), word: &str| {
        let mut v = car();
        change(
            &mut v.tire.as_mut().unwrap()[1],
            &mut v.suspension.as_mut().unwrap()[1],
        );
        let message = validate(&v, &input, 1000).unwrap_err();
        assert!(message.contains(word), "{message} should mention {word}");
    };
    validate(&car(), &input, 1000).unwrap();
    reject(|t, _| t.shape_x = 2.0, "rear tire shape_x");
    reject(|t, _| t.peak_y = f64::NAN, "rear tire peak_y");
    reject(|t, _| t.carcass_y_n_per_m = 1e4, "too soft");
    reject(|t, _| t.damping_y_n_s_per_m = 1e5, "carcass damping");
    reject(|_, u| u.stop_blend_m = 0.0, "rear suspension stop_blend_m");
    reject(
        |_, u| {
            (u.bump_stop_n_per_m, u.stop_damping_s_per_m) = (5e6, 0.0);
            u.anti_roll_n_per_m = 1e6;
        },
        "wheel hop",
    );
    reject(|_, u| u.rebound_low_n_s_per_m = 5e4, "damping");
    let mut light = car();
    light.yaw_inertia_kg_m2 = 500.0;
    light.tire.as_mut().unwrap()[0].carcass_x_n_per_m = 1e7;
    let message = validate(&light, &input, 1000).unwrap_err();
    assert!(message.contains("carcass stiffness"), "{message}");
    let mut fast = flat(200.0);
    fast.controls.brake_nm = 100.0;
    let message = validate_rk4(&car(), &fast, 1000).unwrap_err();
    assert!(message.contains("tire relaxation"), "{message}");
}
