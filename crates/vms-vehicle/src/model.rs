use crate::ports::Commands;
use crate::tire::Contact;
use crate::types::idx::*;
use crate::{
    BRAKE_SPIN, Environment, GAMMA, GRAVITY, Input, Observations, Params, RK4_MAX_STEP_US, State,
    Track,
};
use std::f64::consts::PI;

const ZERO: [f64; 4] = [0.0; 4];

/// Changes within one interval that halve it, with the transient tire only.
/// The GPU shader repeats these numbers.
pub mod split {
    /// Relaxation rate times interval from which its change matters.
    pub const STIFF: f64 = 0.5;
    /// Relative change of a relaxation rate or of the load.
    pub const CHANGE: f64 = 0.10;
    /// Change of the contact radius seen by the longitudinal deflection, m.
    pub const COUPLING: f64 = 0.02;
    /// Change of the spin rate slope times interval.
    pub const SLOPE: f64 = 0.35;
}

pub(crate) struct Evaluation {
    rate: State,
    /// Nonpositive approximation of d(spin rate)/d(spin).
    spin_slope: [f64; 4],
    /// Approximate d(spin rate)/d(longitudinal deflection); this
    /// and the fields up to `decay_y` are zero for the brush tire.
    spin_deflection: [f64; 4],
    /// d(longitudinal deflection rate)/d(spin).
    deflection_spin: [f64; 4],
    decay_x: [f64; 4],
    decay_y: [f64; 4],
    pub(crate) observations: Observations,
}

impl Evaluation {
    /// A frozen stage-one matrix is a poor approximation when a stiff
    /// tire suddenly loads or unloads. Inspect the *uncommitted* predictor.
    fn needs_split(&self, predicted: &Self, h: f64) -> bool {
        let fast_change = |a: f64, b: f64| {
            let largest = a.max(b);
            h * largest > split::STIFF && (b - a).abs() > split::CHANGE * largest
        };
        (0..4).any(|i| {
            let a = self.observations.tire_fz_n[i];
            let b = predicted.observations.tire_fz_n[i];
            let stiff = h * self.decay_x[i]
                .max(self.decay_y[i])
                .max(predicted.decay_x[i])
                .max(predicted.decay_y[i])
                > split::STIFF;
            fast_change(self.decay_x[i],predicted.decay_x[i])
                || fast_change(self.decay_y[i],predicted.decay_y[i])
                // The relaxation load has a floor, but contact and the
                // force limiter still vary all the way down to zero.
                || (stiff && ((a-b).abs()>split::CHANGE*a.max(b)
                    || (self.deflection_spin[i]-predicted.deflection_spin[i]).abs()>split::COUPLING))
                || h*(predicted.spin_slope[i]-self.spin_slope[i]).abs()>split::SLOPE
        })
    }
    /// Solves (I - g A) k = `rhs` in place. A couples each wheel spin with its
    /// longitudinal tire deflection and is diagonal elsewhere.
    fn solve(&self, params: &Params, g: f64, rhs: &mut State) {
        for i in 0..4 {
            let m11 = 1.0 - g * self.spin_slope[i];
            if params.tire.is_none() {
                rhs[SPIN + i] *= 1.0 / m11;
                continue;
            }
            let m12 = -g * self.spin_deflection[i];
            let m21 = -g * self.deflection_spin[i];
            let m22 = 1.0 + g * self.decay_x[i];
            let det = m11 * m22 - m12 * m21;
            let (spin, along) = (rhs[SPIN + i], rhs[TIRE_UX + i]);
            rhs[SPIN + i] = (m22 * spin - m12 * along) / det;
            rhs[TIRE_UX + i] = (m11 * along - m21 * spin) / det;
            rhs[TIRE_UY + i] /= 1.0 + g * self.decay_y[i];
        }
    }
}

/// Static equilibrium on the flat road, rolling freely at the input speed.
pub fn initial(params: &Params, input: &Input) -> State {
    let speed = input.speed_kmh / 3.6;
    let mut state = [0.0; 36];
    state[VX] = speed;
    state[SPIN..SPIN + 4].fill(speed / params.wheel_radius_m);
    state
}

pub fn observe(params: &Params, input: &Input, time_s: f64, state: &State) -> Observations {
    observe_with(params, input, time_s, state, Environment::default())
}

