//! Thin, local, non-interactive command adapter for vms-runner.
#![forbid(unsafe_code)]

use clap::{Args, Parser, Subcommand, error::ErrorKind};
use serde_json::{Value, json};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use vms_runner::{self as vms, Error, Import, Result, batch, full};

mod driving;
mod lab;
mod maps;
mod sensors;
mod sweep;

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
    command: Cmd,
}
#[derive(Subcommand)]
enum Cmd {
    /// Inspect, place and edit sensors in a session.
    Sensors {
        #[command(subcommand)]
        command: sensors::Command,
    },
    /// Build, inspect or edit local road and obstacle maps.
    Map {
        #[command(subcommand)]
        command: maps::Command,
    },
    /// Print the program and contract version.
    Version,
    /// Probe the native adapter. A detected GPU still needs a per-case check.
    Devices,
    /// List installed model profiles.
    Models {
        #[command(subcommand)]
        command: Models,
    },
    /// List vehicles, equipment and driving scenarios with recommended values.
    Catalog,
    /// Create a full-car case from catalog choices, on stdout or in a new file.
    Create(driving::Create),
    /// Prepare a local experiment with traffic, sensors or recorded controls.
    LabInit(lab::LabInit),
    /// Run a CPU experiment, or verify an existing experiment with --check.
    Lab(lab::Lab),
    /// Generate or import stationary left and right wheel tracks.
    Road {
        #[command(subcommand)]
        command: Road,
    },
    /// Compare a front or rear tire with steady wheel-bench force samples.
    Tire {
        #[command(subcommand)]
        command: Tire,
    },
    /// Print a machine-readable schema.
    Schema {
        #[command(subcommand)]
        command: Schema,
    },
    /// Check a case and any supplied source files, without running it.
    Validate(Case),
    /// Resolve a plan with content hashes, without reserving resources.
    Plan(Case),
    /// Run one complete CPU f64 experiment.
    Run {
        #[command(flatten)]
        case: Case,
        #[arg(long)]
        plan_hash: Option<String>,
        #[arg(long)]
        request_id: Option<String>,
    },
    /// Run an ordered grid of independent cases on CPU or GPU.
    Sweep(sweep::Sweep),
    /// Compare end-to-end timings and errors on the same grid.
    Benchmark(sweep::Benchmark),
    /// Read a successful experiment after verifying the raw signal file.
    Result { run_id: String },
    /// Read names and optional units without inferring any channel meanings.
    Columns {
        source: PathBuf,
        #[arg(long, default_value="comma",value_parser=["comma","semicolon","tab","whitespace"])]
        delimiter: String,
        #[arg(long, default_value_t = 0)]
        skip_rows: usize,
        #[arg(long)]
        units_row: bool,
    },
    /// Normalize a CSV or ASCII table using an explicit mapping.
    Import {
        source: PathBuf,
        #[arg(long)]
        map: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Check an external trace's grid and report its identity, without writing it.
    Inspect {
        source: PathBuf,
        #[arg(long)]
        map: PathBuf,
    },
    /// Copy the checked time history to a new file.
    Export {
        run_id: String,
        #[arg(long,default_value="csv",value_parser=["csv"])]
        format: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Write a straight, two-sided bump as an OpenDRIVE elevation profile.
    ExportRoad {
        #[command(flatten)]
        case: Case,
        #[arg(long,default_value="1.6",value_parser=["1.4","1.6"])]
        revision: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Report trace differences on an identical grid and road. Never fits a time shift.
    Compare {
        run_id: String,
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        map: PathBuf,
    },
}
#[derive(Subcommand)]
enum Models {
    List,
}
#[derive(Subcommand)]
enum Tire {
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
#[derive(Subcommand)]
enum Road {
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
#[derive(Subcommand)]
enum Schema {
    /// Column mapping format for text tables.
    Mapping,
    Request {
        #[arg(long,default_value=vms::MODEL)]
        model: String,
    },
}
#[derive(Args)]
struct Case {
    /// JSON case file, or - for one JSON document on stdin.
    input: PathBuf,
    /// Measured or exported table for a sampled road.
    #[arg(long, requires = "map")]
    source: Option<PathBuf>,
    /// User-authored mapping with units, reference points and signs.
    #[arg(long, requires = "source")]
    map: Option<PathBuf>,
}
fn input_bytes(path: &Path) -> Result<Vec<u8>> {
    let data = if path == Path::new("-") {
        vms::read_bounded(io::stdin().lock(), full::CASE_LIMIT)
    } else {
        vms::read_file(path, full::CASE_LIMIT)
    }?;
    // Only a full-car case may be larger. A blank file has no model to name.
    let large = data.len() as u64 > vms::INPUT_LIMIT;
    if large && (data.trim_ascii().is_empty() || !vms::is_full(&data)?) {
        return Err(Error::new(
            2,
            "INPUT_TOO_LARGE",
            "read",
            format!("limit {} bytes for non full-car requests", vms::INPUT_LIMIT),
        ));
    }
    Ok(data)
}
enum Resolved {
    Quarter(Box<vms::Plan>),
    Full(Box<full::Case>),
}
impl Resolved {
    fn describe(&self) -> Value {
        match self {
            Self::Quarter(p) => p.describe(),
            Self::Full(c) => c.describe(),
        }
    }
    fn quarter(self) -> Result<Box<vms::Plan>> {
        match self {
            Self::Quarter(p) => Ok(p),
            Self::Full(_) => Err(Error::new(
                2,
                "UNSUPPORTED_MODEL",
                "export-road",
                "use the quarter-car two-sided road contract for this exporter",
            )),
        }
    }
}
impl Case {
    fn plan(self) -> Result<Resolved> {
        let bytes = input_bytes(&self.input)?;
        if vms::is_full(&bytes)? {
            if self.source.is_some() || self.map.is_some() {
                return Err(Error::new(
                    2,
                    "INVALID_INPUT",
                    "validate",
                    "use vms road import to embed distance-based full-car data in a case before simulation",
                ));
            }
            return full::parse(&bytes).map(Box::new).map(Resolved::Full);
        }
        let data = self
            .source
            .zip(self.map)
            .map(|(s, m)| Import::load(&s, &m))
            .transpose()?;
        vms::plan(&bytes, data.as_ref())
            .map(Box::new)
            .map(Resolved::Quarter)
    }
}

fn execute(cli: Cli) -> Result<Value> {
    let root = &cli.runs_dir;
    match cli.command {
        Cmd::Tire {
            command:
                Tire::Compare {
                    input,
                    source,
                    axle,
                    out,
                },
        } => full::tire_test::compare(
            &full::parse(&input_bytes(&input)?)?,
            &axle,
            &source,
            out.as_deref(),
        ),
        Cmd::Road {
            command: Road::Generate { input, out },
        } => full::terrain::export(&full::parse(&input_bytes(&input)?)?, &out),
        Cmd::Road {
            command: Road::Import { input, source, out },
        } => full::terrain::import(&full::parse(&input_bytes(&input)?)?, &source, &out),
        Cmd::Columns {
            source,
            delimiter,
            skip_rows,
            units_row,
        } => vms::columns(&source, &delimiter, skip_rows, units_row),
        Cmd::Schema {
            command: Schema::Mapping,
        } => serde_json::from_str(vms::MAPPING_SCHEMA)
            .map_err(|e| Error::new(6, "INTERNAL_ERROR", "schema", e)),
        Cmd::ExportRoad {
            case,
            revision,
            out,
        } => vms::export_road(case.plan()?.quarter()?.as_ref(), &revision, &out),
        Cmd::Catalog => Ok(driving::catalog()),
        Cmd::Create(c) => c.execute(),
        Cmd::LabInit(c) => lab::init(c),
        Cmd::Map { command } => maps::run(command),
        Cmd::Sensors { command } => sensors::run(command),
        Cmd::Lab(c) => lab::run(c, root),
        Cmd::Sweep(s) => s.execute(),
        Cmd::Benchmark(b) => b.execute(),
        Cmd::Version => {
            Ok(json!({"kind":"version","schema_version":"1.0","app_version":vms::APP_VERSION}))
        }
        Cmd::Models {
            command: Models::List,
        } => Ok(json!({"schema_version":"1.0","kind":"models","models":[
            {"id":"quarter-car-2","version":"0.1.0","backends":["cpu/f64"],"road":["raised_cosine","sampled"],
             "sweep":{"road":["raised_cosine"],"methods":["rk4"],"backends":["cpu/f64","gpu/f32","auto"]},
             "signals":["time_s","road_z_m","body_z_m","body_vz_mps","wheel_z_m","wheel_vz_mps","body_az_mps2","wheel_az_mps2","susp_compression_m","tire_fz_n"]},
            {"id":"full-car-14","version":"1.0.0","backends":["cpu/f64"],"road":["raised_cosine"],"methods":["ros2w","rk4"],
             "sweep":{"road":["raised_cosine"],"methods":["ros2w"],"backends":["cpu/f64","gpu/f32","auto"]},
             "signals":full::columns()},
            {"id":"full-car-14","version":"1.1.0","backends":["cpu/f64"],"road":["raised_cosine","synthetic","samples","table"],"methods":["ros2w","rk4"],
             "sweep":{"road":"one shared profile per grid","methods":["ros2w"],"backends":["cpu/f64","gpu/f32","auto"]},
             "extensions":["transient_combined","nonlinear_suspension","two_track_road"],
             "signals":full::extended_columns()},
            {"id":"full-car-14","version":"1.2.0","backends":["cpu/f64"],"road":["raised_cosine","synthetic","samples","table"],"methods":["ros2w","rk4"],
             "sweep":{"road":"one shared profile per grid","methods":["ros2w"],"backends":["cpu/f64","gpu/f32","auto"]},
             "extensions":["transient_combined","nonlinear_suspension","two_track_road","vehicle_design","command_program"],
             "create":"vms create","choices":"vms catalog","signals":full::extended_columns()},
            {"id":"full-car-14","version":"1.3.0","backends":["cpu/f64"],"road":["raised_cosine","synthetic","samples","table"],"methods":["ros2w","rk4"],
             "sweep":{"road":"one shared profile per grid","methods":["ros2w"],"backends":["cpu/f64","gpu/f32","auto"]},
             "extensions":["transient_combined","nonlinear_suspension","two_track_road","vehicle_design","command_program","longitudinal_still_air"],
             "create":"vms create","choices":"vms catalog","signals":full::extended_columns()},
            {"id":"full-car-14","version":"1.4.0","backends":["cpu/f64"],"road":["raised_cosine","synthetic","samples","table"],"methods":["ros2w","rk4"],
             "sweep":{"road":"one shared profile per grid","methods":["ros2w"],"backends":["cpu/f64","gpu/f32","auto"]},
             "extensions":["transient_combined","nonlinear_suspension","two_track_road","vehicle_design","command_program","longitudinal_still_air","reference_variant"],
             "create":"vms create","choices":"vms catalog","signals":full::extended_columns()}]})),
        Cmd::Devices => {
            let adapter = vms_compute::adapter_info();
            Ok(
                json!({"schema_version":"1.0","kind":"devices","qualified":["cpu/f64"],
               "hardware_probe":true,"cpu_logical_threads":std::thread::available_parallelism().ok().map(usize::from),
               "gpu":{"available":adapter.is_ok(),"adapter":adapter.as_ref().ok(),"diagnostic":adapter.as_ref().err(),
               "precision":"f32","scope":"sweep_and_benchmark","qualification":"use_benchmark"}}),
            )
        }
        Cmd::Schema {
            command: Schema::Request { model },
        } => {
            let schema = match model.as_str() {
                vms::MODEL => vms::SCHEMA,
                full::MODEL => full::SCHEMA,
                full::EXTENDED => full::EXTENDED_SCHEMA,
                full::DRIVING => full::DRIVING_SCHEMA,
                full::AERO => full::AERO_SCHEMA,
                full::REFERENCE => full::REFERENCE_SCHEMA,
                _ => {
                    return Err(Error::new(
                        2,
                        "UNSUPPORTED_MODEL",
                        "schema",
                        format!(
                            "expected {}, {}, {}, {}, {} or {}",
                            vms::MODEL,
                            full::MODEL,
                            full::EXTENDED,
                            full::DRIVING,
                            full::AERO,
                            full::REFERENCE
                        ),
                    ));
                }
            };
            serde_json::from_str(schema).map_err(|e| Error::new(6, "INTERNAL_ERROR", "schema", e))
        }
        Cmd::Validate(c) => Ok(
            json!({"schema_version":"1.0","kind":"validate","status":"valid","case_id":c.plan()?.describe()["case_id"]}),
        ),
        Cmd::Plan(c) => Ok(c.plan()?.describe()),
        Cmd::Run {
            case,
            plan_hash,
            request_id,
        } => match case.plan()? {
            Resolved::Quarter(p) => vms::run(root, &p, plan_hash.as_deref(), request_id.as_deref()),
            Resolved::Full(c) => full::run(root, &c, plan_hash.as_deref(), request_id.as_deref()),
        },
        Cmd::Result { run_id } => vms::result(root, &run_id),
        Cmd::Export {
            run_id,
            format: _,
            out,
        } => vms::export(root, &run_id, &out),
        Cmd::Import { source, map, out } => vms::normalize(&Import::load(&source, &map)?, &out),
        Cmd::Inspect { source, map } => {
            let data = Import::load(&source, &map)?;
            Ok(
                json!({"schema_version":"1.0","kind":"inspect","status":"valid","source":vms::describe_trace(&data,&data.trace()?)}),
            )
        }
        Cmd::Compare {
            run_id,
            source,
            map,
        } => vms::compare(root, &run_id, &Import::load(&source, &map)?),
    }
}
/// "rejected" when the input was refused, "failed" once a run, a file or its
/// verification went wrong.
fn status(e: &Error) -> &'static str {
    match e.stage {
        "run" | "simulate" | "storage" | "verify" => "failed",
        _ => "rejected",
    }
}

fn main() -> ExitCode {
    let response = match Cli::try_parse() {
        Ok(cli) => execute(cli),
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            return if e.print().is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(6)
            };
        }
        Err(e) => Err(Error::new(2, "INVALID_ARGUMENT", "parse", e)),
    };
    let (code, body) = match response {
        Ok(body) => (0u8, body),
        Err(e) => (
            e.exit,
            json!({"schema_version":"1.0","kind":"error","status":status(&e),"error":e}),
        ),
    };
    if writeln!(io::stdout().lock(), "{body}").is_err() {
        return ExitCode::from(6);
    }
    ExitCode::from(code)
}
