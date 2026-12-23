//! Equations of motion of the car and the two integrators.
mod body;
mod corner;
mod evaluate;
mod rk4;
mod ros2w;

use crate::types::idx::*;
use crate::{Environment, Input, Observations, Params, State};

pub(crate) use corner::{compression, heavier_load, positions};
pub(crate) use evaluate::evaluate;
pub use rk4::{rk4_substeps, step_rk4, try_step_rk4_with};
pub(crate) use ros2w::ros2w_from;
pub use ros2w::{MAX_SUBDIVISIONS, StepReport, split, step, step_with, try_step_with};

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
