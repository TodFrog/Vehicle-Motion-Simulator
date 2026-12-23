//! Local scheduling. A single OS lease is shared by the CLI and GUI across
//! working directories. Each submitted GPU segment completes before we decide
//! whether to continue, yield to rendering or stop.
use crate::{Batch, Deviation, Device, Metrics};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions, TryLockError};
use std::time::{Duration, Instant};
use std::{env, thread};
pub use vms_gpu::MAX_FULL_GPU_US;

/// Only full-car runs through 10 s are eligible for a sampled CPU audit.
pub const SAMPLED_FULL_GPU_US: u32 = 10_000_000;

fn full_audit(batch: &Batch) -> bool {
    !matches!(batch.cases, crate::Cases::Quarter(_))
        && u64::from(batch.steps) * u64::from(batch.step_us) > u64::from(SAMPLED_FULL_GPU_US)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Cpu,
    Gpu,
    #[default]
    Auto,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Budget {
    Background,
    #[default]
    Balanced,
    Throughput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Proceed,
    Yield,
    Cancel,
}

#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
}
type Notify<'a> = &'a mut dyn FnMut(Progress) -> Decision;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub backend: Backend,
    pub budget: Budget,
}

#[derive(Debug)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}
type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    fn new(code: &'static str, msg: impl ToString) -> Self {
        Self {
            code,
            message: msg.to_string(),
        }
    }
    fn cancelled() -> Self {
        Self::new("CANCELLED", "stopped at a work boundary")
    }
    fn gpu(error: vms_gpu::Error) -> Self {
        match error {
            vms_gpu::Error::Cancelled => Self::cancelled(),
            vms_gpu::Error::Failed(message) => Self::new("GPU_EXECUTION_FAILED", message),
        }
    }
}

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
    fn new(batch: &Batch, requested: Options) -> Self {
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

fn elapsed(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}
fn cpu_threads(budget: Budget) -> usize {
    let n = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    match budget {
        Budget::Background => (n / 3).max(1),
        Budget::Balanced => n.saturating_sub(2).max(1),
        Budget::Throughput => n,
    }
}
fn notify_at(notify: Notify<'_>, phase: &'static str, done: u64, total: u64) -> Result<Decision> {
    let signal = notify(Progress { phase, done, total });
    if signal == Decision::Cancel {
        return Err(Failure::cancelled());
    }
    Ok(signal)
}

fn lease() -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(env::temp_dir().join("vms-compute-v1.lock"))
        .map_err(|e| Failure::new("GPU_LOCK_ERROR", e))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Failure::new(
            "GPU_BUSY",
            "another VMS process owns the GPU compute lease",
        )),
        Err(TryLockError::Error(e)) => Err(Failure::new("GPU_LOCK_ERROR", e)),
    }
}

fn reference(batch: &Batch, case: usize) -> Result<Metrics> {
    batch
        .reference(case)
        .map_err(|e| Failure::new("NUMERICAL_FAILURE", format!("case {case}: {e}")))
}

fn cpu(
    batch: &Batch,
    n: usize,
    threads: usize,
    phase: &'static str,
    notify: Notify<'_>,
) -> Result<Vec<Metrics>> {
    let total = n as u64 * u64::from(batch.steps);
    let mut values = Vec::with_capacity(n);
    notify_at(notify, phase, 0, total)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads.min(n))
        .thread_name(|i| format!("vms-cpu-{i}"))
        .build()
        .map_err(|e| Failure::new("CPU_POOL_ERROR", e))?;
    // Keep only a small number of jobs per worker outstanding between UI checks.
    let chunk = threads * (32768 / batch.steps as usize).clamp(1, 32);
    for start in (0..n).step_by(chunk) {
        let end = (start + chunk).min(n);
        let part: Result<Vec<_>> = pool.install(|| {
            (start..end)
                .into_par_iter()
                .map(|j| reference(batch, j))
                .collect()
        });
        values.extend(part?);
        if notify_at(notify, phase, end as u64 * u64::from(batch.steps), total)? == Decision::Yield
        {
            thread::sleep(Duration::from_millis(4));
        }
    }
    Ok(values)
}

