//! Repeated measurements of both backends on one grid.
use super::{
    Backend, Budget, Code, Failure, Phase, Result, Timings,
    audit::full_audit,
    cpu::cpu,
    hardware::Hardware,
    options::{Notify, cpu_threads},
    policy::preflight,
    report::elapsed,
};
use crate::{Batch, Deviation};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

#[derive(Debug, Serialize)]
pub struct Benchmark {
    /// The speed ratios compare separate backend passes. A long GPU run
    /// additionally incurs the full CPU pass in the user-facing dispatcher.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speedup_scope: Option<&'static str>,
    pub adapter: String,
    pub cases: usize,
    pub steps_per_case: u32,
    pub step_us: u32,
    pub cpu_threads: usize,
    pub budget: Budget,
    pub device_setup_ms: f64,
    pub cpu_ms: Vec<f64>,
    pub gpu_ms: Vec<f64>,
    pub cpu_cold_ms: f64,
    pub gpu_first_dispatch_ms: f64,
    pub cpu_median_ms: f64,
    pub gpu_median_ms: f64,
    pub gpu_cold_ms: f64,
    pub speedup_warm: f64,
    pub speedup_cold: f64,
    pub max_interval_ms: f64,
    pub submissions: u64,
    pub max_abs_error: Deviation,
    pub cases_outside_tolerance: usize,
    pub outside_indices: Vec<usize>,
    /// Distinct affected cases, counting cold and repeated runs only once.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refinement_warnings: Vec<RefinementWarning>,
    pub within_tolerance: bool,
}
/// Per-case maximum over repeated measurements. Counts are diagnostic:
/// f32 and f64 may choose different substeps near a split threshold.
#[derive(Debug, Serialize)]
pub struct RefinementWarning {
    pub index: usize,
    pub cpu_intervals_at_limit: u32,
    pub gpu_intervals_at_limit: u32,
}

fn median(v: &[f64]) -> f64 {
    let mut a = v.to_vec();
    a.sort_by(f64::total_cmp);
    a[(a.len() - 1) / 2].midpoint(a[a.len() / 2])
}

/// Repeats the exact same materialized grid on both backends. GPU timing
/// includes staging, upload, execution, CPU waits and decoded readback.
pub fn benchmark(
    batch: &Batch,
    repeat: u32,
    budget: Budget,
    notify: Notify<'_>,
) -> Result<Benchmark> {
    preflight(batch, Backend::Gpu)?;
    if !(1..=15).contains(&repeat) {
        return Err(Failure::new(Code::InvalidInput, "repeat must be in 1..=15"));
    }
    let mut timing = Timings::default();
    let mut hardware = Hardware::start(&mut timing, batch, notify)?;
    let threads = cpu_threads(budget);
    let mut cpu_ms = Vec::new();
    let mut gpu_ms = Vec::new();
    let mut max_abs_error = Deviation::default();
    let mut failed = BTreeSet::new();
    let mut warnings = BTreeMap::new();
    // The first observation is charged to the cold measurement only.
    // Always compare every result, including the initial observations.
    for iteration in 0..=repeat {
        let mut a = Vec::new();
        let mut b = Vec::new();
        for pass in 0..2 {
            let t = Instant::now();
            if (iteration + pass) % 2 == 0 {
                a = cpu(batch, batch.count(), threads, Phase::BenchmarkCpu, notify)?;
                cpu_ms.push(elapsed(t));
            } else {
                b = hardware.execute(
                    batch,
                    batch.count(),
                    budget,
                    Phase::BenchmarkGpu,
                    &mut timing,
                    notify,
                )?;
                gpu_ms.push(elapsed(t));
            }
        }
        for (index, (ca, cb)) in a.iter().zip(b.iter()).enumerate() {
            if ca.intervals_at_limit > 0 || cb.intervals_at_limit > 0 {
                let w = warnings.entry(index).or_insert(RefinementWarning {
                    index,
                    cpu_intervals_at_limit: 0,
                    gpu_intervals_at_limit: 0,
                });
                w.cpu_intervals_at_limit = w.cpu_intervals_at_limit.max(ca.intervals_at_limit);
                w.gpu_intervals_at_limit = w.gpu_intervals_at_limit.max(cb.intervals_at_limit);
            }
            let err = Deviation::between(ca, cb);
            max_abs_error.merge(&err);
            if !err.within_limits() {
                failed.insert(index);
            }
        }
    }
    let cpu_cold_ms = cpu_ms.remove(0);
    let gpu_first_dispatch_ms = gpu_ms.remove(0);
    let cpu_median_ms = median(&cpu_ms);
    let gpu_median_ms = median(&gpu_ms);
    let gpu_cold_ms = timing.device_setup_ms + gpu_first_dispatch_ms;
    Ok(Benchmark {
        speedup_scope: full_audit(batch)
            .then_some("backend_only_excludes_mandatory_full_cpu_audit"),
        adapter: hardware.name().to_owned(),
        cases: batch.count(),
        steps_per_case: batch.steps,
        step_us: batch.step_us,
        cpu_threads: threads,
        budget,
        device_setup_ms: timing.device_setup_ms,
        speedup_warm: cpu_median_ms / gpu_median_ms.max(1e-9),
        speedup_cold: cpu_cold_ms / gpu_cold_ms.max(1e-9),
        cpu_cold_ms,
        gpu_first_dispatch_ms,
        cpu_ms,
        gpu_ms,
        cpu_median_ms,
        gpu_median_ms,
        gpu_cold_ms,
        max_interval_ms: timing.max_gpu_interval_ms,
        submissions: timing.gpu_submissions,
        max_abs_error,
        within_tolerance: failed.is_empty(),
        cases_outside_tolerance: failed.len(),
        refinement_warnings: warnings.into_values().collect(),
        outside_indices: failed.into_iter().take(32).collect(),
    })
}
