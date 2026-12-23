//! Tables made by other programs, read with an explicit mapping.
use crate::reply;
use clap::Args;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vms_runner::{self as vms, Result};

/// Read names and optional units without inferring any channel meanings.
#[derive(Args)]
pub(crate) struct Columns {
    source: PathBuf,
    #[arg(long, default_value="comma",value_parser=["comma","semicolon","tab","whitespace"])]
    delimiter: String,
    #[arg(long, default_value_t = 0)]
    skip_rows: usize,
    #[arg(long)]
    units_row: bool,
}

/// Normalize a CSV or ASCII table using an explicit mapping.
#[derive(Args)]
pub(crate) struct Import {
    source: PathBuf,
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

/// Check an external trace's grid and report its identity, without writing it.
#[derive(Args)]
pub(crate) struct Inspect {
    source: PathBuf,
    #[arg(long)]
    map: PathBuf,
}

impl Columns {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        vms::columns(
            &self.source,
            &self.delimiter,
            self.skip_rows,
            self.units_row,
        )
    }
}

impl Import {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        vms::normalize(&vms::Import::load(&self.source, &self.map)?, &self.out)
    }
}

impl Inspect {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let data = vms::Import::load(&self.source, &self.map)?;
        let source = vms::describe_trace(&data, &data.trace()?);
        Ok(reply::body(
            "inspect",
            json!({"status":"valid","source":source}),
        ))
    }
}
