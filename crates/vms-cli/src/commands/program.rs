//! The program itself and the hardware that it finds.
use crate::reply;
use clap::Args;
use serde_json::{Value, json};
use std::path::Path;
use vms_runner::{APP_VERSION, Result};

/// Print the program and contract version.
#[derive(Args)]
pub(crate) struct Version;

/// Probe the native adapter. A detected GPU still needs a per-case check.
#[derive(Args)]
pub(crate) struct Devices;

impl Version {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        Ok(reply::body("version", json!({"app_version":APP_VERSION})))
    }
}

impl Devices {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let threads = std::thread::available_parallelism();
        let adapter = vms_compute::adapter_info();
        Ok(reply::body(
            "devices",
            json!({"qualified":["cpu/f64"],"hardware_probe":true,
                "cpu_logical_threads":threads.ok().map(usize::from),
                "gpu":{"available":adapter.is_ok(),"adapter":adapter.as_ref().ok(),
                    "diagnostic":adapter.as_ref().err(),"precision":"f32",
                    "scope":"sweep_and_benchmark","qualification":"use_benchmark"}}),
        ))
    }
}
