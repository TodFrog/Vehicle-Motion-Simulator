//! Rejects inputs and states outside the model range. The order of the checks
//! decides which of several errors is reported. Ranges of single numbers are
//! listed beside their structs, bounds of the contact beside each tire model.

mod stability;

use crate::types::idx::*;
use crate::{Input, Params, State, rk4_substeps};

pub(crate) use stability::resolves;

/// Rejects inputs outside the model range and steps that the integrator
/// cannot resolve. `step_us` is the step size in microseconds.
pub fn validate(params: &Params, input: &Input, step_us: u32) -> Result<(), String> {
    if !(1..=1000).contains(&step_us) {
        return Err(format!("step_us must be between 1 and 1000, got {step_us}"));
    }
    let v = params;
    v.check_ranges()?;
    input.check_ranges()?;
    if let Some(aero) = v.aero {
        aero.check_ranges()?;
    }
    if let Some(design) = &v.design {
        // Lead with the JSON path below /vehicle.
        design
            .check()
            .map_err(|e| format!("design/linkage is not valid: {e}"))?;
    }
    if let Some(program) = &input.controls.program {
        program.check(&input.controls, v)?;
    }
    for (i, axle) in ["front", "rear"].into_iter().enumerate() {
        v.tire_model().check_axle(v, i, axle)?;
        if let Some(suspensions) = &v.suspension {
            suspensions[i].check_ranges(axle)?;
        }
    }
    if input.road.height_m.abs() * std::f64::consts::PI / input.road.length_m > 0.5 {
        return Err("the bump is too steep for point contact: slope exceeds 0.5".into());
    }
    stability::check_step(v, input, f64::from(step_us) * 1e-6)
}

/// As [`validate`], and also rejects wheel-spin stiffness that the explicit
/// [`crate::step_rk4`] could not integrate stably at its internal step.
pub fn validate_rk4(params: &Params, input: &Input, step_us: u32) -> Result<(), String> {
    validate(params, input, step_us)?;
    let h = f64::from(step_us) * 1e-6 / f64::from(rk4_substeps(step_us));
    params.tire_model().check_rk4(params, input, h)
}

/// Rejects a diverged state or one outside the small-angle model range.
pub fn check_state(state: &State) -> Result<(), String> {
    if let Some(i) = state.iter().position(|value| !value.is_finite()) {
        return Err(format!("state[{i}] is not finite"));
    }
    let limit = |name: &str, first: usize, count: usize, bound: f64| match state
        [first..first + count]
        .iter()
        .find(|value| value.abs() > bound)
    {
        Some(value) => Err(format!(
            "{name} left the model range: |{value:.4}| > {bound}"
        )),
        None => Ok(()),
    };
    limit("heave_m", Z, 1, 0.5)?;
    limit("roll and pitch_rad", ROLL, 2, 0.2)?;
    limit("wheel heave_m", WHEEL_Z, 4, 0.5)?;
    limit("horizontal velocity_mps", VX, 2, 100.0)?;
    limit("vertical velocity_mps", VZ, 1, 10.0)?;
    limit("angular rate_rad_s", P, 3, 10.0)?;
    limit("wheel vertical velocity_mps", WHEEL_VZ, 4, 20.0)?;
    limit("wheel spin_rad_s", SPIN, 4, 1_000.0)?;
    limit("tire deflection_m", TIRE_UX, 8, 0.5)
}
