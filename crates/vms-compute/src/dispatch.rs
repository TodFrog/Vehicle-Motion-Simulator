//! Local scheduling. A single OS lease is shared by the CLI and GUI across
//! working directories. Each submitted GPU segment completes before we decide
//! whether to continue, yield to rendering or stop.
use crate::{Batch, Deviation, Metrics};
use std::time::Instant;

mod audit;
mod benchmark;
mod cpu;
mod failure;
mod hardware;
mod kernel;
mod lease;
mod options;
mod policy;
mod report;
#[cfg(test)]
mod tests;

pub use audit::SAMPLED_FULL_GPU_US;
use audit::{audit, full_audit, require_tolerance, sampled_rows, selected};
pub use benchmark::{Benchmark, RefinementWarning, benchmark};
use cpu::cpu;
use failure::Result;
pub use failure::{Code, Failure};
use hardware::Hardware;
use options::Notify;
pub use options::{Backend, Budget, Decision, Options, Phase, Progress};
pub use policy::preflight;
use policy::{pilot_eligible, pilot_size, prefer_gpu};
use report::elapsed;
pub use report::{Check, Report, Timings};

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
    } else if requested.backend != Backend::Cpu
        && let Err(e) = try_gpu(&mut report, batch, notify)
    {
        if e.code == Code::Cancelled || !auto {
            return Err(e);
        }
        report.reason = format!("cpu_fallback: {}: {}", e.code, e.message);
    }
    if report.backend == Backend::Cpu {
        report.timings.discarded_gpu_ms = report.timings.compute_ms;
        let t = Instant::now();
        let count = batch.count();
        report.results = cpu(batch, count, report.cpu_threads, Phase::Cpu, notify)?;
        report.timings.compute_ms = elapsed(t);
    }
    report.selected_index = selected(&report.results);
    report.timings.elapsed_ms = elapsed(start);
    Ok(report)
}

/// Puts audited GPU values into the report, or for auto only the reason why
/// the CPU is the better choice.
fn try_gpu(report: &mut Report, batch: &Batch, notify: Notify<'_>) -> Result<()> {
    let auto = report.requested.backend == Backend::Auto;
    if auto && let Err(e) = preflight(batch, Backend::Gpu) {
        report.reason = format!("cpu_fallback: GPU ineligible: {}", e.message);
        return Ok(());
    }
    let mut hardware = Hardware::start(&mut report.timings, batch, notify)?;
    report.adapter = Some(hardware.name().to_owned());
    if auto && !pilot(report, &mut hardware, batch, notify)? {
        return Ok(());
    }
    let t = Instant::now();
    let values = hardware.execute(
        batch,
        batch.count(),
        report.requested.budget,
        Phase::Gpu,
        &mut report.timings,
        notify,
    );
    report.timings.compute_ms = elapsed(t);
    let values = values?;
    // Release the device and exclusive GPU lease before CPU verification.
    drop(hardware);
    adopt(report, batch, values, notify)
}

/// Runs the same prefix on the two backends, so that neither the precision
/// nor the device changes halfway through the reported simulation. The reason
/// in the report tells why the GPU is used or not.
fn pilot(
    report: &mut Report,
    hardware: &mut Hardware,
    batch: &Batch,
    notify: Notify<'_>,
) -> Result<bool> {
    let n = pilot_size(batch);
    report.timings.pilot_cases = n;
    let t = Instant::now();
    let baseline = cpu(batch, n, report.cpu_threads, Phase::PilotCpu, notify)?;
    report.timings.pilot_cpu_ms = elapsed(t);
    let t = Instant::now();
    let test = hardware.execute(
        batch,
        n,
        report.requested.budget,
        Phase::PilotGpu,
        &mut report.timings,
        notify,
    );
    report.timings.pilot_gpu_ms = elapsed(t);
    let test = test?;
    let agree = baseline
        .iter()
        .zip(&test)
        .all(|(a, b)| Deviation::between(a, b).within_limits());
    let audited = sampled_rows(batch);
    let (gpu, reason) = if !agree {
        (false, "pilot_outside_tolerance")
    } else if !prefer_gpu(
        &mut report.timings,
        batch.count(),
        report.cpu_threads,
        audited,
    ) {
        (false, "pilot_no_clear_speedup")
    } else {
        (true, "pilot_within_tolerance_estimated_gpu_advantage")
    };
    report.reason = reason.into();
    Ok(gpu)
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
