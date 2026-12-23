use super::Evaluation;
use crate::ports::Commands;
use crate::road::bump;
use crate::tire::Contact;
use crate::types::idx::*;
use crate::{BRAKE_SPIN, Environment, GRAVITY, Input, Observations, Params, State};

const ZERO: [f64; 4] = [0.0; 4];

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
