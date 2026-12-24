//! One run on the external clock: the method, the checks at every grid point
//! and the peaks a batch keeps.
//!
//! Every driver repeats three calls per tick. [`Stepper::check`] accepts the
//! state, [`Stepper::evaluate`] computes the forces for the observation and
//! [`Stage::advance`] takes the step from them.
use crate::model::{Evaluation, evaluate, ros2w_from};
use crate::{
    Environment, Input, Observations, Params, State, StepReport, check_state, idx, initial,
    rk4_substeps, try_step_rk4_with,
};

/// How a tick is integrated. Requests and results name it by [`Method::id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Two-stage W-method, linearly implicit in the stiff wheel states.
    Ros2w,
    /// Explicit reference with internal steps of at most 50 µs.
    Rk4,
}

impl Method {
    pub const ALL: [Self; 2] = [Self::Ros2w, Self::Rk4];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Ros2w => "ros2w",
            Self::Rk4 => "rk4",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.id() == id)
    }

    /// Equal internal steps per tick, known before the run. The adaptive
    /// subdivision of the W-method is not included.
    pub fn substeps(self, step_us: u32) -> u32 {
        match self {
            Self::Ros2w => 1,
            Self::Rk4 => rk4_substeps(step_us),
        }
    }
}

/// Drives one car with fixed inputs. State and environment stay with the caller.
#[derive(Clone, Copy, Debug)]
pub struct Stepper<'a> {
    params: &'a Params,
    input: &'a Input,
    method: Method,
    step_us: u32,
    dt_s: f64,
}

impl<'a> Stepper<'a> {
    pub fn new(params: &'a Params, input: &'a Input, method: Method, step_us: u32) -> Self {
        Self {
            params,
            input,
            method,
            step_us,
            dt_s: f64::from(step_us) * 1e-6,
        }
    }

    /// Time of a grid point, s. Never accumulated.
    pub fn time_s(&self, tick: u32) -> f64 {
        f64::from(tick) * self.dt_s
    }

    /// Accepts the inputs of the run, or new external inputs before a step.
    pub fn validate(&self, env: &Environment<'_>) -> Result<(), String> {
        env.validate(self.params, self.input, self.step_us, self.method)
    }

    /// Rejects a diverged state, or motion too fast for the road profile.
    pub fn check(&self, env: &Environment<'_>, state: &State) -> Result<(), String> {
        check_state(state)?;
        let internal = self.dt_s / f64::from(self.method.substeps(self.step_us));
        env.check_step(self.params, state, internal)
    }

    /// Computes the forces at a grid point. `env` holds until the next one.
    pub fn evaluate<'s>(
        &'s self,
        env: Environment<'s>,
        time_s: f64,
        state: &'s State,
    ) -> Stage<'s> {
        Stage {
            stepper: self,
            env,
            time_s,
            state,
            first: evaluate(self.params, self.input, env, time_s, state),
        }
    }

    /// Checks and integrates `steps` ticks from equilibrium, keeping the peaks.
    pub fn run(&self, env: Environment<'_>, steps: u32) -> Result<Outcome, String> {
        let mut state = initial(self.params, self.input);
        let mut out = Outcome::new(state);
        // Every later state has passed the same check in `advance`.
        self.check(&env, &state)
            .map_err(|e| format!("step 0: {e}"))?;
        for tick in 0..=steps {
            let stage = self.evaluate(env, self.time_s(tick), &state);
            out.record(&state, stage.observations());
            if tick < steps {
                let (next, report) = stage
                    .advance()
                    .map_err(|e| format!("step {}: {e}", tick + 1))?;
                out.intervals_at_limit += u32::from(report.limit_reached);
                state = next;
            }
        }
        out.state = state;
        Ok(out)
    }
}

/// The forces at one grid point, before the step that starts there.
pub struct Stage<'a> {
    stepper: &'a Stepper<'a>,
    env: Environment<'a>,
    time_s: f64,
    state: &'a State,
    first: Evaluation,
}

impl Stage<'_> {
    pub fn observations(&self) -> &Observations {
        &self.first.observations
    }

    /// Integrates one tick, checking every accepted internal state. The
    /// caller still owns the old state when this fails.
    pub fn advance(self) -> Result<(State, StepReport), String> {
        let Stepper {
            params,
            input,
            method,
            step_us,
            dt_s,
        } = *self.stepper;
        match method {
            // The first stage is the evaluation the observation came from.
            Method::Ros2w => ros2w_from(
                self.first,
                params,
                input,
                self.time_s,
                dt_s,
                self.state,
                self.env,
            ),
            // Evaluates its first stage again: it adds zero to the state,
            // which can change the sign of a zero.
            Method::Rk4 => {
                let mut next = *self.state;
                try_step_rk4_with(params, input, self.time_s, dt_s, &mut next, self.env)?;
                let count = method.substeps(step_us);
                let report = StepReport {
                    accepted: count,
                    finest_divisor: count,
                    limit_reached: false,
                };
                Ok((next, report))
            }
        }
    }
}

/// What a batch keeps of one trajectory: peaks over every grid point,
/// including the first, and the final state.
#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub state: State,
    /// External ticks with an unresolved split trigger at the finest span.
    pub intervals_at_limit: u32,
    pub peak_heave_m: f64,
    pub peak_roll_rad: f64,
    pub peak_pitch_rad: f64,
    pub peak_az_mps2: f64,
    pub min_fz_n: f64,
    pub max_compression_m: f64,
}

impl Outcome {
    fn new(state: State) -> Self {
        Self {
            state,
            intervals_at_limit: 0,
            peak_heave_m: 0.,
            peak_roll_rad: 0.,
            peak_pitch_rad: 0.,
            peak_az_mps2: 0.,
            min_fz_n: f64::INFINITY,
            max_compression_m: 0.,
        }
    }

    fn record(&mut self, state: &State, seen: &Observations) {
        self.peak_heave_m = self.peak_heave_m.max(state[idx::Z].abs());
        self.peak_roll_rad = self.peak_roll_rad.max(state[idx::ROLL].abs());
        self.peak_pitch_rad = self.peak_pitch_rad.max(state[idx::PITCH].abs());
        self.peak_az_mps2 = self.peak_az_mps2.max(seen.body_az_mps2.abs());
        for wheel in 0..4 {
            self.min_fz_n = self.min_fz_n.min(seen.tire_fz_n[wheel]);
            self.max_compression_m = self.max_compression_m.max(seen.compression_m[wheel].abs());
        }
    }
}
