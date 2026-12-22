//! Safe co-simulation state machine. No pointers and no FFI.

use vms_engine::{Output, Params, State, observe, step_rk4};

/// Communication steps per second. Time is counted in integer steps.
const STEPS_PER_SECOND: f64 = 1000.0;
pub const STEP_S: f64 = 1.0 / STEPS_PER_SECOND;

/// Allowed difference between host time and the internal step count. Hosts that
/// add up 0.001 drift slowly; a wrong communication point is far larger.
pub const TIME_TOLERANCE_S: f64 = 1e-6;
/// Allowed difference of the communication step size from 1 ms.
pub const STEP_TOLERANCE_S: f64 = 1e-9;

pub const VR_ROAD_Z: u32 = 0;
pub const VR_BODY_AZ: u32 = 1;
pub const VR_TIRE_FZ: u32 = 2;
pub const VR_BODY_Z: u32 = 3;
pub const VR_WHEEL_Z: u32 = 4;

#[derive(Debug)]
pub enum Failure {
    /// The call had no effect and the simulation can continue.
    Discard(String),
    /// The instance must be reset or freed.
    Error(String),
}

pub type Outcome<T = ()> = Result<T, Failure>;

pub fn error<T>(message: impl Into<String>) -> Outcome<T> {
    Err(Failure::Error(message.into()))
}