struct Hardware {
    device: Device,
    _lease: File,
}

impl Hardware {
    fn start(timings: &mut Timings, batch: &Batch, notify: Notify<'_>) -> Result<Self> {
        notify_at(notify, "adapter", 0, 1)?;
        let guard = lease()?;
        let start = Instant::now();
        let device = Device::new(batch).map_err(|e| Failure::new("BACKEND_UNAVAILABLE", e));
        timings.device_setup_ms = elapsed(start);
        notify_at(notify, "adapter", 1, 1)?;
        Ok(Self {
            device: device?,
            _lease: guard,
        })
    }

    fn execute(
        &mut self,
        batch: &Batch,
        n: usize,
        budget: Budget,
        phase: &'static str,
        timing: &mut Timings,
        notify: Notify<'_>,
    ) -> Result<Vec<Metrics>> {
        let mut last = Instant::now();
        let mut best_per_step = f64::INFINITY;
        let mut previous = 0;
        let mut sleep_credit = 0.;
        let mut submissions = 0;
        let values = self
            .device
            .run(batch, n, &mut |done, total| {
                let elapsed_ms = elapsed(last);
                let signal = notify(Progress { phase, done, total });
                if signal == Decision::Cancel {
                    return false;
                }
                if done > previous {
                    submissions += 1;
                    timing.gpu_submissions += 1;
                    timing.max_gpu_interval_ms = timing.max_gpu_interval_ms.max(elapsed_ms);
                    let per_step = elapsed_ms / (done - previous) as f64;
                    // An application that is not rendering still yields if command
                    // latency rises markedly. Never queue the entire sweep at once.
                    let late = submissions > 3 && elapsed_ms > 3. && per_step > best_per_step * 2.5;
                    best_per_step = (best_per_step * 1.02).min(per_step);
                    if done < total {
                        sleep_credit += match budget {
                            Budget::Background => elapsed_ms.min(6.),
                            Budget::Balanced => 0.15 * elapsed_ms.min(6.),
                            Budget::Throughput => 0.,
                        };
                        if signal == Decision::Yield || (late && budget != Budget::Throughput) {
                            sleep_credit += if signal == Decision::Yield { 6. } else { 2. };
                        }
                        if sleep_credit >= 1.0 {
                            let pause = sleep_credit.min(12.);
                            thread::sleep(Duration::from_secs_f64(pause / 1000.));
                            sleep_credit = 0.;
                            timing.yields += 1;
                        }
                    }
                }
                previous = done;
                last = Instant::now();
                true
            })
            .map_err(Failure::gpu)?;
        if values.len() != n {
            return Err(Failure::new(
                "GPU_EXECUTION_FAILED",
                "incomplete GPU readback",
            ));
        }
        Ok(values)
    }
}

fn selected(values: &[Metrics]) -> usize {
    values
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.peak_az_mps2.total_cmp(&b.peak_az_mps2))
        .unwrap()
        .0
}
fn audit(
    batch: &Batch,
    values: &[Metrics],
    threads: usize,
    notify: Notify<'_>,
) -> Result<Vec<Check>> {
    let n = values.len();
    if n != batch.count() {
        return Err(Failure::new(
            "GPU_EXECUTION_FAILED",
            "incomplete GPU audit input",
        ));
    }
    if full_audit(batch) {
        // Reuse the budgeted CPU path with cancellation at each work boundary.
        let references = cpu(batch, n, threads, "recheck", notify)?;
        if references.len() != n {
            return Err(Failure::new("GPU_EXECUTION_FAILED", "incomplete CPU audit"));
        }
        return Ok(references
            .into_iter()
            .enumerate()
            .map(|(index, cpu_f64)| Check {
                index,
                delta: Deviation::between(&cpu_f64, &values[index]),
                cpu_f64,
            })
            .collect());
    }
    let mut indices = vec![0, n / 2, n - 1, selected(values)];
    indices.sort_unstable();
    indices.dedup();
    let mut checks = Vec::new();
    for &i in &indices {
        notify_at(notify, "recheck", checks.len() as u64, indices.len() as u64)?;
        let cpu_f64 = reference(batch, i)?;
        let delta = Deviation::between(&cpu_f64, &values[i]);
        checks.push(Check {
            index: i,
            cpu_f64,
            delta,
        });
    }
    notify_at(
        notify,
        "recheck",
        indices.len() as u64,
        indices.len() as u64,
    )?;
    Ok(checks)
}

