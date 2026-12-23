//! Experiments that are already stored.
use clap::Args;
use serde_json::Value;
use std::path::{Path, PathBuf};
use vms_runner as vms;

/// Read a successful experiment after verifying the raw signal file.
#[derive(Args)]
pub(crate) struct Result {
    run_id: String,
}

/// Copy the checked time history to a new file.
#[derive(Args)]
pub(crate) struct Export {
    run_id: String,
    #[arg(long,default_value="csv",value_parser=["csv"])]
    format: String,
    #[arg(long)]
    out: PathBuf,
}

/// Report trace differences on an identical grid and road. Never fits a time shift.
#[derive(Args)]
pub(crate) struct Compare {
    run_id: String,
    #[arg(long)]
    source: PathBuf,
    #[arg(long)]
    map: PathBuf,
}

impl Result {
    pub(super) fn run(self, runs: &Path) -> vms::Result<Value> {
        vms::result(runs, &self.run_id)
    }
}

impl Export {
    pub(super) fn run(self, runs: &Path) -> vms::Result<Value> {
        vms::export(runs, &self.run_id, &self.out)
    }
}

impl Compare {
    pub(super) fn run(self, runs: &Path) -> vms::Result<Value> {
        let reference = vms::Import::load(&self.source, &self.map)?;
        vms::compare(runs, &self.run_id, &reference)
    }
}
