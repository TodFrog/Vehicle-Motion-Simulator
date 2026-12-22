use crate::types::idx::*;
use crate::{
    BRAKE_SPIN, GAMMA, GRAVITY, Input, Observations, Params, RK4_MAX_STEP_US, State, Track,
};
use std::f64::consts::PI;

const ZERO: [f64; 4] = [0.0; 4];

struct Evaluation {
    rate: State,
    /// Nonpositive approximation of d(spin rate)/d(spin).
    spin_slope: [f64; 4],
    observations: Observations,
}

/// Static equilibrium on the flat road, rolling freely at the input speed.
pub fn initial(params: &Params, input: &Input) -> State {
    let speed = input.speed_kmh / 3.6;
    let mut state = [0.0; 28];
    state[VX] = speed;
    state[SPIN..SPIN + 4].fill(speed / params.wheel_radius_m);
    state
}

pub fn observe(params: &Params, input: &Input, time_s: f64, state: &State) -> Observations {
    evaluate(params, input, time_s, state).observations
}

/// Advances `state` from `time_s` by `dt_s` with the two-stage W-method in
/// `MODEL.md`: second order, linearly implicit in the four wheel spins only.
pub fn step(params: &Params, input: &Input, time_s: f64, dt_s: f64, state: &mut State) {
    let first = evaluate(params, input, time_s, state);
    let scale = |i: usize| {
        if i < SPIN {
            1.0
        } else {
            1.0 / (1.0 - GAMMA * dt_s * first.spin_slope[i - SPIN])
        }
    };
    let k1: State = std::array::from_fn(|i| first.rate[i] * scale(i));
    let stage: State = std::array::from_fn(|i| state[i] + dt_s * k1[i]);
    let second = evaluate(params, input, time_s + dt_s, &stage);
    for i in 0..state.len() {
        let k2 = (second.rate[i] - 2.0 * k1[i]) * scale(i);
        state[i] += dt_s * (1.5 * k1[i] + 0.5 * k2);
    }
}

/// Number of equal internal steps [`step_rk4`] takes for one outer step.
pub fn rk4_substeps(step_us: u32) -> u32 {
    step_us.div_ceil(RK4_MAX_STEP_US).max(1)
}

/// Advances `state` with classical fourth-order Runge-Kutta, subdivided by
/// [`rk4_substeps`]. A slow explicit reference for [`step`]: check inputs with
/// [`crate::validate_rk4`], because wheel spin is stiff at low speed.
pub fn step_rk4(params: &Params, input: &Input, time_s: f64, dt_s: f64, state: &mut State) {
    let count = rk4_substeps((dt_s * 1e6).round() as u32);
    let h = dt_s / f64::from(count);
    for n in 0..count {
        rk4(params, input, time_s + f64::from(n) * h, h, state);
    }
}

fn rk4(params: &Params, input: &Input, time_s: f64, h: f64, state: &mut State) {
    let start = *state;
    let rate = |offset: f64, slope: &State| {
        let at: State = std::array::from_fn(|i| start[i] + offset * slope[i]);
        evaluate(params, input, time_s + offset, &at).rate
    };
    let k1 = rate(0.0, &[0.0; 28]);
    let k2 = rate(0.5 * h, &k1);
    let k3 = rate(0.5 * h, &k2);
    let k4 = rate(h, &k3);
    for i in 0..state.len() {
        state[i] += h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
    }
}

