//! The models with their signals, and the formats of the files.
use crate::reply;
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::path::Path;
use vms_runner::{self as vms, Error, Result, full};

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

impl Models {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let Command::List = self.command;
        Ok(reply::body(
            "models",
            json!({"models":[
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
             "create":"vms create","choices":"vms catalog","signals":full::extended_columns()}]}),
        ))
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
    Ok(match model {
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
    })
}
