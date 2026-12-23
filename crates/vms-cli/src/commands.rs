//! One file per group of commands. A command is a struct with its arguments
//! and `run`. The comment on the struct is its help text.
use clap::Subcommand;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use serde_json::Value;
use std::path::Path;
use vms_runner::Result;

mod case;
mod catalog;
mod create;
mod exchange;
mod lab;
mod map;
mod models;
mod program;
mod results;
mod road;
mod sensors;
mod sweep;
mod tire;

/// Clap parser for a kind of something. It accepts and lists the names of all.
fn choice<T: Copy + Send + Sync + 'static>(
    all: &'static [T],
    id: fn(T) -> &'static str,
) -> impl TypedValueParser<Value = T> {
    PossibleValuesParser::new(all.iter().map(move |&x| id(x))).map(move |s| {
        *all.iter()
            .find(|&&x| id(x) == s)
            .expect("listed identifier")
    })
}

macro_rules! commands {
    ($($file:ident::$name:ident,)+) => {
        #[derive(Subcommand)]
        pub(crate) enum Command {
            $($name($file::$name),)+
        }
        impl Command {
            /// Runs the command. Experiments are stored below `runs`.
            pub(crate) fn run(self, runs: &Path) -> Result<Value> {
                match self {
                    $(Self::$name(command) => command.run(runs),)+
                }
            }
        }
    };
}

// Every command, in the order of `vms --help`. LabInit is `vms lab-init`.
commands! {
    sensors::Sensors,
    map::Map,
    program::Version,
    program::Devices,
    models::Models,
    catalog::Catalog,
    create::Create,
    lab::LabInit,
    lab::Lab,
    road::Road,
    tire::Tire,
    models::Schema,
    case::Validate,
    case::Plan,
    case::Run,
    sweep::Sweep,
    sweep::Benchmark,
    results::Result,
    exchange::Columns,
    exchange::Import,
    exchange::Inspect,
    results::Export,
    road::ExportRoad,
    results::Compare,
}