fn evaluate(params: &Params, input: &Input, time_s: f64, s: &State) -> Evaluation {
    let v = params;
    let c = &input.controls;
    let radius = v.wheel_radius_m;
    let height = v.cg_height_m;
    // Sprung centre of gravity above the wheel centres.
    let lever = height - radius;
    let unsprung = 4.0 * v.unsprung_mass_kg;
    let mass = v.sprung_mass_kg + unsprung;
    // First moment of the unsprung masses about the sprung centre of gravity.
    let offset = 2.0 * v.unsprung_mass_kg * (v.a_m - v.b_m);
    let half = 0.5 * v.track_m;
    let xs = [v.a_m, v.a_m, -v.b_m, -v.b_m];
    let ys = [half, -half, half, -half];
    let (vx, vy, vz) = (s[VX], s[VY], s[VZ]);
    let (p, q, r) = (s[P], s[Q], s[R]);
    let (sin_yaw, cos_yaw) = s[YAW].sin_cos();

    let phase = ((time_s - c.start_s) / c.ramp_s).clamp(0.0, 1.0);
    let ramp = phase * phase * (3.0 - 2.0 * phase);
    let front = (ramp * c.front_steer_deg).to_radians();
    let rear = (ramp * c.rear_steer_deg).to_radians();
    let steer = [front, front, rear, rear];
    let drive = [
        c.front_drive_nm,
        c.front_drive_nm,
        c.rear_drive_nm,
        c.rear_drive_nm,
    ];
    let cornering = [
        v.front_cornering_stiffness_per_load,
        v.front_cornering_stiffness_per_load,
        v.rear_cornering_stiffness_per_load,
        v.rear_cornering_stiffness_per_load,
    ];

    let mut o = Observations {
        road_m: ZERO,
        tire_fz_n: ZERO,
        tire_fx_n: ZERO,
        tire_fy_n: ZERO,
        slip_ratio: ZERO,
        slip_angle_rad: ZERO,
        compression_m: ZERO,
        suspension_n: ZERO,
        wheel_torque_nm: ZERO,
        steer_rad: steer,
        body_ax_mps2: 0.0,
        body_ay_mps2: 0.0,
        body_az_mps2: 0.0,
    };
    let mut rate = [0.0; 28];
    let mut spin_slope = ZERO;
    let (mut fx, mut fy, mut lift) = (0.0, 0.0, 0.0);
    let (mut roll_moment, mut pitch_moment, mut yaw_moment) = (0.0, 0.0, 0.0);
    let (mut suspension_sum, mut load_sum) = (0.0, 0.0);

    for i in 0..4 {
        let (x, y) = (xs[i], ys[i]);
        let (sin, cos) = steer[i].sin_cos();
        let spin = s[SPIN + i];

        // Vertical forces as changes from static equilibrium.
        let opposite = if i < 2 { v.b_m } else { v.a_m };
        let static_suspension = 0.5 * v.sprung_mass_kg * GRAVITY * opposite / (v.a_m + v.b_m);
        let static_load = static_suspension + v.unsprung_mass_kg * GRAVITY;
        let compression = s[WHEEL_Z + i] - (s[Z] + y * s[ROLL] - x * s[PITCH]);
        let compression_rate = s[WHEEL_VZ + i] - (vz + y * p - x * q);
        let d_suspension = v.spring_n_per_m * compression + v.damper_n_s_per_m * compression_rate;
        let (road, slope) = road(params, input, i, s[X] + x * cos_yaw - y * sin_yaw);
        let d_load = (v.tire_n_per_m * (road - s[WHEEL_Z + i])).max(-static_load);
        let load = static_load + d_load;

        // Wheel-centre velocity in the heading frame, then along the wheel.
        let ux = vx - y * r - lever * q;
        let uy = vy + x * r + lever * p;
        let along = ux * cos + uy * sin;
        let across = -ux * sin + uy * cos + radius * (p * cos + q * sin);
        let reference = along.hypot(v.slip_speed_mps);
        let slip = (spin * radius - along) / reference;
        let tan_angle = -across / reference;

        // Isotropic brush characteristic of the combined normalized slip.
        let nx = v.longitudinal_stiffness_per_load * slip / v.mu;
        let ny = cornering[i] * tan_angle / v.mu;
        let demand = nx.hypot(ny);
        let secant = if demand < 3.0 {
            1.0 - demand / 3.0 + demand * demand / 27.0
        } else {
            1.0 / demand
        };
        let grip = v.mu * load * secant;
        let (along_n, across_n) = (grip * nx, grip * ny);

        // Drive and brake torque; the brake acts on spin relative to the body.
        let relative = spin - (q * cos - p * sin);
        let brake = ramp * c.brake_nm / relative.hypot(BRAKE_SPIN);
        let torque = ramp * drive[i] - brake * relative;

        // The contact normal follows the road slope along global x.
        let slope_n = -load * slope;
        let hx = along_n * cos - across_n * sin + slope_n * cos_yaw;
        let hy = along_n * sin + across_n * cos - slope_n * sin_yaw;
        fx += hx;
        fy += hy;
        lift += d_suspension;
        roll_moment += y * d_suspension + lever * hy + radius * across_n * cos + torque * sin;
        pitch_moment += -x * d_suspension - lever * hx + radius * across_n * sin - torque * cos;
        yaw_moment += x * hy - y * hx;
        suspension_sum += static_suspension + d_suspension;
        load_sum += load;

        rate[WHEEL_Z + i] = s[WHEEL_VZ + i];
        rate[WHEEL_ANGLE + i] = spin;
        rate[WHEEL_VZ + i] = (d_load - d_suspension) / v.unsprung_mass_kg;
        rate[SPIN + i] = (torque - radius * along_n) / v.wheel_spin_inertia_kg_m2;
        spin_slope[i] = -(load * secant * v.longitudinal_stiffness_per_load * radius * radius
            / reference
            + brake)
            / v.wheel_spin_inertia_kg_m2;

        o.road_m[i] = road;
        o.tire_fz_n[i] = load;
        o.tire_fx_n[i] = along_n;
        o.tire_fy_n[i] = across_n;
        o.slip_ratio[i] = slip;
        o.slip_angle_rad[i] = tan_angle.atan();
        o.compression_m[i] = compression;
        o.suspension_n[i] = static_suspension + d_suspension;
        o.wheel_torque_nm[i] = torque;
    }

    // Vertical loads act at wheels that shift sideways as the body leans.
    roll_moment += s[ROLL] * (lever * suspension_sum + radius * load_sum);
    pitch_moment += s[PITCH] * lever * suspension_sum;

    // Longitudinal and pitch accelerations: symmetric 2x2 system.
    let unsprung_px = unsprung * (vx - lever * q);
    let unsprung_py = unsprung * (vy + lever * p) + offset * r;
    let couple = unsprung * lever;
    let bx = fx + r * (v.sprung_mass_kg * vy + unsprung_py);
    let bq = pitch_moment - lever * r * unsprung_py;
    let pitch_inertia = v.pitch_inertia_kg_m2 + couple * lever;
    let det = mass * pitch_inertia - couple * couple;
    let dvx = (pitch_inertia * bx + couple * bq) / det;
    let dq = (couple * bx + mass * bq) / det;

    // Lateral, roll and yaw accelerations: symmetric 3x3 system, by
    // eliminating the lateral acceleration.
    let by = fy - r * (v.sprung_mass_kg * vx + unsprung_px);
    let bp = roll_moment - lever * r * unsprung_px;
    let br = yaw_moment - offset * r * (vx - lever * q);
    let m22 = v.roll_inertia_kg_m2 + couple * lever - couple * couple / mass;
    let m23 = offset * lever - couple * offset / mass;
    let m33 = v.yaw_inertia_kg_m2
        + v.unsprung_mass_kg * 2.0 * (v.a_m * v.a_m + v.b_m * v.b_m + 2.0 * half * half)
        - offset * offset / mass;
    let cp = bp - couple * by / mass;
    let cr = br - offset * by / mass;
    let det = m22 * m33 - m23 * m23;
    let dp = (m33 * cp - m23 * cr) / det;
    let dr = (m22 * cr - m23 * cp) / det;
    let dvy = (by - couple * dp - offset * dr) / mass;
    let dvz = lift / v.sprung_mass_kg;

    rate[X] = vx * cos_yaw - vy * sin_yaw;
    rate[Y] = vx * sin_yaw + vy * cos_yaw;
    rate[Z] = vz;
    rate[ROLL] = p;
    rate[PITCH] = q;
    rate[YAW] = r;
    rate[VX] = dvx;
    rate[VY] = dvy;
    rate[VZ] = dvz;
    rate[P] = dp;
    rate[Q] = dq;
    rate[R] = dr;
    o.body_ax_mps2 = dvx - r * vy;
    o.body_ay_mps2 = dvy + r * vx;
    o.body_az_mps2 = dvz;
    Evaluation {
        rate,
        spin_slope,
        observations: o,
    }
}

