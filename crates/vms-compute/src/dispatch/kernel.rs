//! The GPU kernel of each vehicle model.
use crate::{Batch, Cases, Metrics, quarter};

pub(super) enum Kernel {
    Quarter(quarter::Gpu),
    Full(vms_gpu::Gpu),
}

impl Kernel {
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
    ) -> Result<Vec<Metrics>, vms_gpu::Error> {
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
