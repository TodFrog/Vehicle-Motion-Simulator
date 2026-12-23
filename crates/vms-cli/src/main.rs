//! Thin, local, non-interactive command adapter for vms-runner.
#![forbid(unsafe_code)]

use clap::{Parser, error::ErrorKind};
use std::path::PathBuf;
use std::process::ExitCode;
use vms_runner::Error;

mod commands;
mod io;
mod reply;

/// Vehicle Motion Simulator. Offline experiments and hardware-accelerated sweeps.
#[derive(Parser)]
#[command(name = "vms", version, disable_help_subcommand = true)]
struct Cli {
    /// Emit UTF-8 JSON. Already the default for all data commands.
    #[arg(long, global = true)]
    json: bool,
    /// Root for local experiment directories.
    #[arg(long, global = true, default_value = "runs")]
    runs_dir: PathBuf,
    #[command(subcommand)]
    command: commands::Command,
}

fn main() -> ExitCode {
    let result = match Cli::try_parse() {
        Ok(cli) => cli.command.run(&cli.runs_dir),
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            return if e.print().is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(6)
            };
        }
        Err(e) => Err(Error::new(2, "INVALID_ARGUMENT", "parse", e)),
    };
    reply::send(result)
}
