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

/// The model range: largest absolute value of each group of states, SI units.
pub mod bound {
    pub const HEAVE: f64 = 0.5;
    pub const TILT: f64 = 0.2;
    pub const WHEEL_HEAVE: f64 = 0.5;
    pub const SPEED: f64 = 100.0;
    pub const HEAVE_SPEED: f64 = 10.0;
    /// Roll, pitch and yaw rate.
    pub const RATE: f64 = 10.0;
    pub const WHEEL_HEAVE_SPEED: f64 = 20.0;
    pub const SPIN: f64 = 1_000.0;
    pub const TIRE: f64 = 0.5;
}

/// Name, first state, number of states and largest absolute value.
const LIMITS: [(&str, usize, usize, f64); 9] = [
    ("heave_m", Z, 1, bound::HEAVE),
    ("roll and pitch_rad", ROLL, 2, bound::TILT),
    ("wheel heave_m", WHEEL_Z, 4, bound::WHEEL_HEAVE),
    ("horizontal velocity_mps", VX, 2, bound::SPEED),
    ("vertical velocity_mps", VZ, 1, bound::HEAVE_SPEED),
    ("angular rate_rad_s", P, 3, bound::RATE),
    (
        "wheel vertical velocity_mps",
        WHEEL_VZ,
        4,
        bound::WHEEL_HEAVE_SPEED,
    ),
    ("wheel spin_rad_s", SPIN, 4, bound::SPIN),
    ("tire deflection_m", TIRE_UX, 8, bound::TIRE),
];

/// The limit of each state. Those without one only have to be finite.
const LARGEST: State = {
    let mut largest = [f64::MAX; 36];
    let mut group = 0;
    while group < LIMITS.len() {
        let (_, first, count, bound) = LIMITS[group];
        let mut i = first;
        while i < first + count {
            largest[i] = bound;
            i += 1;
        }
        group += 1;
    }
    largest
};

/// Rejects a diverged state or one outside the small-angle model range.
pub fn check_state(state: &State) -> Result<(), String> {
    // Every step comes here, so all values are compared without a branch first.
    let within = |ok, i: usize| ok & (state[i].abs() <= LARGEST[i]);
    if (0..state.len()).fold(true, within) {
        return Ok(());
    }
    if let Some(i) = state.iter().position(|value| !value.is_finite()) {
        return Err(format!("state[{i}] is not finite"));
    }
    for (name, first, count, bound) in LIMITS {
        let group = &state[first..first + count];
        if let Some(value) = group.iter().find(|value| value.abs() > bound) {
            return Err(format!(
                "{name} left the model range: |{value:.4}| > {bound}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_outside_the_model_range_is_named() {
        let mut state = [0.0; 36];
        (state[X], state[Y], state[YAW]) = (1e300, -1e300, 1e6);
        for (_, first, count, bound) in LIMITS {
            state[first + count - 1] = -bound;
        }
        assert_eq!(check_state(&state), Ok(()));
        let message = |changes: &[(usize, f64)]| {
            let mut state = state;
            for &(i, value) in changes {
                state[i] = value;
            }
            check_state(&state).unwrap_err()
        };
        let (fast, broken) = ((VX, 100.01), (TIRE_UY + 3, f64::NAN));
        let text = "horizontal velocity_mps left the model range: |100.0100| > 100";
        assert_eq!(message(&[fast]), text);
        assert_eq!(message(&[(SPIN, -2e3), fast]), text);
        assert_eq!(message(&[fast, broken]), "state[35] is not finite");
        assert_eq!(message(&[(X, f64::INFINITY)]), "state[0] is not finite");
    }
}
