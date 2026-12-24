use super::Evaluation;
use super::body::{Loads, accelerations};
use super::corner;
use crate::ports::Commands;
use crate::tire::{Contact, Wheel};
use crate::types::idx::*;
use crate::{BRAKE_SPIN, Environment, GRAVITY, Input, Observations, Params, State};

const ZERO: [f64; 4] = [0.0; 4];

/// Forces, observations and state rates at one instant. Every part of `env`
/// that is set replaces its counterpart in `input`.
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
    // Sprung centre of gravity above the wheel centres.
    let lever = v.cg_height_m - radius;
    let at = corner::positions(v);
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
    let model = v.tire_model();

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
    let squeeze: [f64; 4] = std::array::from_fn(|i| corner::compression(s, i, at[i]));
    let mut sum = Loads::default();

    for i in 0..4 {
        let [x, y] = at[i];
        let (sin, cos) = steer[i].sin_cos();
        let spin = s[SPIN + i];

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
        // Distance along the road from the front axle at time zero.
        let ahead = s[X] + x * cos_yaw - y * sin_yaw - v.a_m;
        let left = i % 2 == 0;
        let (road, slope) = match (env.road_m, env.profile) {
            (Some(height), _) => (height[i], 0.0),
            (None, Some(profile)) => profile.sample(ahead, left),
            (None, None) => input.road.sample(ahead, left),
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
        let brake = if brakes[i] == 0.0 {
            // Saves a slow root while no brake acts, which is most of the time.
            brakes[i]
        } else {
            brakes[i] / relative.hypot(BRAKE_SPIN)
        };
        let torque = drive[i] - brake * relative;

        let tire = model.react(&Wheel {
            index: i,
            contact: Contact {
                load_n: load,
                friction: friction[i],
                radius_m: radius,
                spin_rad_s: spin,
                along_mps: along,
                across_mps: across,
                deflection_m: [s[TIRE_UX + i], s[TIRE_UY + i]],
            },
            slip: [slip, tan_angle],
            reference_mps: reference,
        });
        let [along_n, across_n] = tire.force_n;
        // The road applies the rolling moment to the wheel, not the body.
        rate[SPIN + i] = (torque + tire.rolling_nm - radius * along_n) / v.wheel_spin_inertia_kg_m2;
        rate[TIRE_UX + i] = tire.deflection_rate_mps[0];
        rate[TIRE_UY + i] = tire.deflection_rate_mps[1];
        spin_slope[i] =
            -(tire.friction_slope + brake + tire.rolling_slope) / v.wheel_spin_inertia_kg_m2;
        spin_deflection[i] = tire.deflection_slope / v.wheel_spin_inertia_kg_m2;
        deflection_spin[i] = tire.deflection_spin_m;
        [decay_x[i], decay_y[i]] = tire.decay_per_s;

        // The contact normal follows the road slope along global x.
        let slope_n = -load * slope;
        let hx = along_n * cos - across_n * sin + slope_n * cos_yaw;
        let hy = along_n * sin + across_n * cos - slope_n * sin_yaw;
        sum.fx += hx;
        sum.fy += hy;
        sum.lift += d_suspension;
        sum.roll += y * d_suspension + lever * hy + radius * across_n * cos + torque * sin;
        sum.pitch += -x * d_suspension - lever * hx + radius * across_n * sin - torque * cos;
        sum.yaw += x * hy - y * hx;
        sum.suspension += static_suspension + d_suspension;
        sum.contact += load;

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

    let body = accelerations(v, s, sum);
    let [dvx, dvy, dvz, ..] = body;
    rate[X] = vx * cos_yaw - vy * sin_yaw;
    rate[Y] = vx * sin_yaw + vy * cos_yaw;
    rate[Z] = vz;
    rate[ROLL] = p;
    rate[PITCH] = q;
    rate[YAW] = r;
    rate[VX..=R].copy_from_slice(&body);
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
