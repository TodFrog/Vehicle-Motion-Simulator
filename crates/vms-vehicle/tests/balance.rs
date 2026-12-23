//! Checks the assembled equations against independently written momentum and
//! energy balances of the five rigid bodies.
mod common;
use common::*;
use vms_vehicle::{idx::*, *};

/// Transient tires and nonlinear suspensions that differ between the axles.
fn advanced() -> Params {
    let mut tires = [Tire::default(); 2];
    tires[1].peak_y = 1.2;
    let mut suspensions = [Suspension::default(); 2];
    // Zero gap so that the stops carry load in this test.
    suspensions[0].bump_gap_m = 0.0;
    suspensions[1].rebound_gap_m = 0.0;
    suspensions[1].anti_roll_n_per_m = 5_000.0;
    Params {
        tire: Some(tires),
        suspension: Some(suspensions),
        ..Params::default()
    }
}

/// Rolling resistance moment on each wheel, written out independently.
fn rolling(v: &Params, s: &State, load: &[f64; 4], steer: &[f64; 4]) -> [f64; 4] {
    let lever = v.cg_height_m - v.wheel_radius_m;
    std::array::from_fn(|i| {
        let Some(tires) = &v.tire else { return 0.0 };
        let (x, y) = ([v.a_m, v.a_m, -v.b_m, -v.b_m][i], [0.8, -0.8, 0.8, -0.8][i]);
        let ux = s[VX] - y * s[R] - lever * s[Q];
        let uy = s[VY] + x * s[R] + lever * s[P];
        let speed = ux * steer[i].cos() + uy * steer[i].sin();
        let t = &tires[i / 2];
        let c = t.rolling_constant + t.rolling_quartic_s4_per_m4 * speed.powi(4);
        -c * load[i] * v.wheel_radius_m * s[SPIN + i] / s[SPIN + i].hypot(0.5)
    })
}

fn moving_state() -> State {
    let mut s = initial(&Params::default(), &flat(50.0));
    for (i, value) in [
        (YAW, 2.3),
        (VX, 14.0),
        (VY, -0.4),
        (VZ, 0.1),
        (P, 0.15),
        (Q, -0.12),
        (R, 0.35),
        (Z, 0.004),
        (WHEEL_Z, 0.002),
        (WHEEL_Z + 1, -0.003),
        (WHEEL_Z + 2, 0.001),
        (WHEEL_VZ, 0.2),
        (WHEEL_VZ + 1, -0.1),
        (WHEEL_VZ + 3, 0.15),
        (SPIN, 44.0),
        (SPIN + 1, 42.0),
        (SPIN + 2, 45.0),
        (SPIN + 3, 43.0),
        (TIRE_UX, -0.004),
        (TIRE_UX + 2, 0.003),
        (TIRE_UY, 0.006),
        (TIRE_UY + 1, 0.009),
        (TIRE_UY + 3, -0.002),
    ] {
        s[i] = value;
    }
    s
}

#[test]
fn newton_and_euler_balances_close_for_the_whole_car() {
    for v in [Params::default(), advanced()] {
        assert_newton_and_euler(v);
    }
}

