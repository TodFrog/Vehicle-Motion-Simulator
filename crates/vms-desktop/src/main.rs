//! Native Windows workbench. All motion and data come from the same local
//! runner used by the CLI. Capture mode uses the application's own viewport.
#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod args;
mod garage;
mod map_editor;
mod movie;
mod native;
mod pages;
mod pickers;
mod png_file;
mod results;
mod scene;
mod stage;
mod table;
#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
mod ui;
mod vehicle;
mod wheel;
mod work;
mod workspace;
mod world_editor;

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
