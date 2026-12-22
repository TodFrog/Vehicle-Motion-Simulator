mod common;
use common::*;
use vms_vehicle::{idx::*, *};

const V: fn() -> Params = Params::default;

fn total_mass(v: &Params) -> f64 {
    v.sprung_mass_kg + 4.0 * v.unsprung_mass_kg
}

#[test]
fn rest_and_free_rolling_stay_exact() {
    for speed in [0.0, 30.0, 200.0] {
        let end = run(&V(), &flat(speed), 1000, 3.0);
        let mut expected = initial(&V(), &flat(speed));
        expected[X] = speed / 3.6 * 3.0;
        for i in 0..4 {
            expected[WHEEL_ANGLE + i] = expected[X] / V().wheel_radius_m;
        }
        for i in 0..28 {
            close(&format!("state {i} at {speed}"), end[i], expected[i], 1e-8);
        }
        let o = observe(&V(), &flat(speed), 3.0, &end);
        close(
            "weight",
            o.tire_fz_n.iter().sum(),
            total_mass(&V()) * GRAVITY,
            1e-6,
        );
        close(
            "front load",
            o.tire_fz_n[0],
            (660.0 * 1.6 / 2.8 + 40.0) * GRAVITY,
            1e-6,
        );
    }
}

#[test]
fn a_full_width_bump_is_symmetric_and_settles() {
    let input = Input::default();
    let (mut front_peak, mut rear_peak) = ((0.0, 0.0), (0.0, 0.0));
    let end = run_with(&V(), &input, 1000, 6.0, |t, s| {
        for i in [Y, ROLL, YAW, VY, P, R] {
            close(&format!("lateral state {i}"), s[i], 0.0, 1e-10);
        }
        for i in [WHEEL_Z, WHEEL_Z + 2, SPIN, SPIN + 2] {
            close("left and right wheel", s[i], s[i + 1], 1e-10);
        }
        let o = observe(&V(), &input, t, s);
        if o.road_m[0] > front_peak.1 {
            front_peak = (t, o.road_m[0])
        }
        if o.road_m[2] > rear_peak.1 {
            rear_peak = (t, o.road_m[2])
        }
    });
    close("height", front_peak.1, 0.05, 1e-5);
    close("front time", front_peak.0, 5.5 / (30.0 / 3.6), 0.003);
    close(
        "wheelbase delay",
        rear_peak.0 - front_peak.0,
        2.8 / (30.0 / 3.6),
        0.003,
    );
    for i in [Z, PITCH, WHEEL_Z, VZ, Q] {
        close("settled", end[i], 0.0, 2e-4);
    }
    assert!(
        end[VX] < 30.0 / 3.6 && end[VX] > 8.0,
        "bump should cost little speed: {}",
        end[VX]
    );
}

#[test]
fn one_sided_bumps_mirror_each_other() {
    let mut left = Input::default();
    left.road.track = Track::Left;
    let mut right = left;
    right.road.track = Track::Right;
    let mut a = Vec::new();
    let mut first_roll = None;
    run_with(&V(), &left, 1000, 3.0, |_, s| {
        a.push(*s);
        if first_roll.is_none() && s[ROLL].abs() > 1e-3 {
            first_roll = Some(s[ROLL])
        }
    });
    assert!(
        first_roll.unwrap() > 0.0,
        "a left bump must lift the left side"
    );
    let mut n = 0;
    run_with(&V(), &right, 1000, 3.0, |_, s| {
        let m = &a[n];
        n += 1;
        for i in 0..6 {
            let sign = if [Y, ROLL, YAW].contains(&i) {
                -1.0
            } else {
                1.0
            };
            close("mirrored pose", s[i], sign * m[i], 1e-9);
        }
        for base in [WHEEL_Z, SPIN] {
            for i in 0..4 {
                close("mirrored wheel", s[base + i], m[base + (i ^ 1)], 1e-8);
            }
        }
    });
}

#[test]
fn steady_turn_matches_the_linear_bicycle_and_roll_formulas() {
    let v = V();
    let mut input = flat(50.0);
    input.controls.front_steer_deg = 0.5;
    let end = run(&v, &input, 1000, 8.0);
    let o = observe(&v, &input, 8.0, &end);
    let speed = end[VX];
    let wheelbase = v.a_m + v.b_m;
    let understeer = (1.0 / v.front_cornering_stiffness_per_load
        - 1.0 / v.rear_cornering_stiffness_per_load)
        / GRAVITY;
    let expected = speed * 0.5_f64.to_radians() / (wheelbase + understeer * speed * speed);
    close("yaw rate", end[R], expected, 0.01 * expected);
    close("lateral acceleration", o.body_ay_mps2, speed * end[R], 0.01);
    // Roll: tire and suspension springs in series against overturning.
    let ay = o.body_ay_mps2;
    let lever = v.cg_height_m - v.wheel_radius_m;
    let series = v.spring_n_per_m * v.tire_n_per_m / (v.spring_n_per_m + v.tire_n_per_m);
    let arm = lever * v.sprung_mass_kg + v.wheel_radius_m * total_mass(&v);
    let roll = arm * ay / (series * v.track_m * v.track_m - arm * GRAVITY);
    assert!(end[ROLL] > 0.0, "a left turn must lean right");
    close("roll", end[ROLL], roll, 0.005 * roll);
    let transfer = o.tire_fz_n[1] + o.tire_fz_n[3] - o.tire_fz_n[0] - o.tire_fz_n[2];
    let overturning = arm * ay + total_mass(&v) * GRAVITY * v.cg_height_m * end[ROLL]
        - 4.0 * v.unsprung_mass_kg * GRAVITY * lever * end[ROLL];
    close(
        "load transfer",
        transfer * 0.5 * v.track_m,
        overturning,
        0.01 * overturning,
    );
}

