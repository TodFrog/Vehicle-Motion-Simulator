//! One grid per batch. Each column in the output corresponds to one complete
//! trajectory. Peaks always include the initial value and every accepted step.
use crate::quarter;
use serde::Serialize;
use vms_vehicle::{
    Environment, Input, Params, check_state, idx, initial, observe_with, profile::Profile,
    try_step_with,
};

pub enum Cases {
    Quarter(Vec<quarter::Case>),
    Full(Vec<(Params, Input)>),
    Profiled(Vec<(Params, Input)>, std::sync::Arc<Profile>),
}

pub struct Batch {
    pub cases: Cases,
    pub step_us: u32,
    pub steps: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Metrics {
    pub peak_az_mps2: f64,
    pub peak_heave_m: f64,
    pub min_fz_n: f64,
    pub max_compression_m: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_roll_rad: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_pitch_rad: Option<f64>,
    /// A refinement warning, independent of numerical failures or tolerance.
    #[serde(skip_serializing_if = "is_zero")]
    pub intervals_at_limit: u32,
    /// Retained for CPU/GPU endpoint checks. Not a time history.
    #[serde(skip)]
    pub final_state: Vec<f64>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl From<quarter::Outcome> for Metrics {
    fn from(o: quarter::Outcome) -> Self {
        Self {
            peak_az_mps2: o.peak_az_mps2,
            peak_heave_m: o.peak_heave_m,
            min_fz_n: o.min_fz_n,
            max_compression_m: o.max_compression_m,
            intervals_at_limit: 0,
            peak_roll_rad: None,
            peak_pitch_rad: None,
            final_state: o.state.to_vec(),
        }
    }
}

impl From<vms_gpu::Outcome> for Metrics {
    fn from(o: vms_gpu::Outcome) -> Self {
        Self {
            peak_az_mps2: o.peak_az_mps2,
            peak_heave_m: o.peak_heave_m,
            min_fz_n: o.min_fz_n,
            max_compression_m: o.max_compression_m,
            intervals_at_limit: o.intervals_at_limit,
            peak_roll_rad: Some(o.peak_roll_rad),
            peak_pitch_rad: Some(o.peak_pitch_rad),
            final_state: o.state.to_vec(),
        }
    }
}

impl Batch {
    fn profile(&self) -> Option<&Profile> {
        match &self.cases {
            Cases::Profiled(_, road) => Some(road),
            _ => None,
        }
    }
    pub(crate) fn validate_inputs(&self, gpu: bool) -> Result<(), String> {
        match &self.cases {
            Cases::Quarter(q) => quarter::preflight(q, self.step_us, self.steps, gpu),
            Cases::Full(f) | Cases::Profiled(f, _) if gpu => {
                vms_gpu::preflight_with(f, self.step_us, self.steps, self.profile())
            }
            Cases::Full(f) | Cases::Profiled(f, _) => {
                f.iter().enumerate().try_for_each(|(i, (p, u))| {
                    vms_vehicle::validate(p, u, self.step_us)
                        .and_then(|_| {
                            if let Some(road) = self.profile() {
                                road.validate_step(
                                    u.speed_kmh / 3.6,
                                    f64::from(self.step_us) * 1e-6,
                                )?;
                            }
                            Ok(())
                        })
                        .map_err(|e| format!("case {i}: {e}"))
                })
            }
        }
    }
    pub fn count(&self) -> usize {
        match &self.cases {
            Cases::Quarter(q) => q.len(),
            Cases::Full(f) | Cases::Profiled(f, _) => f.len(),
        }
    }
    pub fn total_steps(&self) -> u64 {
        self.count() as u64 * u64::from(self.steps)
    }
    pub(crate) fn reference(&self, index: usize) -> Result<Metrics, String> {
        match &self.cases {
            Cases::Quarter(q) => quarter::cpu(&q[index], self.step_us, self.steps).map(Into::into),
            Cases::Full(f) | Cases::Profiled(f, _) => {
                let (p, input) = &f[index];
                vms_vehicle::validate(p, input, self.step_us)?;
                let env = Environment {
                    profile: self.profile(),
                    ..Default::default()
                };
                let mut state = initial(p, input);
                let dt = f64::from(self.step_us) * 1e-6;
                let mut out = vms_gpu::Outcome {
                    state,
                    intervals_at_limit: 0,
                    peak_heave_m: 0.,
                    peak_roll_rad: 0.,
                    peak_pitch_rad: 0.,
                    peak_az_mps2: 0.,
                    min_fz_n: f64::INFINITY,
                    max_compression_m: 0.,
                };
                for tick in 0..=self.steps {
                    let t = f64::from(tick) * dt;
                    check_state(&state)
                        .and_then(|_| env.check_step(p, &state, dt))
                        .map_err(|e| format!("step {tick}: {e}"))?;
                    let obs = observe_with(p, input, t, &state, env);
                    out.peak_heave_m = out.peak_heave_m.max(state[idx::Z].abs());
                    out.peak_roll_rad = out.peak_roll_rad.max(state[idx::ROLL].abs());
                    out.peak_pitch_rad = out.peak_pitch_rad.max(state[idx::PITCH].abs());
                    out.peak_az_mps2 = out.peak_az_mps2.max(obs.body_az_mps2.abs());
                    for wheel in 0..4 {
                        out.min_fz_n = out.min_fz_n.min(obs.tire_fz_n[wheel]);
                        out.max_compression_m =
                            out.max_compression_m.max(obs.compression_m[wheel].abs());
                    }
                    if tick < self.steps {
                        let report = try_step_with(p, input, t, dt, &mut state, env)
                            .map_err(|e| format!("step {}: {e}", tick + 1))?;
                        out.intervals_at_limit += u32::from(report.limit_reached);
                    }
                }
                out.state = state;
                Ok(out.into())
            }
        }
    }
}

pub(crate) enum Device {
    Quarter(quarter::Gpu),
    Full(vms_gpu::Gpu),
}
impl Device {
    pub fn new(batch: &Batch) -> Result<Self, String> {
        match &batch.cases {
            Cases::Quarter(_) => quarter::Gpu::new().map(Self::Quarter),
            Cases::Full(f) | Cases::Profiled(f, _) => vms_gpu::Gpu::new_for(f).map(Self::Full),
        }
    }
    pub fn name(&self) -> &str {
        match self {
            Self::Quarter(a) => a.name(),
            Self::Full(a) => a.name(),
        }
    }
    pub fn run(
        &mut self,
        batch: &Batch,
        n: usize,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<Metrics>, String> {
        let dt = batch.step_us;
        let ticks = batch.steps;
        match (self, &batch.cases) {
            (Self::Full(device), Cases::Full(f) | Cases::Profiled(f, _)) => device
                .run_with(&f[..n], dt, ticks, batch.profile(), progress)
                .map(|v| v.into_iter().map(Into::into).collect()),
            (Self::Quarter(device), Cases::Quarter(q)) => device
                .run(&q[..n], dt, ticks, progress)
                .map(|v| v.into_iter().map(Into::into).collect()),
            _ => Err("device and workload model differ".into()),
        }
    }
}

/// Mixed absolute and relative engineering guardrails for search, not a
/// vehicle validation claim. Error is measured against this run's CPU f64.
#[derive(Default, Clone, Debug, Serialize)]
pub struct Deviation {
    pub peak_az_mps2: f64,
    pub peak_heave_m: f64,
    pub peak_roll_rad: f64,
    pub peak_pitch_rad: f64,
    pub min_fz_n: f64,
    pub max_compression_m: f64,
    pub final_position_m: f64,
    pub final_yaw_rate_radps: f64,
    pub final_tire_deformation_m: f64,
    pub max_scaled_error: f64,
}
impl Deviation {
    pub fn between(cpu: &Metrics, gpu: &Metrics) -> Self {
        let mut diff = Self::default();
        let full = cpu.peak_roll_rad.is_some();
        for m in [cpu, gpu] {
            if m.peak_roll_rad.is_some() != full
                || m.peak_pitch_rad.is_some() != full
                || m.final_state.len() != if full { 36 } else { 4 }
                || !m.final_state.iter().all(|x| x.is_finite())
            {
                diff.max_scaled_error = f64::INFINITY;
                return diff;
            }
        }
        let mut delta = |a: f64, b: f64, abs_tol: f64, rel_tol: f64| {
            if !a.is_finite() || !b.is_finite() {
                diff.max_scaled_error = f64::INFINITY;
                return f64::INFINITY;
            }
            let error = (a - b).abs();
            diff.max_scaled_error = diff
                .max_scaled_error
                .max(error / (abs_tol + rel_tol * a.abs()));
            error
        };
        diff.peak_az_mps2 = delta(cpu.peak_az_mps2, gpu.peak_az_mps2, 0.01, 0.005);
        diff.peak_heave_m = delta(cpu.peak_heave_m, gpu.peak_heave_m, 0.0001, 0.005);
        diff.min_fz_n = delta(cpu.min_fz_n, gpu.min_fz_n, 5.0, 0.005);
        diff.max_compression_m = delta(cpu.max_compression_m, gpu.max_compression_m, 0.0001, 0.005);
        if let (Some(roll), Some(other)) = (cpu.peak_roll_rad, gpu.peak_roll_rad) {
            diff.peak_roll_rad = delta(roll, other, 0.00005, 0.005);
            diff.peak_pitch_rad = delta(
                cpu.peak_pitch_rad.unwrap_or_default(),
                gpu.peak_pitch_rad.unwrap_or_default(),
                0.00005,
                0.005,
            );
            let a = &cpu.final_state;
            let b = &gpu.final_state;
            diff.final_position_m = delta(
                0.,
                (a[idx::X] - b[idx::X]).hypot(a[idx::Y] - b[idx::Y]),
                0.01,
                0.,
            );
            // Remaining endpoint channels, including both relaxation states
            // per wheel. XY and yaw rate have separate guards.
            for i in 2..a.len() {
                if i == idx::R {
                    continue;
                }
                let tol = match i {
                    2..=9 => 1e-4,
                    10..=13 => 0.01,
                    24..=27 => 0.02,
                    28.. => 1e-5,
                    _ => 0.002,
                };
                let error = delta(a[i], b[i], tol, 0.005);
                if i >= idx::TIRE_UX {
                    diff.final_tire_deformation_m = diff.final_tire_deformation_m.max(error);
                }
            }
            diff.final_yaw_rate_radps = delta(a[idx::R], b[idx::R], 0.0002, 0.005);
        }
        diff
    }
    pub fn within_limits(&self) -> bool {
        self.max_scaled_error <= 1.0
    }
    pub(crate) fn merge(&mut self, other: &Self) {
        macro_rules! merge_fields {
            ($($key:ident),+) => {$(self.$key=self.$key.max(other.$key);)+};
        }
        merge_fields!(
            peak_az_mps2,
            peak_heave_m,
            peak_roll_rad,
            peak_pitch_rad,
            min_fz_n,
            max_compression_m,
            final_position_m,
            final_yaw_rate_radps,
            final_tire_deformation_m,
            max_scaled_error
        );
    }
}
