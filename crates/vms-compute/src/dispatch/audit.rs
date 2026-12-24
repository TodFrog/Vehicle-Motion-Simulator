//! The comparison of GPU values with the f64 reference.
use super::{
    Check, Code, Failure, Phase, Result,
    cpu::{cpu, reference},
    options::{Notify, notify_at},
};
use crate::{Batch, Cases, Deviation, Metrics};

/// Only full-car runs through 10 s are eligible for a sampled CPU audit.
pub const SAMPLED_FULL_GPU_US: u32 = 10_000_000;

/// Quarter cars that the sampled audit adds to the four rows of every grid.
const RESTLESS: usize = 4;

pub(super) fn full_audit(batch: &Batch) -> bool {
    !matches!(batch.cases, Cases::Quarter(_))
        && u64::from(batch.steps) * u64::from(batch.step_us) > u64::from(SAMPLED_FULL_GPU_US)
}

pub(super) fn selected(values: &[Metrics]) -> usize {
    values
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.peak_az_mps2.total_cmp(&b.peak_az_mps2))
        .unwrap()
        .0
}

/// Most rows that a sampled audit recalculates.
pub(super) fn sampled_rows(batch: &Batch) -> usize {
    match batch.cases {
        Cases::Quarter(_) => 4 + RESTLESS,
        Cases::Full(_) | Cases::Profiled(..) => 4,
    }
}

/// Rows of the sampled audit in the order of the grid: both ends, the middle
/// and the selected candidate. A quarter car drifts away from the CPU when its
/// wheel keeps bouncing, so those with the fastest wheel at the end are added.
fn sample(batch: &Batch, values: &[Metrics]) -> Vec<usize> {
    let n = values.len();
    let mut rows = vec![0, n / 2, n - 1, selected(values)];
    if let Cases::Quarter(_) = batch.cases {
        let wheel_speed = |row: usize| values[row].final_state[3].abs();
        let fastest_first =
            |a: &usize, b: &usize| wheel_speed(*b).total_cmp(&wheel_speed(*a)).then(a.cmp(b));
        let mut order: Vec<usize> = (0..n).collect();
        if n > RESTLESS {
            order.select_nth_unstable_by(RESTLESS, fastest_first);
        }
        rows.extend(order.iter().take(RESTLESS));
    }
    rows.sort_unstable();
    rows.dedup();
    rows
}

pub(super) fn audit(
    batch: &Batch,
    values: &[Metrics],
    threads: usize,
    notify: Notify<'_>,
) -> Result<Vec<Check>> {
    let n = values.len();
    if n != batch.count() {
        return Err(Failure::new(
            Code::GpuExecutionFailed,
            "incomplete GPU audit input",
        ));
    }
    if full_audit(batch) {
        // Reuse the budgeted CPU path with cancellation at each work boundary.
        let references = cpu(batch, n, threads, Phase::Recheck, notify)?;
        if references.len() != n {
            return Err(Failure::new(
                Code::GpuExecutionFailed,
                "incomplete CPU audit",
            ));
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
    let indices = sample(batch, values);
    let mut checks = Vec::new();
    for &i in &indices {
        notify_at(
            notify,
            Phase::Recheck,
            checks.len() as u64,
            indices.len() as u64,
        )?;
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
        Phase::Recheck,
        indices.len() as u64,
        indices.len() as u64,
    )?;
    Ok(checks)
}

pub(super) fn require_tolerance(checks: &[Check]) -> Result<()> {
    if let Some(worst) = checks
        .iter()
        .filter(|c| !c.delta.within_limits())
        .max_by(|a, b| {
            a.delta
                .max_scaled_error
                .total_cmp(&b.delta.max_scaled_error)
        })
    {
        let quantity = worst.delta.worst.map_or_else(String::new, |w| {
            format!(" in {} (CPU {:.6}, GPU {:.6})", w.name, w.cpu, w.gpu)
        });
        return Err(Failure::new(
            Code::GpuToleranceFailed,
            format!(
                "case {}: CPU f64 recheck max_scaled_error = {} exceeds 1.0{quantity}. Use CPU for this grid.",
                worst.index, worst.delta.max_scaled_error
            ),
        ));
    }
    Ok(())
}