#[test]
fn steering_signs_and_four_wheel_steering() {
    let turn = |front: f64, rear: f64| {
        let mut input = flat(40.0);
        input.controls.front_steer_deg = front;
        input.controls.rear_steer_deg = rear;
        run(&V(), &input, 1000, 3.0)
    };
    let left = turn(2.0, 0.0);
    let right = turn(-2.0, 0.0);
    assert!(left[R] > 0.0 && left[Y] > 0.0 && left[YAW] > 0.0);
    for i in [Y, YAW, VY, R, ROLL] {
        close("mirrored turn", left[i], -right[i], 1e-8);
    }
    assert!(
        turn(0.0, 2.0)[R] < 0.0,
        "left rear steer turns the car right"
    );
    assert!(
        turn(2.0, -2.0)[R] > 1.5 * left[R],
        "opposite rear steer tightens the turn"
    );
    let crab = turn(2.0, 2.0);
    assert!(
        crab[Y] > 0.5 && crab[R].abs() < 0.2 * left[R],
        "equal steer moves sideways"
    );
}

#[test]
fn drive_and_brake_match_effective_mass_and_load_transfer() {
    let v = V();
    let inertia = total_mass(&v) + 4.0 * v.wheel_spin_inertia_kg_m2 / v.wheel_radius_m.powi(2);
    for (front, rear, brake, force) in [
        (200.0, 0.0, 0.0, 400.0),
        (0.0, 200.0, 0.0, 400.0),
        (0.0, 0.0, 200.0, -800.0),
    ] {
        let mut input = flat(60.0);
        input.controls.front_drive_nm = front;
        input.controls.rear_drive_nm = rear;
        input.controls.brake_nm = brake;
        let end = run(&v, &input, 1000, 2.5);
        let o = observe(&v, &input, 2.5, &end);
        let expected = force / v.wheel_radius_m / inertia;
        close(
            "acceleration",
            o.body_ax_mps2,
            expected,
            0.02 * expected.abs(),
        );
        // Positive pitch is nose down, as in braking.
        assert!(end[PITCH] * force < 0.0);
        let lever = v.cg_height_m - v.wheel_radius_m;
        let arm = lever * v.sprung_mass_kg + v.wheel_radius_m * total_mass(&v);
        let spin = 4.0 * v.wheel_spin_inertia_kg_m2 / v.wheel_radius_m;
        let static_front = 2.0 * (660.0 * 1.6 / 2.8 + 40.0) * GRAVITY;
        let gain = o.tire_fz_n[0] + o.tire_fz_n[1] - static_front;
        let overturning =
            -(arm + spin) * o.body_ax_mps2 + lever * v.sprung_mass_kg * GRAVITY * end[PITCH];
        close(
            "front load gain",
            gain * (v.a_m + v.b_m),
            overturning,
            0.02 * overturning.abs(),
        );
    }
}

#[test]
fn hard_braking_locks_stops_and_holds() {
    let v = V();
    let mut input = flat(50.0);
    input.controls.brake_nm = 3000.0;
    input.controls.ramp_s = 0.1;
    let mut stop = None;
    let end = run_with(&v, &input, 1000, 5.0, |t, s| {
        let o = observe(&v, &input, t, s);
        assert!(
            o.body_ax_mps2.abs() < 1.15 * v.mu * GRAVITY,
            "{}",
            o.body_ax_mps2
        );
        if stop.is_some_and(|(since, _)| t > since + 0.1) {
            // The body rocks back on locked wheels; the contacts must not move.
            for i in 0..4 {
                let slide = s[VX] - v.cg_height_m * s[Q];
                close("contact speed", slide, 0.0, 0.02);
                close("wheel turns with the body", s[SPIN + i], s[Q], 0.1);
            }
        }
        if stop.is_none() && s[VX] < 0.05 {
            stop = Some((t, s[X]))
        }
    });
    let ideal = (50.0_f64 / 3.6).powi(2) / (2.0 * v.mu * GRAVITY);
    let distance = stop.expect("the car must stop").1;
    assert!(
        distance > ideal && distance < 1.2 * ideal,
        "{distance} against {ideal}"
    );
    close("holds", end[VX], 0.0, 1e-3);
    for i in 0..4 {
        close("locked", end[SPIN + i], 0.0, 1e-2)
    }
}

#[test]
fn contact_is_unilateral_and_friction_is_bounded() {
    let v = V();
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
    let mut airborne = 0;
    run_with(&v, &input, 500, 2.0, |t, s| {
        let o = observe(&v, &input, t, s);
        for i in 0..4 {
            assert!(o.tire_fz_n[i] >= 0.0);
            let force = o.tire_fx_n[i].hypot(o.tire_fy_n[i]);
            assert!(force <= v.mu * o.tire_fz_n[i] * (1.0 + 1e-12) + 1e-9);
            if o.tire_fz_n[i] == 0.0 {
                airborne += 1;
                assert_eq!(force, 0.0)
            }
        }
    });
    assert!(airborne > 10, "this bump should lift a wheel");
}
