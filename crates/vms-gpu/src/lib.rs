//! Independent trajectories in hardware compute. Run on a worker thread.
//! A command finishes before another is issued, providing regular opportunities
//! for cancellation and limiting the amount of queued non-interactive work.

mod adapter;
mod error;
mod full;
pub use adapter::{adapter_info, compute_adapter};
pub use error::{DeviceErrors, Error};
pub use full::{Gpu, MAX_FULL_GPU_US, preflight};
