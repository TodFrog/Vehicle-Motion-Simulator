//! Which batches are accepted, and when auto prefers the GPU.
use super::{Backend, Code, Failure, Result, Timings};
use crate::{Batch, Cases};

fn check_grid(b: &Batch) -> Result<()> {
    if b.count() == 0
        || b.count() > 65_536
        || b.steps == 0
        || b.steps > 200_000
        || b.step_us == 0
        || b.total_steps() > 500_000_000
    {
        return Err(Failure::new(
            Code::WorkLimit,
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
        .map_err(|e| Failure::new(Code::InvalidInput, e))
}

pub(super) fn pilot_size(batch: &Batch) -> usize {
    (batch.count() / 8)
        .clamp(1, 1024)
        .min((8_000_000 / batch.steps as usize).max(1))
}

pub(super) fn pilot_eligible(batch: &Batch) -> bool {
    // Expensive grids with tires that divide ticks can repay setup earlier
    // than the baseline models. This only permits a pilot, never forces the GPU.
    if batch.total_steps() < 2_000_000 || batch.count() < 1024 {
        return false;
    }
    batch.count() >= 2048
        || match &batch.cases {
            Cases::Full(rows) | Cases::Profiled(rows, _) => {
                rows.iter().all(|(p, _)| p.tire_model().deflects())
            }
            Cases::Quarter(_) => false,
        }
}

/// Compare doing the entire job directly on CPU with the end-to-end cost of
/// auto taking the GPU path. Both pilots are discarded. The sequential audit
/// costs up to `audited` trajectories, estimated from parallel CPU throughput.
/// Prefix timing and linear scaling are heuristics, not measured speedups.
pub(super) fn prefer_gpu(t: &mut Timings, cases: usize, threads: usize, audited: usize) -> bool {
    let n = t.pilot_cases as f64;
    let factor = cases as f64 / n;
    let direct = t.pilot_cpu_ms * factor;
    let audit = audited as f64 * t.pilot_cpu_ms * (threads.min(t.pilot_cases) as f64) / n;
    let automatic =
        t.device_setup_ms + t.pilot_cpu_ms + t.pilot_gpu_ms + t.pilot_gpu_ms * factor + audit;
    t.estimated_cpu_direct_ms = Some(direct);
    t.estimated_auto_gpu_ms = Some(automatic);
    direct > 1.2 * automatic
}
