//! Immutable, zero-order-held inputs for a single interval. No runtime or
//! file dependencies. All corner arrays use front-left, front-right,
//! rear-left, rear-right order.

use crate::{
    Input, Method, Observations, Params, profile::Profile, validate, validate_rk4, wave::Program,
};
use std::f64::consts::FRAC_PI_4;

/// Direct wheel commands bypass the open-loop commands in the case. The grip
/// under each side still follows `Program`, because it belongs to the road.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Commands {
    pub steer_rad: [f64; 4],
    pub drive_nm: [f64; 4],
    pub brake_nm: [f64; 4],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Environment<'a> {
    /// Stationary spatial tracks, sampled at the current wheel x at each stage.
    pub profile: Option<&'a Profile>,
    /// Direct inputs, held across every stage of the integration interval.
    pub commands: Option<Commands>,
    /// Four independent moving test plates with zero spatial gradient.
    pub road_m: Option<[f64; 4]>,
    /// Additional ideal actuator forces on the body, positive upward.
    /// Equal and opposite forces act on the corresponding unsprung masses.
    pub actuator_n: [f64; 4],
}

fn check(name: &str, values: &[f64; 4], min: f64, max: f64) -> Result<(), String> {
    for (i, &x) in values.iter().enumerate() {
        if !(min..=max).contains(&x) {
            return Err(format!("{name}[{i}] must be in [{min}, {max}], got {x}"));
        }
    }
    Ok(())
}

impl Environment<'_> {
    /// Additional bounds at accepted grid points, alongside check_state.
    /// Static validation alone cannot see acceleration, yaw or overtravel.
    /// dt_s is the integration step (the internal step for RK4).
    pub fn check_step(
        &self,
        params: &Params,
        state: &crate::State,
        dt_s: f64,
    ) -> Result<(), String> {
        use crate::idx::*;
        if self.profile.is_none() && params.suspension.is_none() {
            return Ok(());
        }
        let (sin, cos) = if self.profile.is_some() {
            state[YAW].sin_cos()
        } else {
            (0., 1.)
        };
        for i in 0..4 {
            let x = if i < 2 { params.a_m } else { -params.b_m };
            let y = (if i % 2 == 0 { 0.5 } else { -0.5 }) * params.track_m;
            if let Some(axles) = &params.suspension {
                let a = &axles[i / 2];
                let c = state[WHEEL_Z + i] - (state[Z] + y * state[ROLL] - x * state[PITCH]);
                if a.stop_damping_s_per_m > 0.
                    && ((a.bump_stop_n_per_m > 0. && c > a.bump_gap_m + crate::check::STOP_DEPTH)
                        || (a.rebound_stop_n_per_m > 0.
                            && -c > a.rebound_gap_m + crate::check::STOP_DEPTH))
                {
                    return Err(format!(
                        "wheel {i} exceeds the 0.10 m damped stop penetration bound"
                    ));
                }
            }
            if let Some(profile) = self.profile {
                let speed = (state[VX] - state[R] * y) * cos - (state[VY] + state[R] * x) * sin;
                profile
                    .validate_step(speed, dt_s)
                    .map_err(|e| format!("wheel {i}: {e}"))?;
            }
        }
        Ok(())
    }

    /// Validate every new external input, including the brake stability
    /// bounds. The most heavily braked corner bounds all four reactions.
    pub fn validate(
        &self,
        params: &Params,
        input: &Input,
        step_us: u32,
        method: Method,
    ) -> Result<(), String> {
        if self.profile.is_some() && self.road_m.is_some() {
            return Err("external road plates and spatial profile are mutually exclusive".into());
        }
        if let Some(heights) = &self.road_m {
            check("road_m", heights, -0.3, 0.3)?;
        }
        check("actuator_n", &self.actuator_n, -20_000., 20_000.)?;
        let mut effective = *input;
        if let Some(c) = &self.commands {
            check("steer_rad", &c.steer_rad, -FRAC_PI_4, FRAC_PI_4)?;
            check("drive_nm", &c.drive_nm, -10_000., 10_000.)?;
            check("brake_nm", &c.brake_nm, 0., 20_000.)?;
            effective.controls = crate::Controls {
                brake_nm: c.brake_nm.into_iter().fold(0., f64::max),
                // Keep the road. The bypassed waves and pedal do not matter.
                program: input.controls.program.map(|p| Program {
                    grip: p.grip,
                    grip_after: p.grip_after,
                    ..Default::default()
                }),
                ..Default::default()
            };
        }
        let check_dynamics = match method {
            Method::Ros2w => validate,
            Method::Rk4 => validate_rk4,
        };
        check_dynamics(params, &effective, step_us)?;
        if let Some(profile) = self.profile {
            profile.validate_step(
                input.speed_kmh / 3.6,
                f64::from(step_us) * 1e-6 / f64::from(method.substeps(step_us)),
            )?;
        }
        Ok(())
    }
}

impl Observations {
    /// Common ordering used by the full-car CSV and Simulink port 2.
    pub fn channels(&self) -> [f64; 43] {
        let mut out = [0.; 43];
        out[..3].copy_from_slice(&[self.body_ax_mps2, self.body_ay_mps2, self.body_az_mps2]);
        for (dst, src) in out[3..].as_chunks_mut::<4>().0.iter_mut().zip([
            self.road_m,
            self.tire_fz_n,
            self.tire_fx_n,
            self.tire_fy_n,
            self.slip_ratio,
            self.slip_angle_rad,
            self.compression_m,
            self.suspension_n,
            self.wheel_torque_nm,
            self.steer_rad,
        ]) {
            dst.copy_from_slice(&src);
        }
        out
    }
    pub fn is_finite(&self) -> bool {
        self.channels().iter().all(|value| value.is_finite())
    }
}
