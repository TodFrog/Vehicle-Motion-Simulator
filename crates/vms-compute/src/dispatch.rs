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
use audit::{audit, full_audit, require_tolerance, selected};
pub use benchmark::{Benchmark, RefinementWarning, benchmark};
use cpu::cpu;
pub use failure::Failure;
use failure::Result;
use hardware::Hardware;
use options::Notify;
pub use options::{Backend, Budget, Decision, Options, Progress};
pub use policy::preflight;
use policy::{pilot_eligible, pilot_size, prefer_gpu};
use report::elapsed;
pub use report::{Check, Report, Timings};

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
            report.adapter = Some(hardware.name().to_owned());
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
