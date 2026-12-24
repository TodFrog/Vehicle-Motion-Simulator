//! Reproducible experiments shared by the native UI and CLI. No graphics or vendor runtime.
#![forbid(unsafe_code)]

#[cfg(feature = "batch")]
pub mod batch;
mod contract;
mod error;
mod files;
pub mod full;
mod import;
mod request;
mod road;
mod simulate;
mod store;

pub use contract::{APP_VERSION, MODEL, Plan, SCHEMA, plan};
pub use error::{Error, Result};
pub use files::{DATA_LIMIT, INPUT_LIMIT, check_new, digest, read_bounded, read_file, write_new};
pub use import::{Import, MAPPING_SCHEMA, columns};
pub use request::is_full;
pub use road::export_road;
pub use simulate::{describe_trace, normalize};
pub use store::{case_id, compare, export, is_run_id, result, run};