/// As [`observe`], with road, commands or actuator forces from outside.
pub fn observe_with(
    params: &Params,
    input: &Input,
    time_s: f64,
    state: &State,
    env: Environment<'_>,
) -> Observations {
    evaluate(params, input, env, time_s, state).observations
}

/// Advances `state` from `time_s` by `dt_s` with the two-stage W-method in
/// `MODEL.md`: second order, linearly implicit in the wheel spins and, with
/// `Params::tire`, the tire deflections only.
pub fn step(params: &Params, input: &Input, time_s: f64, dt_s: f64, state: &mut State) {
    step_with(params, input, time_s, dt_s, state, Environment::default());
}

/// As [`step`], with `env` held constant over the step.
pub fn step_with(
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &mut State,
    env: Environment<'_>,
) {
    step_counted(params, input, time_s, dt_s, state, env);
}

/// The limit is on accepted subdivisions. The external clock, command hold and
/// sampling grid are fixed. The legacy brush path always takes one step.
pub const MAX_SUBDIVISIONS: u32 = 64;

/// As [step_with], returning the number of accepted internal steps.
pub fn step_counted(
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &mut State,
    env: Environment<'_>,
) -> u32 {
    let first = evaluate(params, input, env, time_s, state);
    integrate::<false>(first, params, input, time_s, dt_s, state, env)
        .expect("unchecked integration cannot fail")
        .accepted
}

/// Counts internal steps, not extra samples on the external signal grid.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct StepReport {
    pub accepted: u32,
    pub finest_divisor: u32,
    /// A trial at the finest permitted interval still met a split trigger.
    pub limit_reached: bool,
}

/// Checked W-method used by the single-run, Simulink and batch drivers.
/// As with step_with, the caller validates parameters and the initial state.
/// Also checks accepted internal states and commits only on success.
pub fn try_step_with(
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &mut State,
    env: Environment<'_>,
) -> Result<StepReport, String> {
    let first = evaluate(params, input, env, time_s, state);
    let (next, report) = ros2w_from(first, params, input, time_s, dt_s, state, env)?;
    *state = next;
    Ok(report)
}

/// The checked step of [`try_step_with`]. `first` is the evaluation of
/// `state` at `time_s` in `env`, which is also the first stage.
pub(crate) fn ros2w_from(
    first: Evaluation,
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &State,
    env: Environment<'_>,
) -> Result<(State, StepReport), String> {
    let mut next = *state;
    let report = integrate::<true>(first, params, input, time_s, dt_s, &mut next, env)?;
    Ok((next, report))
}