fn assert_newton_and_euler(v: Params) {
    let mut input = flat(50.0);
    input.controls = Controls {
        program: None,
        front_steer_deg: 8.0,
        rear_steer_deg: -5.0,
        front_drive_nm: 300.0,
        rear_drive_nm: -150.0,
        brake_nm: 200.0,
        start_s: 0.0,
        ramp_s: 0.1,
    };
    let mut s = moving_state();
    s[ROLL] = 0.02;
    s[PITCH] = -0.015;
    let d = rates(&v, &input, 1.0, &s);
    let o = observe(&v, &input, 1.0, &s);
    let (h, radius) = (v.cg_height_m, v.wheel_radius_m);
    let lever = h - radius;
    let x = [v.a_m, v.a_m, -v.b_m, -v.b_m];
    let y = [0.8, -0.8, 0.8, -0.8];
    let (ax, ay) = (d[VX] - s[R] * s[VY], d[VY] + s[R] * s[VX]);
    close("observed ax", o.body_ax_mps2, ax, 1e-5);
    close("observed ay", o.body_ay_mps2, ay, 1e-5);
    let mut force = [
        v.sprung_mass_kg * ax,
        v.sprung_mass_kg * ay,
        v.sprung_mass_kg * (d[VZ] + GRAVITY),
    ];
    let mut moment = [
        v.roll_inertia_kg_m2 * d[P],
        v.pitch_inertia_kg_m2 * d[Q],
        v.yaw_inertia_kg_m2 * d[R],
    ];
    let resistance = rolling(&v, &s, &o.tire_fz_n, &o.steer_rad);
    for i in 0..4 {
        let m = v.unsprung_mass_kg;
        let wx = s[VX] - y[i] * s[R] - lever * s[Q];
        let wy = s[VY] + x[i] * s[R] + lever * s[P];
        let a = [
            d[VX] - y[i] * d[R] - lever * d[Q] - s[R] * wy,
            d[VY] + x[i] * d[R] + lever * d[P] + s[R] * wx,
            d[WHEEL_VZ + i] + GRAVITY,
        ];
        let (sin, cos) = o.steer_rad[i].sin_cos();
        let hx = o.tire_fx_n[i] * cos - o.tire_fy_n[i] * sin;
        let hy = o.tire_fx_n[i] * sin + o.tire_fy_n[i] * cos;
        for (sum, term) in
            force
                .iter_mut()
                .zip([m * a[0] - hx, m * a[1] - hy, m * a[2] - o.tire_fz_n[i]])
        {
            *sum += term;
        }
        // Moments about the sprung centre of gravity; levers shift with lean.
        let spin = v.wheel_spin_inertia_kg_m2 * d[SPIN + i] - resistance[i];
        moment[0] += (y[i] + lever * s[ROLL]) * m * a[2] + lever * m * a[1]
            - spin * sin
            - ((y[i] + h * s[ROLL]) * o.tire_fz_n[i] + h * hy);
        moment[1] += -(x[i] - lever * s[PITCH]) * m * a[2] - lever * m * a[0] + spin * cos
            - (-(x[i] - lever * s[PITCH]) * o.tire_fz_n[i] - h * hx);
        moment[2] += x[i] * m * a[1] - y[i] * m * a[0] - (x[i] * hy - y[i] * hx);
    }
    for (name, value) in ["Fx", "Fy", "Fz", "Mx", "My", "Mz"]
        .iter()
        .zip(force.into_iter().chain(moment))
    {
        close(name, value, 0.0, 0.05);
    }
}

/// Mechanical energy of the bodies and springs, without the tire contacts, with full, not incremental, spring deflections.
fn energy(v: &Params, input: &Input, s: &State) -> f64 {
    let o = observe(v, input, 0.0, s);
    let lever = v.cg_height_m - v.wheel_radius_m;
    let x = [v.a_m, v.a_m, -v.b_m, -v.b_m];
    let y = [0.8, -0.8, 0.8, -0.8];
    let mut e = 0.5 * v.sprung_mass_kg * (s[VX].powi(2) + s[VY].powi(2) + s[VZ].powi(2))
        + v.sprung_mass_kg * GRAVITY * s[Z]
        + 0.5
            * (v.roll_inertia_kg_m2 * s[P].powi(2)
                + v.pitch_inertia_kg_m2 * s[Q].powi(2)
                + v.yaw_inertia_kg_m2 * s[R].powi(2));
    for i in 0..4 {
        let wx = s[VX] - y[i] * s[R] - lever * s[Q];
        let wy = s[VY] + x[i] * s[R] + lever * s[P];
        let spring = o.suspension_n[i]
            - v.damper_n_s_per_m * (s[WHEEL_VZ + i] - s[VZ] - y[i] * s[P] + x[i] * s[Q]);
        let squeeze = o.compression_m[i];
        e += match &v.suspension {
            None => 0.5 * spring * spring / v.spring_n_per_m,
            // The static load does work besides the springs and stops, and half
            // of the anti-roll bar energy belongs to each wheel.
            Some(axles) => {
                let axle = &axles[i / 2];
                let lever = if i < 2 { v.b_m } else { v.a_m } / (v.a_m + v.b_m);
                0.5 * v.sprung_mass_kg * GRAVITY * lever * squeeze
                    + axle.energy_j(squeeze)
                    + 0.25 * axle.anti_roll_n_per_m * (squeeze - o.compression_m[i ^ 1]).powi(2)
            }
        };
        e += 0.5 * v.unsprung_mass_kg * (wx * wx + wy * wy + s[WHEEL_VZ + i].powi(2))
            + v.unsprung_mass_kg * GRAVITY * s[WHEEL_Z + i]
            + 0.5 * v.wheel_spin_inertia_kg_m2 * s[SPIN + i].powi(2)
            + 0.5 * o.tire_fz_n[i].powi(2) / v.tire_n_per_m;
    }
    e
}

