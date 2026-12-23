use super::{Evaluation, evaluate};
use crate::types::idx::*;
use crate::{Environment, GAMMA, Input, Params, State};

/// Changes within one interval that halve it, with the transient tire only.
/// The GPU shader gets the same numbers.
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
    /// longitudinal tire deflection, if the tire `deflects`, and is diagonal
    /// elsewhere.
    fn solve(&self, deflects: bool, g: f64, rhs: &mut State) {
        for i in 0..4 {
            let m11 = 1.0 - g * self.spin_slope[i];
            if !deflects {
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
    let first = evaluate(params, input, env, time_s, state);
    integrate::<false>(first, params, input, time_s, dt_s, state, env)
        .expect("unchecked integration cannot fail");
}

/// The limit is on accepted subdivisions. The external clock, command hold and
/// sampling grid are fixed. The legacy brush path always takes one step.
pub const MAX_SUBDIVISIONS: u32 = 64;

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
    let deflects = params.tire_model().deflects();
    let mut at = 0;
    let mut span = MAX_SUBDIVISIONS;
    let mut report = StepReport::default();
    let slice = dt_s / f64::from(MAX_SUBDIVISIONS);
    loop {
        let t = time_s + f64::from(at) * slice;
        let h = f64::from(span) * slice;
        let g = GAMMA * h;
        let mut k1 = first.rate;
        first.solve(deflects, g, &mut k1);
        let stage: State = std::array::from_fn(|i| state[i] + h * k1[i]);
        let second = evaluate(params, input, env, t + h, &stage);
        if deflects && first.needs_split(&second, h) {
            if span > 1 {
                span /= 2;
                continue;
            }
            report.limit_reached = true;
        }
        let mut k2: State = std::array::from_fn(|i| second.rate[i] - 2.0 * k1[i]);
        first.solve(deflects, g, &mut k2);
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