fn integrate<const CHECK: bool>(
    mut first: Evaluation,
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &mut State,
    env: Environment<'_>,
) -> Result<StepReport, String> {
    let mut at = 0;
    let mut span = MAX_SUBDIVISIONS;
    let mut report = StepReport::default();
    let slice = dt_s / f64::from(MAX_SUBDIVISIONS);
    loop {
        let t = time_s + f64::from(at) * slice;
        let h = f64::from(span) * slice;
        let g = GAMMA * h;
        let mut k1 = first.rate;
        first.solve(params, g, &mut k1);
        let stage: State = std::array::from_fn(|i| state[i] + h * k1[i]);
        let second = evaluate(params, input, env, t + h, &stage);
        if params.tire.is_some() && first.needs_split(&second, h) {
            if span > 1 {
                span /= 2;
                continue;
            }
            report.limit_reached = true;
        }
        let mut k2: State = std::array::from_fn(|i| second.rate[i] - 2.0 * k1[i]);
        first.solve(params, g, &mut k2);
        for i in 0..state.len() {
            state[i] += h * (1.5 * k1[i] + 0.5 * k2[i]);
        }
        if CHECK {
            crate::check_state(state)?;
            env.check_step(params, state, dt_s)?;
        }
        report.accepted += 1;
        report.finest_divisor = report.finest_divisor.max(MAX_SUBDIVISIONS / span);
        at += span;
        if at == MAX_SUBDIVISIONS {
            return Ok(report);
        }
        if at.is_multiple_of(2 * span) {
            span *= 2;
        }
        first = evaluate(params, input, env, time_s + f64::from(at) * slice, state);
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
    step_rk4_with(params, input, time_s, dt_s, state, Environment::default());
}

/// Unchecked reference step with `env` held constant. Drivers should use
/// [`try_step_rk4_with`] to catch changing relaxation rates in flight.
pub fn step_rk4_with(
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &mut State,
    env: Environment<'_>,
) {
    let count = rk4_substeps((dt_s * 1e6).round() as u32);
    let h = dt_s / f64::from(count);
    for n in 0..count {
        rk4(params, input, env, time_s + f64::from(n) * h, h, state);
    }
}

fn rk4(
    params: &Params,
    input: &Input,
    env: Environment<'_>,
    time_s: f64,
    h: f64,
    state: &mut State,
) {
    rk4_interval::<false>(params, input, env, time_s, h, state)
        .expect("unchecked reference integration cannot fail");
}

/// As [`step_rk4_with`], checking the actual rates at all four stages of
/// every internal step. Initial-speed bounds alone can miss a free-spinning
/// unloaded wheel. As in [`try_step_with`], the caller validates inputs and
/// the initial state, and gets the original state back on any failure.
pub fn try_step_rk4_with(
    params: &Params,
    input: &Input,
    time_s: f64,
    dt_s: f64,
    state: &mut State,
    env: Environment<'_>,
) -> Result<(), String> {
    let count = rk4_substeps((dt_s * 1e6).round() as u32);
    let h = dt_s / f64::from(count);
    let mut next = *state;
    for n in 0..count {
        rk4_interval::<true>(params, input, env, time_s + f64::from(n) * h, h, &mut next)?;
        crate::check_state(&next)?;
        env.check_step(params, &next, h)?;
    }
    *state = next;
    Ok(())
}

fn rk4_interval<const CHECK: bool>(
    params: &Params,
    input: &Input,
    env: Environment<'_>,
    time_s: f64,
    h: f64,
    state: &mut State,
) -> Result<(), String> {
    let start = *state;
    let rate = |offset: f64, slope: &State| -> Result<State, String> {
        let at: State = std::array::from_fn(|i| start[i] + offset * slope[i]);
        let e = evaluate(params, input, env, time_s + offset, &at);
        if CHECK {
            for i in 0..4 {
                let x = h * e.decay_x[i];
                let y = h * e.decay_y[i];
                let spin = -h * e.spin_slope[i];
                if !(0.0..=2.5).contains(&x)
                    || !(0.0..=2.5).contains(&y)
                    || !(0.0..=2.0).contains(&spin)
                {
                    return Err(format!(
                        "wheel {i} is too stiff for rk4 at t={} s (h*rate x={x}, y={y}, spin={spin}); use a smaller step_us or ros2w",
                        time_s + offset
                    ));
                }
            }
        }
        Ok(e.rate)
    };
    let k1 = rate(0.0, &[0.0; 36])?;
    let k2 = rate(0.5 * h, &k1)?;
    let k3 = rate(0.5 * h, &k2)?;
    let k4 = rate(h, &k3)?;
    for i in 0..state.len() {
        state[i] += h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
    }
    Ok(())
}

pub(crate) fn evaluate(
    params: &Params,
    input: &Input,
    env: Environment<'_>,
    time_s: f64,
    s: &State,
) -> Evaluation {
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

    let spins = std::array::from_fn(|i| s[SPIN + i]);
    let Commands {
        steer_rad: steer,
        drive_nm: drive,
        brake_nm: brakes,
    } = env
        .commands
        .unwrap_or_else(|| c.commands_at(time_s, v, spins));
    // Grip belongs to the road and stays with external commands.
    let friction = c.grip_at(time_s).map(|grip| v.mu * grip);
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
    let mut rate = [0.0; 36];
    let mut spin_slope = ZERO;
    let (mut spin_deflection, mut deflection_spin) = (ZERO, ZERO);
    let (mut decay_x, mut decay_y) = (ZERO, ZERO);
    let squeeze: [f64; 4] =
        std::array::from_fn(|i| s[WHEEL_Z + i] - (s[Z] + ys[i] * s[ROLL] - xs[i] * s[PITCH]));
    let (mut fx, mut fy, mut lift) = (0.0, 0.0, 0.0);
    let (mut roll_moment, mut pitch_moment, mut yaw_moment) = (0.0, 0.0, 0.0);
    let (mut suspension_sum, mut load_sum) = (0.0, 0.0);

    for i in 0..4 {
        let (x, y) = (xs[i], ys[i]);
        let (sin, cos) = steer[i].sin_cos();
        let spin = s[SPIN + i];
        let mu = friction[i];

        // Vertical forces as changes from static equilibrium.
        let opposite = if i < 2 { v.b_m } else { v.a_m };
        let static_suspension = 0.5 * v.sprung_mass_kg * GRAVITY * opposite / (v.a_m + v.b_m);
        let static_load = static_suspension + v.unsprung_mass_kg * GRAVITY;
        let compression = squeeze[i];
        let compression_rate = s[WHEEL_VZ + i] - (vz + y * p - x * q);
        let mut d_suspension = match &v.suspension {
            None => v.spring_n_per_m * compression + v.damper_n_s_per_m * compression_rate,
            Some(axles) => {
                let axle = &axles[i / 2];
                // The other wheel of the axle is i ^ 1, so this is antisymmetric.
                axle.force_n(compression, compression_rate)
                    + axle.anti_roll_n(compression, squeeze[i ^ 1])
            }
        };
        if env.actuator_n[i] != 0.0 {
            d_suspension += env.actuator_n[i];
        }
        let global_x = s[X] + x * cos_yaw - y * sin_yaw;
        let (road, slope) = match (env.road_m, env.profile) {
            (Some(height), _) => (height[i], 0.0),
            (None, Some(profile)) => profile.sample(global_x - v.a_m, matches!(i, 0 | 2)),
            (None, None) => bump(params, input, i, global_x),
        };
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

        // The brake acts on spin relative to the body.
        let relative = spin - (q * cos - p * sin);
        let brake = brakes[i] / relative.hypot(BRAKE_SPIN);
        let torque = drive[i] - brake * relative;

        let (along_n, across_n);
        if let Some(axles) = &v.tire {
            let tire = &axles[i / 2];
            let at = Contact {
                load_n: load,
                friction: mu,
                radius_m: radius,
                spin_rad_s: spin,
                along_mps: along,
                across_mps: across,
                deflection_m: [s[TIRE_UX + i], s[TIRE_UY + i]],
            };
            let t = tire.respond(&at);
            [along_n, across_n] = t.force_n;
            rate[TIRE_UX + i] = t.deflection_rate_mps[0];
            rate[TIRE_UY + i] = t.deflection_rate_mps[1];
            [decay_x[i], decay_y[i]] = t.decay_per_s;
            // The road applies the rolling moment to the wheel, not the body.
            rate[SPIN + i] =
                (torque + t.rolling_nm - radius * along_n) / v.wheel_spin_inertia_kg_m2;
            let damping = t.damping_n_s_per_m[0];
            let arm = t.limit * radius;
            spin_slope[i] =
                -(arm * arm * damping + brake + t.rolling_slope) / v.wheel_spin_inertia_kg_m2;
            spin_deflection[i] = -arm * (tire.carcass_x_n_per_m - damping * t.decay_per_s[0])
                / v.wheel_spin_inertia_kg_m2;
            deflection_spin[i] = arm;
        } else {
            // Isotropic brush characteristic of the combined normalized slip.
            let nx = v.longitudinal_stiffness_per_load * slip / mu;
            let ny = cornering[i] * tan_angle / mu;
            let demand = nx.hypot(ny);
            let secant = if demand < 3.0 {
                1.0 - demand / 3.0 + demand * demand / 27.0
            } else {
                1.0 / demand
            };
            let grip = mu * load * secant;
            (along_n, across_n) = (grip * nx, grip * ny);
            rate[SPIN + i] = (torque - radius * along_n) / v.wheel_spin_inertia_kg_m2;
            spin_slope[i] = -(load * secant * v.longitudinal_stiffness_per_load * radius * radius
                / reference
                + brake)
                / v.wheel_spin_inertia_kg_m2;
        }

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
    // Applied through the sprung CG, so there is no direct pitch moment.
    if let Some(aero) = v.aero {
        fx += aero.drag_force_n(vx);
    }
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
        spin_deflection,
        deflection_spin,
        decay_x,
        decay_y,
        observations: o,
    }
}

/// Height and slope along global x of the raised-cosine bump under wheel `i`.
fn bump(params: &Params, input: &Input, i: usize, x: f64) -> (f64, f64) {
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
                rk4(
                    &params,
                    &input,
                    Environment::default(),
                    1.0 + f64::from(n) * h,
                    h,
                    &mut state,
                );
            }
            state
        };
        let reference = solve(1024);
        let errors = [32, 64, 128].map(|count| {
            let state = solve(count);
            (0..36)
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
