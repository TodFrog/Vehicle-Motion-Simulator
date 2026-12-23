//! Road profiles of full-car cases, and roads for other programs.
use super::case::Case;
use crate::io;
use clap::{Args, Subcommand};
use serde_json::Value;
use std::path::{Path, PathBuf};
use vms_runner::full::terrain;
use vms_runner::{self as vms, Result};

/// Generate or import stationary left and right wheel tracks.
#[derive(Args)]
pub(crate) struct Road {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Resolve a full-car synthetic, samples or table profile to a CSV.
    #[command(alias = "export")]
    Generate {
        input: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Replace the full-car template's road using a distance-based CSV.
    Import {
        input: PathBuf,
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}

/// Write a straight, two-sided bump as an OpenDRIVE elevation profile.
#[derive(Args)]
pub(crate) struct ExportRoad {
    #[command(flatten)]
    case: Case,
    #[arg(long,default_value="1.6",value_parser=["1.4","1.6"])]
    revision: String,
    #[arg(long)]
    out: PathBuf,
}

impl Road {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        match self.command {
            Command::Generate { input, out } => terrain::export(&io::full_case(&input)?, &out),
            Command::Import { input, source, out } => {
                terrain::import(&io::full_case(&input)?, &source, &out)
            }
        }
    }
}

impl ExportRoad {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let plan = self.case.resolve()?.quarter()?;
        vms::export_road(&plan, &self.revision, &self.out)
    }
}
