//! The result of a run with its timings and checks.
use super::{Backend, Options, options::cpu_threads};
use crate::{Batch, Deviation, Metrics};
use serde::Serialize;
use std::time::Instant;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Timings {
    /// Total time inside execute, including calibration and rechecks.
    pub elapsed_ms: f64,
    pub device_setup_ms: f64,
    pub pilot_cpu_ms: f64,
    pub pilot_gpu_ms: f64,
    pub pilot_cases: usize,
    pub estimated_cpu_direct_ms: Option<f64>,
    pub estimated_auto_gpu_ms: Option<f64>,
    /// Time spent on a discarded full GPU attempt before CPU fallback.
    pub discarded_gpu_ms: f64,
    pub compute_ms: f64,
    pub verification_ms: f64,
    pub gpu_submissions: u64,
    pub max_gpu_interval_ms: f64,
    pub yields: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub index: usize,
    pub cpu_f64: Metrics,
    pub delta: Deviation,
}
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub requested: Options,
    pub backend: Backend,
    pub precision: &'static str,
    pub reason: String,
    pub cpu_threads: usize,
    pub adapter: Option<String>,
    pub timings: Timings,
    pub cases: usize,
    pub steps_per_case: u32,
    pub step_us: u32,
    pub selected_index: usize,
    /// Audit of the GPU values in `results`; empty and `None` for CPU values,
    /// also when they replace a rejected GPU attempt.
    pub cpu_rechecks: Vec<Check>,
    pub rechecks_passed: Option<bool>,
    #[serde(skip)]
    pub results: Vec<Metrics>,
}

impl Report {
    /// Describes a CPU run without results yet.
    pub(super) fn new(batch: &Batch, requested: Options) -> Self {
        Self {
            requested,
            backend: Backend::Cpu,
            precision: "f64",
            reason: "explicit".into(),
            cpu_threads: cpu_threads(requested.budget),
            adapter: None,
            timings: Timings::default(),
            cases: batch.count(),
            steps_per_case: batch.steps,
            step_us: batch.step_us,
            selected_index: 0,
            cpu_rechecks: Vec::new(),
            rechecks_passed: None,
            results: Vec::new(),
        }
    }
}

pub(super) fn elapsed(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}
