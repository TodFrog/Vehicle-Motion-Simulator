//! The tire model beside measured forces.
use crate::io;
use clap::{Args, Subcommand};
use serde_json::Value;
use std::path::{Path, PathBuf};
use vms_runner::Result;
use vms_runner::full::tire_test;

/// Compare a front or rear tire with steady wheel-bench force samples.
#[derive(Args)]
pub(crate) struct Tire {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Evaluate independent pure and combined slip data without fitting.
    Compare {
        input: PathBuf,
        #[arg(long)]
        source: PathBuf,
        #[arg(long, value_parser = ["front", "rear"])]
        axle: String,
        /// New CSV with model predictions and signed errors.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

impl Tire {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let Command::Compare {
            input,
            source,
            axle,
            out,
        } = self.command;
        tire_test::compare(&io::full_case(&input)?, &axle, &source, out.as_deref())
    }
}
