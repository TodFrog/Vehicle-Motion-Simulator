//! The models with their signals, and the formats of the files.
use crate::reply;
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::path::Path;
use vms_runner::full::models::{self, Model};
use vms_runner::{self as vms, Error, Result};
use vms_vehicle::Method;

/// List installed model profiles.
#[derive(Args)]
pub(crate) struct Models {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    List,
}

/// Print a machine-readable schema.
#[derive(Args)]
pub(crate) struct Schema {
    #[command(subcommand)]
    document: Document,
}

#[derive(Subcommand)]
enum Document {
    /// Column mapping format for text tables.
    Mapping,
    Request {
        #[arg(long,default_value=vms::MODEL)]
        model: String,
    },
}

/// What every version of the full car shares, with what this one adds.
fn full_car(model: &Model) -> Value {
    let (road, sweep) = if model.extended() {
        (
            json!(["raised_cosine", "synthetic", "samples", "table"]),
            json!("one shared profile per grid"),
        )
    } else {
        (json!(["raised_cosine"]), json!(["raised_cosine"]))
    };
    let mut row = json!({"id":models::ID,"version":model.version(),
        "backends":["cpu/f64"],"road":road,"methods":Method::ALL.map(Method::id),
        "sweep":{"road":sweep,"methods":["ros2w"],"backends":["cpu/f64","gpu/f32","auto"]},
        "signals":model.columns()});
    let extensions = model.extensions();
    if extensions.contains(&"vehicle_design") {
        row["create"] = json!("vms create");
        row["choices"] = json!("vms catalog");
    }
    if !extensions.is_empty() {
        row["extensions"] = json!(extensions);
    }
    row
}

impl Models {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let Command::List = self.command;
        let mut list = vec![
            json!({"id":"quarter-car-2","version":"0.1.0","backends":["cpu/f64"],"road":["raised_cosine","sampled"],
             "sweep":{"road":["raised_cosine"],"methods":["rk4"],"backends":["cpu/f64","gpu/f32","auto"]},
             "signals":["time_s","road_z_m","body_z_m","body_vz_mps","wheel_z_m","wheel_vz_mps","body_az_mps2","wheel_az_mps2","susp_compression_m","tire_fz_n"]}),
        ];
        list.extend(models::ALL.iter().map(full_car));
        Ok(reply::body("models", json!({"models":list})))
    }
}

impl Schema {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let text = match self.document {
            Document::Mapping => vms::MAPPING_SCHEMA,
            Document::Request { model } => request_schema(&model)?,
        };
        serde_json::from_str(text).map_err(|e| reply::internal("schema", e))
    }
}

fn request_schema(model: &str) -> Result<&'static str> {
    if model == vms::MODEL {
        return Ok(vms::SCHEMA);
    }
    models::find(model).map(|m| m.schema).ok_or_else(|| {
        let names = models::names();
        let (last, others) = names.split_last().expect("at least one version");
        Error::new(
            2,
            "UNSUPPORTED_MODEL",
            "schema",
            format!("expected {}, {} or {last}", vms::MODEL, others.join(", ")),
        )
    })
}
