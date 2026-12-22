//! CPU reference and parallel exploratory runs, independent of desktop and CLI.
#![forbid(unsafe_code)]

mod dispatch;
mod model;
pub mod quarter;
pub use dispatch::*;
pub use model::*;
pub use vms_gpu::adapter_info;