pub fn discard<T>(message: impl Into<String>) -> Outcome<T> {
    Err(Failure::Discard(message.into()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Instantiated,
    Initializing,
    StepComplete,
    Terminated,
    Error,
}

#[derive(Clone, Copy)]
struct Experiment {
    stop_s: Option<f64>,
}

pub struct Model {
    phase: Phase,
    experiment: Option<Experiment>,
    params: Params,
    completed_steps: u64,
    state: State,
    road_z_m: f64,
    /// Input changed since the last completed step.
    input_pending: bool,
    /// Outputs at the last completed communication point.
    output: Output,
}

fn engine<T>(result: Result<T, vms_engine::Error>) -> Outcome<T> {
    result.or_else(|e| error(format!("engine: {e}")))
}

impl Model {
    pub fn new() -> Outcome<Self> {
        let params = Params::default();
        let state = State::default();
        Ok(Self {
            phase: Phase::Instantiated,
            experiment: None,
            params,
            completed_steps: 0,
            state,
            road_z_m: 0.0,
            input_pending: false,
            output: engine(observe(&params, &state, 0.0))?,
        })
    }

    pub fn fail(&mut self) {
        self.phase = Phase::Error;
    }

    fn require(&self, allowed: &[Phase], call: &str) -> Outcome {
        if allowed.contains(&self.phase) {
            Ok(())
        } else {
            error(format!("{call} is not allowed in state {:?}", self.phase))
        }
    }

    fn time_s(&self) -> f64 {
        self.completed_steps as f64 / STEPS_PER_SECOND
    }

    pub fn setup_experiment(&mut self, start_s: f64, stop_s: Option<f64>) -> Outcome {
        self.require(&[Phase::Instantiated], "fmi2SetupExperiment")?;
        if start_s != 0.0 {
            return error(format!("startTime must be 0, got {start_s}"));
        }
        if let Some(stop) = stop_s
            && !(stop.is_finite() && stop >= 0.0)
        {
            return error(format!(
                "stopTime must be finite and at least 0, got {stop}"
            ));
        }
        self.experiment = Some(Experiment { stop_s });
        Ok(())
    }

    pub fn enter_initialization(&mut self) -> Outcome {
        self.require(&[Phase::Instantiated], "fmi2EnterInitializationMode")?;
        if self.experiment.is_none() {
            return error("fmi2SetupExperiment must be called before initialization");
        }
        self.phase = Phase::Initializing;
        Ok(())
    }

    pub fn exit_initialization(&mut self) -> Outcome {
        self.require(&[Phase::Initializing], "fmi2ExitInitializationMode")?;
        self.output = engine(observe(&self.params, &self.state, self.road_z_m))?;
        self.input_pending = false;
        self.phase = Phase::StepComplete;
        Ok(())
    }

    pub fn terminate(&mut self) -> Outcome {
        self.require(&[Phase::StepComplete], "fmi2Terminate")?;
        self.phase = Phase::Terminated;
        Ok(())
    }

    pub fn reset(&mut self) -> Outcome {
        *self = Self::new()?;
        Ok(())
    }

    pub fn require_readable(&self) -> Outcome {
        self.require(
            &[
                Phase::Initializing,
                Phase::StepComplete,
                Phase::Terminated,
                Phase::Error,
            ],
            "fmi2GetXXX",
        )
    }

    pub fn require_writable(&self) -> Outcome {
        self.require(&[Phase::Initializing, Phase::StepComplete], "fmi2SetXXX")
    }

    pub fn real(&self, vr: u32) -> Outcome<f64> {
        self.require_readable()?;
        if vr == VR_ROAD_Z {
            return Ok(self.road_z_m);
        }
        if vr > VR_WHEEL_Z {
            return error(format!("unknown Real valueReference {vr}"));
        }
        let output = match self.phase {
            Phase::Initializing => engine(observe(&self.params, &self.state, self.road_z_m))?,
            Phase::StepComplete if self.input_pending => {
                return error("outputs cannot be read after fmi2SetReal until fmi2DoStep");
            }
            _ => self.output,
        };
        Ok(match vr {
            VR_BODY_AZ => output.body_az_mps2,
            VR_TIRE_FZ => output.tire_fz_n,
            VR_BODY_Z => self.state.body_z_m,
            _ => self.state.wheel_z_m,
        })
    }

    pub fn check_real_input(&self, vr: u32, value: f64) -> Outcome {
        self.require_writable()?;
        match vr {
            VR_ROAD_Z if value.is_finite() => Ok(()),
            VR_ROAD_Z => discard("road_z_m must be finite; the previous value is kept"),
            VR_BODY_AZ..=VR_WHEEL_Z => error(format!("valueReference {vr} is an output")),
            _ => error(format!("unknown Real valueReference {vr}")),
        }
    }

    pub fn set_real(&mut self, vr: u32, value: f64) -> Outcome {
        self.check_real_input(vr, value)?;
        self.road_z_m = value;
        self.input_pending = true;
        Ok(())
    }

    pub fn do_step(&mut self, point_s: f64, step_s: f64) -> Outcome {
        self.require(&[Phase::StepComplete], "fmi2DoStep")?;
        // Written so that NaN fails both comparisons.
        let near = |a: f64, b: f64, tolerance: f64| (a - b).abs() <= tolerance;
        let expected = self.time_s();
        if !near(point_s, expected, TIME_TOLERANCE_S) {
            return error(format!(
                "communication point {point_s} s does not match FMU time {expected} s"
            ));
        }
        if !near(step_s, STEP_S, STEP_TOLERANCE_S) {
            return error(format!(
                "communication step must be {STEP_S} s, got {step_s} s"
            ));
        }
        let next_step = self.completed_steps + 1;
        if let Some(stop) = self.experiment.and_then(|e| e.stop_s)
            && next_step as f64 / STEPS_PER_SECOND > stop + TIME_TOLERANCE_S
        {
            return error(format!("step would pass stopTime {stop} s"));
        }

        let road = self.road_z_m;
        let next = engine(step_rk4(&self.params, &self.state, STEP_S, [road; 3]))?;
        let output = engine(observe(&self.params, &next, road))?;
        self.state = next;
        self.output = output;
        self.completed_steps = next_step;
        self.input_pending = false;
        Ok(())
    }

    fn require_status(&self) -> Outcome {
        self.require(
            &[Phase::StepComplete, Phase::Terminated],
            "fmi2GetXXXStatus",
        )
    }

    pub fn last_successful_time(&self) -> Outcome<f64> {
        self.require_status()?;
        Ok(self.time_s())
    }

    pub fn unavailable_status(&self) -> Outcome {
        self.require_status()?;
        discard("requested status is not available")
    }

    /// The model never asks the host to end the simulation.
    pub fn wants_termination(&self) -> Outcome<bool> {
        self.require_status()?;
        Ok(false)
    }
}
