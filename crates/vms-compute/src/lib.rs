//! CPU reference and parallel exploratory runs, independent of desktop and CLI.
#![forbid(unsafe_code)]

mod batch;
mod dispatch;
mod metrics;
pub mod quarter;
pub use batch::{Batch, Cases};
pub use dispatch::{
    Backend, Benchmark, Budget, Check, Code, Decision, Failure, Options, Phase, Progress,
    RefinementWarning, Report, SAMPLED_FULL_GPU_US, Timings, benchmark, execute, preflight,
};
pub use metrics::{Deviation, Metrics};
pub use vms_gpu::{MAX_FULL_GPU_US, adapter_info};
