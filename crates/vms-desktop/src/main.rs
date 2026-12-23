//! Native Windows workbench. All motion and data come from the same local
//! runner used by the CLI. Capture mode uses the application's own viewport.
#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod args;
mod charts;
mod cockpit;
mod compare;
mod controls;
mod exit;
#[cfg(test)]
mod form_perf;
mod garage;
#[cfg(test)]
mod interaction;
mod lab_panel;
mod lab_results;
mod map_editor;
mod movie;
mod native;
mod pages;
mod preparation;
mod results;
mod scene;
mod signals;
mod studio;
#[cfg(test)]
mod testkit;
mod ui;
mod vehicle_art;
mod wheel;
mod work;
mod workspace;

use clap::Parser;

fn main() {
    let args = args::Args::parse();
    if let Err(error) = native::run(args) {
        eprintln!("{error}");
        if !std::env::args_os().any(|s| s == "--capture") {
            work::dialogs::fatal(&error);
        }
        std::process::exit(1);
    }
}