fn check_grid(b: &Batch) -> Result<()> {
    if b.count() == 0
        || b.count() > 65_536
        || b.steps == 0
        || b.steps > 200_000
        || b.step_us == 0
        || b.total_steps() > 500_000_000
    {
        return Err(Failure::new(
            "WORK_LIMIT",
            "expected 1..65536 cases, 1..200000 ticks and at most 500000000 case-steps",
        ));
    }
    Ok(())
}

/// Pure validation. Auto may use CPU for any input outside the GPU domain.
/// Device presence, the lease and runtime numerical checks are separate.
pub fn preflight(batch: &Batch, backend: Backend) -> Result<()> {
    check_grid(batch)?;
    batch
        .validate_inputs(backend == Backend::Gpu)
        .map_err(|e| Failure::new("INVALID_INPUT", e))
}

fn pilot_size(batch: &Batch) -> usize {
    (batch.count() / 8)
        .clamp(1, 1024)
        .min((8_000_000 / batch.steps as usize).max(1))
}

fn pilot_eligible(batch: &Batch) -> bool {
    // Expensive transient tire grids can repay setup earlier than the
    // baseline models. This only permits a pilot, never forces the GPU.
    if batch.total_steps() < 2_000_000 || batch.count() < 1024 {
        return false;
    }
    batch.count() >= 2048
        || match &batch.cases {
            crate::Cases::Full(rows) | crate::Cases::Profiled(rows, _) => {
                rows.iter().all(|(params, _)| params.tire.is_some())
            }
            crate::Cases::Quarter(_) => false,
        }
}

/// Compare doing the entire job directly on CPU with the end-to-end cost of
/// auto taking the GPU path. Both pilots are discarded. The sequential audit
/// costs at most four trajectories, estimated from parallel CPU throughput.
/// Prefix timing and linear scaling are heuristics, not measured speedups.
fn prefer_gpu(t: &mut Timings, cases: usize, threads: usize) -> bool {
    let n = t.pilot_cases as f64;
    let factor = cases as f64 / n;
    let direct = t.pilot_cpu_ms * factor;
    let audit = 4. * t.pilot_cpu_ms * (threads.min(t.pilot_cases) as f64) / n;
    let automatic =
        t.device_setup_ms + t.pilot_cpu_ms + t.pilot_gpu_ms + t.pilot_gpu_ms * factor + audit;
    t.estimated_cpu_direct_ms = Some(direct);
    t.estimated_auto_gpu_ms = Some(automatic);
    direct > 1.2 * automatic
}

fn require_tolerance(checks: &[Check]) -> Result<()> {
    if let Some(worst) = checks
        .iter()
        .filter(|c| !c.delta.within_limits())
        .max_by(|a, b| {
            a.delta
                .max_scaled_error
                .total_cmp(&b.delta.max_scaled_error)
        })
    {
        return Err(Failure::new(
            "GPU_TOLERANCE_FAILED",
            format!(
                "case {}: CPU f64 recheck max_scaled_error = {} exceeds 1.0. Use CPU for this grid.",
                worst.index, worst.delta.max_scaled_error
            ),
        ));
    }
    Ok(())
}