/// Energy leaves only through dampers, tire sliding and rolling resistance.
fn assert_dissipation(v: Params, input: &Input, s: &State) {
    let d = rates(&v, input, 0.0, s);
    let h = 1e-6;
    let ahead: State = std::array::from_fn(|i| s[i] + h * d[i]);
    let behind: State = std::array::from_fn(|i| s[i] - h * d[i]);
    let actual = (energy(&v, input, &ahead) - energy(&v, input, &behind)) / (2.0 * h);
    let o = observe(&v, input, 0.0, s);
    let lever = v.cg_height_m - v.wheel_radius_m;
    let x = [v.a_m, v.a_m, -v.b_m, -v.b_m];
    let y = [0.8, -0.8, 0.8, -0.8];
    let mut expected = 0.0;
    let resistance = rolling(&v, s, &o.tire_fz_n, &o.steer_rad);
    for i in 0..4 {
        let rate = s[WHEEL_VZ + i] - s[VZ] - y[i] * s[P] + x[i] * s[Q];
        let along = s[VX] - y[i] * s[R] - lever * s[Q] - s[SPIN + i] * v.wheel_radius_m;
        let across = s[VY] + x[i] * s[R] + v.cg_height_m * s[P];
        let damper = match &v.suspension {
            None => v.damper_n_s_per_m * rate,
            Some(axles) => {
                let axle = &axles[i / 2];
                axle.force_n(o.compression_m[i], rate) - axle.force_n(o.compression_m[i], 0.0)
            }
        };
        expected += -damper * rate
            + o.tire_fx_n[i] * along
            + o.tire_fy_n[i] * across
            + resistance[i] * s[SPIN + i];
    }
    assert!(expected < 0.0);
    close("energy rate", actual, expected, 1e-4 * expected.abs());
}

#[test]
fn energy_is_lost_only_to_dampers_and_sliding() {
    for v in [Params::default(), advanced()] {
        assert_energy_balance(v);
    }
}

fn assert_energy_balance(v: Params) {
    assert_dissipation(v, &flat(50.0), &moving_state());
    // On the bump the slope force and the tire spring must exchange energy.
    let mut s = moving_state();
    (s[P], s[Q]) = (0.0, 0.0);
    let mut input = flat(50.0);
    input.road.front_distance_m = 0.0;
    input.road.length_m = 6.0;
    input.road.height_m = 0.1;
    s[YAW] = 0.3;
    s[X] = 2.5;
    assert!(
        observe(&v, &input, 0.0, &s)
            .road_m
            .iter()
            .any(|z| *z > 0.01)
    );
    assert_dissipation(v, &input, &s);
}

#[test]
fn heading_does_not_change_the_dynamics_on_a_flat_road() {
    let v = Params::default();
    let mut s = moving_state();
    let reference = rates(&v, &flat(50.0), 0.0, &s);
    s[YAW] = -1.1;
    let turned = rates(&v, &flat(50.0), 0.0, &s);
    for i in 2..36 {
        close(
            &format!("rate {i}"),
            turned[i],
            reference[i],
            1e-5 * (1.0 + reference[i].abs()),
        );
    }
    close(
        "ground speed",
        turned[X].hypot(turned[Y]),
        14.0_f64.hypot(0.4),
        1e-6,
    );
}