/// Road height and slope along global x under wheel `i`.
fn road(params: &Params, input: &Input, i: usize, x: f64) -> (f64, f64) {
    let bump = &input.road;
    let hit = match bump.track {
        Track::Both => true,
        Track::Left => matches!(i, 0 | 2),
        Track::Right => matches!(i, 1 | 3),
    };
    let along = x - params.a_m - bump.front_distance_m;
    if !hit || along <= 0.0 || along >= bump.length_m {
        return (0.0, 0.0);
    }
    let wave = 2.0 * PI / bump.length_m;
    let (sin, cos) = (wave * along).sin_cos();
    let amplitude = 0.5 * bump.height_m;
    (amplitude * (1.0 - cos), amplitude * wave * sin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rk4_error_falls_with_the_fourth_power_of_the_step() {
        // Constant steer, contact and nonzero slip keep the equations smooth.
        let params = Params::default();
        let mut input = Input {
            speed_kmh: 100.0,
            ..Input::default()
        };
        input.road.front_distance_m = 10_000.0;
        input.controls.front_steer_deg = 3.0;
        input.controls.rear_steer_deg = 3.0;
        let mut start = initial(&params, &input);
        start[VZ] = 0.1;
        let solve = |count: u32| {
            let mut state = start;
            let h = 0.064 / f64::from(count);
            for n in 0..count {
                rk4(&params, &input, 1.0 + f64::from(n) * h, h, &mut state);
            }
            state
        };
        let reference = solve(1024);
        let errors = [32, 64, 128].map(|count| {
            let state = solve(count);
            (0..28)
                .map(|i| (state[i] - reference[i]).abs())
                .fold(0.0, f64::max)
        });
        println!("RK4 errors at 2000, 1000, 500 us: {errors:?}");
        assert!(
            errors[0] / errors[1] > 12.0 && errors[1] / errors[2] > 12.0,
            "{errors:?}"
        );
    }
}
