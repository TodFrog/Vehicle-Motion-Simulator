//! The f64 reference on a pool of worker threads.
use super::{
    Code, Decision, Failure, Phase, Result,
    options::{Notify, notify_at},
};
use crate::{Batch, Metrics};
use rayon::prelude::*;
use std::thread;
use std::time::Duration;

pub(super) fn reference(batch: &Batch, case: usize) -> Result<Metrics> {
    batch
        .reference(case)
        .map_err(|e| Failure::new(Code::NumericalFailure, format!("case {case}: {e}")))
}

/// Runs the first `n` cases. An error names the first case that fails, and
/// the cases after its chunk do not run.
pub(super) fn cpu(
    batch: &Batch,
    n: usize,
    threads: usize,
    phase: Phase,
    notify: Notify<'_>,
) -> Result<Vec<Metrics>> {
    let total = n as u64 * u64::from(batch.steps);
    let mut values = Vec::with_capacity(n);
    notify_at(notify, phase, 0, total)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads.min(n))
        .thread_name(|i| format!("vms-cpu-{i}"))
        .build()
        .map_err(|e| Failure::new(Code::CpuPoolError, e))?;
    // Keep only a small number of jobs per worker outstanding between UI checks.
    let chunk = threads * (32768 / batch.steps as usize).clamp(1, 32);
    for start in (0..n).step_by(chunk) {
        let end = (start + chunk).min(n);
        let part: Vec<_> = pool.install(|| {
            (start..end)
                .into_par_iter()
                .map(|j| reference(batch, j))
                .collect()
        });
        // Look for errors in case order. A parallel search would name the case
        // that fails first in time, which differs from run to run.
        for value in part {
            values.push(value?);
        }
        if notify_at(notify, phase, end as u64 * u64::from(batch.steps), total)? == Decision::Yield
        {
            thread::sleep(Duration::from_millis(4));
        }
    }
    Ok(values)
}
