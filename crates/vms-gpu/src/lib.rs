//! Independent trajectories in hardware compute. Run on a worker thread.
//! A command finishes before another is issued, providing regular opportunities
//! for cancellation and limiting the amount of queued non-interactive work.
//!
//! A kernel consists of a shader, a packet for each case, a [`Record`] with the
//! layout that the shader writes, and a run that hands one [`Tile`] after the
//! other to [`Tile::run`]. [`Device`] opens the hardware and compiles. The
//! full car is in this crate, the quarter car in vms-compute.

mod adapter;
mod device;
mod error;
mod full;
mod tile;
pub use adapter::adapter_info;
pub use device::Device;
pub use error::Error;
pub use full::{Gpu, MAX_FULL_GPU_US, preflight};
pub use tile::{Pace, Progress, Record, Tile, WORKGROUP};