/// Makes GPU values the result of the report once the CPU audit accepts them.
fn adopt(
    report: &mut Report,
    batch: &Batch,
    values: Vec<Metrics>,
    notify: Notify<'_>,
) -> Result<()> {
    let t = Instant::now();
    let checks = audit(batch, &values, report.cpu_threads, notify);
    report.timings.verification_ms = elapsed(t);
    let checks = checks?;
    // On an error the report stays that of the CPU run that replaces these
    // values. The reason names the worst rejected case.
    require_tolerance(&checks)?;
    report.cpu_rechecks = checks;
    report.rechecks_passed = Some(true);
    if full_audit(batch) {
        report.reason = "explicit_gpu_all_cases_cpu_verified".into();
    }
    report.results = values;
    report.backend = Backend::Gpu;
    report.precision = "f32";
    Ok(())
}

pub fn execute(batch: &Batch, requested: Options, notify: Notify<'_>) -> Result<Report> {
    let start = Instant::now();
    preflight(batch, requested.backend)?;
    let mut report = Report::new(batch, requested);
    let auto = requested.backend == Backend::Auto;
    // A mandatory full CPU pass already costs at least the direct CPU work.
    // Avoid both pilots and never extrapolate a four-case audit to this path.
    if auto && full_audit(batch) {
        report.reason = "long_full_car_direct_cpu".into();
    } else if auto && !pilot_eligible(batch) {
        report.reason = "small_batch".into();
    } else if requested.backend != Backend::Cpu {
        let attempt = (|| -> Result<()> {
            if auto && let Err(e) = preflight(batch, Backend::Gpu) {
                report.reason = format!("cpu_fallback: GPU ineligible: {}", e.message);
                return Ok(());
            }
            let mut hardware = Hardware::start(&mut report.timings, batch, notify)?;
            report.adapter = Some(hardware.device.name().to_owned());
            if auto {
                // Same prefix on the two backends, no change of precision or
                // device halfway through the reported simulation.
                let n = pilot_size(batch);
                report.timings.pilot_cases = n;
                let t = Instant::now();
                let baseline = cpu(batch, n, report.cpu_threads, "pilot_cpu", notify)?;
                report.timings.pilot_cpu_ms = elapsed(t);
                let t = Instant::now();
                let test = hardware.execute(
                    batch,
                    n,
                    requested.budget,
                    "pilot_gpu",
                    &mut report.timings,
                    notify,
                );
                report.timings.pilot_gpu_ms = elapsed(t);
                let test = test?;
                if !baseline
                    .iter()
                    .zip(&test)
                    .all(|(a, b)| Deviation::between(a, b).within_limits())
                {
                    report.reason = "pilot_outside_tolerance".into();
                    return Ok(());
                }
                if !prefer_gpu(&mut report.timings, batch.count(), report.cpu_threads) {
                    report.reason = "pilot_no_clear_speedup".into();
                    return Ok(());
                }
                report.reason = "pilot_within_tolerance_estimated_gpu_advantage".into();
            }
            let t = Instant::now();
            let values = hardware.execute(
                batch,
                batch.count(),
                requested.budget,
                "gpu",
                &mut report.timings,
                notify,
            );
            report.timings.compute_ms = elapsed(t);
            let values = values?;
            // Release the device and exclusive GPU lease before CPU verification.
            drop(hardware);
            adopt(&mut report, batch, values, notify)
        })();
        if let Err(e) = attempt {
            if e.code == "CANCELLED" || !auto {
                return Err(e);
            }
            report.reason = format!("cpu_fallback: {}: {}", e.code, e.message);
        }
    }
    if report.backend == Backend::Cpu {
        report.timings.discarded_gpu_ms = report.timings.compute_ms;
        let t = Instant::now();
        report.results = cpu(batch, batch.count(), report.cpu_threads, "cpu", notify)?;
        report.timings.compute_ms = elapsed(t);
    }
    report.selected_index = selected(&report.results);
    report.timings.elapsed_ms = elapsed(start);
    Ok(report)
}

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
        return Err(Failure::new("INVALID_INPUT", "repeat must be in 1..=15"));
    }
    let mut timing = Timings::default();
    let mut hardware = Hardware::start(&mut timing, batch, notify)?;
    let threads = cpu_threads(budget);
    let mut cpu_ms = Vec::new();
    let mut gpu_ms = Vec::new();
    let mut max_abs_error = Deviation::default();
    let mut failed = std::collections::BTreeSet::new();
    let mut warnings = std::collections::BTreeMap::new();
    // The first observation is charged to the cold measurement only.
    // Always compare every result, including the initial observations.
    for iteration in 0..=repeat {
        let mut a = Vec::new();
        let mut b = Vec::new();
        for pass in 0..2 {
            let t = Instant::now();
            if (iteration + pass) % 2 == 0 {
                a = cpu(batch, batch.count(), threads, "benchmark_cpu", notify)?;
                cpu_ms.push(elapsed(t));
            } else {
                b = hardware.execute(
                    batch,
                    batch.count(),
                    budget,
                    "benchmark_gpu",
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
        adapter: hardware.device.name().to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cases, quarter};
    use vms_vehicle::{Input, Params};

    fn full(n: usize, step_us: u32, steps: u32) -> Batch {
        Batch {
            cases: Cases::Full(
                (0..n)
                    .map(|i| {
                        (
                            Params::default(),
                            Input {
                                speed_kmh: 40. + (i % 60) as f64,
                                ..Input::default()
                            },
                        )
                    })
                    .collect(),
            ),
            step_us,
            steps,
        }
    }

    #[test]
    fn cpu_order_is_thread_independent_and_cancel_discards_partial_results() {
        let batch = full(70, 1000, 34);
        let mut go = |_: Progress| Decision::Proceed;
        let serial = cpu(&batch, 70, 1, "cpu", &mut go).unwrap();
        let parallel = cpu(&batch, 70, 3, "cpu", &mut go).unwrap();
        assert_eq!(serial, parallel);
        assert_ne!(serial[0].final_state, serial[1].final_state);
        let err = cpu(&batch, 70, 1, "cpu", &mut |p| {
            if p.done > 0 {
                assert!(p.done < p.total);
                Decision::Cancel
            } else {
                Decision::Proceed
            }
        })
        .unwrap_err();
        assert_eq!(err.code, "CANCELLED");
    }

    #[test]
    fn only_a_cancelled_run_is_reported_as_cancelled() {
        assert_eq!(Failure::gpu(vms_gpu::Error::Cancelled).code, "CANCELLED");
        let failed = Failure::gpu("CANCELLED".into());
        assert_eq!(failed.code, "GPU_EXECUTION_FAILED");
    }

    #[test]
    fn preflight_distinguishes_invalid_and_cpu_only() {
        for batch in [full(1, 99, 200), full(1, 1000, 15001), full(1, 100, 40001)] {
            for b in [Backend::Cpu, Backend::Auto] {
                preflight(&batch, b).unwrap();
            }
            assert_eq!(
                preflight(&batch, Backend::Gpu).unwrap_err().code,
                "INVALID_INPUT"
            );
            let no_device = |_: Progress| panic!("must not initialize hardware");
            assert!(benchmark(&batch, 1, Budget::Throughput, &mut { no_device }).is_err());
            assert!(
                execute(
                    &batch,
                    Options {
                        backend: Backend::Gpu,
                        ..Default::default()
                    },
                    &mut { no_device }
                )
                .is_err()
            );
        }
        let tiny = Batch {
            cases: Cases::Quarter(vec![quarter::Case {
                params: Default::default(),
                speed_kmh: 36.,
                front_distance_m: 0.,
                length_m: 1.,
                height_m: 1e-50,
            }]),
            step_us: 1000,
            steps: 200,
        };
        preflight(&tiny, Backend::Cpu).unwrap();
        assert!(preflight(&tiny, Backend::Gpu).is_err());
        for b in [Backend::Cpu, Backend::Auto, Backend::Gpu] {
            assert!(preflight(&full(0, 1000, 100), b).is_err());
            assert!(preflight(&full(1, 1000, 200001), b).is_err());
            assert!(preflight(&full(1, 1001, 100), b).is_err());
            preflight(&full(1, 1000, 10000), b).unwrap();
        }
    }

    #[test]
    fn extended_full_car_gpu_requires_complete_cancellable_verification() {
        let short = full(6, 1000, 10_000);
        let long = full(6, 1000, 10_001);
        for b in [&short, &long, &full(1, 375, 40_000), &full(1, 1000, 15_000)] {
            preflight(b, Backend::Gpu).unwrap();
        }
        assert!(!full_audit(&short));
        assert!(full_audit(&long));
        let mut go = |_: Progress| Decision::Proceed;
        let mut values = cpu(&long, long.count(), 2, "cpu", &mut go).unwrap();
        let missing = audit(&long, &values[..5], 2, &mut go).unwrap_err();
        assert_eq!(missing.code, "GPU_EXECUTION_FAILED");
        let cancelled = audit(&long, &values, 1, &mut |p| {
            assert_eq!(p.phase, "recheck");
            if p.done > 0 {
                assert!(p.done < p.total);
                Decision::Cancel
            } else {
                Decision::Proceed
            }
        })
        .unwrap_err();
        assert_eq!(cancelled.code, "CANCELLED");
        // A case outside the former first/middle/last/selected sample.
        let bad = if selected(&values) == 1 { 2 } else { 1 };
        values[bad].final_state[0] += 0.02;
        let checked = audit(&long, &values, 2, &mut go).unwrap();
        assert!(checked.iter().map(|c| c.index).eq(0..long.count()));
        assert_eq!(
            require_tolerance(&checked).unwrap_err().code,
            "GPU_TOLERANCE_FAILED"
        );
        let report = execute(&long, Options::default(), &mut |p| {
            assert_eq!(p.phase, "cpu");
            Decision::Proceed
        })
        .unwrap();
        assert_eq!(report.backend, Backend::Cpu);
        assert_eq!(report.reason, "long_full_car_direct_cpu");
        assert_eq!(report.timings.pilot_cases, 0);
        let err = execute(&full(2048, 1000, 13_000), Options::default(), &mut |p| {
            assert_eq!(p.phase, "cpu");
            Decision::Cancel
        })
        .unwrap_err();
        assert_eq!(err.code, "CANCELLED");
    }

    #[test]
    fn smaller_pilots_only_for_large_transient_tire_workloads() {
        let mut batch = full(1024, 500, 4800);
        assert!(!pilot_eligible(&batch));
        let crate::Cases::Full(rows) = &mut batch.cases else {
            unreachable!()
        };
        for (params, _) in rows {
            params.tire = Some(Default::default());
        }
        assert!(pilot_eligible(&batch));
        batch.steps = 1900;
        assert!(!pilot_eligible(&batch));
        assert!(pilot_eligible(&full(2048, 1000, 1000)));
    }
    #[test]
    fn ineligible_auto_skips_both_pilots() {
        let batch = full(2048, 50, 1000);
        let err = execute(&batch, Options::default(), &mut |p| {
            assert_eq!(p.phase, "cpu");
            Decision::Cancel
        })
        .unwrap_err();
        assert_eq!(err.code, "CANCELLED");
    }

    #[test]
    fn pilot_counts_setup_repeated_work_and_serial_rechecks() {
        let mut t = Timings {
            pilot_cases: 256,
            pilot_cpu_ms: 100.,
            pilot_gpu_ms: 40.,
            device_setup_ms: 200.,
            ..Default::default()
        };
        assert_eq!(pilot_size(&full(2048, 1000, 1000)), 256);
        assert!(prefer_gpu(&mut t, 2048, 4));
        assert_eq!(t.estimated_cpu_direct_ms, Some(800.));
        assert_eq!(t.estimated_auto_gpu_ms, Some(666.25));
        assert!(!prefer_gpu(&mut t, 2048, 8));
        t.device_setup_ms = 0.;
        assert!(prefer_gpu(&mut t, 2048, 8));
    }

    #[test]
    fn every_audit_names_the_case_that_fails_on_the_cpu() {
        // Accepted inputs, but the last car spins its wheels out of range.
        for steps in [500, 10_001] {
            let mut batch = full(5, 1000, steps);
            let crate::Cases::Full(rows) = &mut batch.cases else {
                unreachable!()
            };
            rows[4].1.controls.front_drive_nm = 10_000.;
            rows[4].1.controls.ramp_s = 0.01;
            preflight(&batch, Backend::Gpu).unwrap();
            let values = vec![full(1, 1000, 100).reference(0).unwrap(); 5];
            let mut go = |_: Progress| Decision::Proceed;
            let err = audit(&batch, &values, 2, &mut go).unwrap_err();
            assert_eq!(err.code, "NUMERICAL_FAILURE");
            assert!(err.message.starts_with("case 4: step "), "{}", err.message);
        }
    }

    #[test]
    fn rejected_gpu_values_leave_the_report_of_a_cpu_run() {
        let batch = full(9, 1000, 100);
        let mut go = |_: Progress| Decision::Proceed;
        let good = cpu(&batch, 9, 2, "cpu", &mut go).unwrap();
        let mut report = Report::new(&batch, Options::default());
        adopt(&mut report, &batch, good.clone(), &mut go).unwrap();
        assert_eq!((report.backend, report.precision), (Backend::Gpu, "f32"));
        assert_eq!(report.rechecks_passed, Some(true));
        assert!(!report.cpu_rechecks.is_empty());

        // The dispatcher recomputes everything in f64 after this error, so
        // the delivered report must not carry the verdict on other values.
        let mut bad = good;
        bad[8].final_state[0] += 0.02;
        let mut report = Report::new(&batch, Options::default());
        let err = adopt(&mut report, &batch, bad, &mut go).unwrap_err();
        assert_eq!(err.code, "GPU_TOLERANCE_FAILED");
        assert!(err.message.contains("case 8:"), "{}", err.message);
        assert_eq!((report.backend, report.precision), (Backend::Cpu, "f64"));
        assert_eq!(report.rechecks_passed, None);
        assert!(report.cpu_rechecks.is_empty() && report.results.is_empty());
    }

    #[test]
    fn failed_rechecks_cannot_be_ranked() {
        let cpu = full(1, 1000, 100).reference(0).unwrap();
        let make = |index, offset| {
            let mut gpu = cpu.clone();
            gpu.final_state[0] += offset;
            Check {
                index,
                cpu_f64: cpu.clone(),
                delta: Deviation::between(&cpu, &gpu),
            }
        };
        require_tolerance(&[make(0, 0.009)]).unwrap();
        let err = require_tolerance(&[make(1, 0.02), make(7, 0.04)]).unwrap_err();
        assert_eq!(err.code, "GPU_TOLERANCE_FAILED");
        assert!(err.message.contains("case 7:"));
        for i in 0..36 {
            let mut corrupted = cpu.clone();
            corrupted.final_state[i] += 1.;
            assert!(
                !Deviation::between(&cpu, &corrupted).within_limits(),
                "state {i}"
            );
        }
        let mut warned = cpu.clone();
        assert_eq!(cpu.intervals_at_limit, 0);
        warned.intervals_at_limit = 1;
        assert!(Deviation::between(&cpu, &warned).within_limits());
        let mut bad = cpu.clone();
        bad.peak_az_mps2 = f64::NAN;
        assert!(!Deviation::between(&cpu, &bad).within_limits());
        bad = cpu.clone();
        bad.final_state.clear();
        assert!(!Deviation::between(&cpu, &bad).within_limits());
    }
}
