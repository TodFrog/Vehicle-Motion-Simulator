//! Sensors of a session file, one change at a time. The input file is never
//! written, and everything but the sensors goes into the new session as it was.
use crate::io;
use crate::reply::{self, invalid};
use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vms_lab::layouts::{self, Change, Layout, Spot};
use vms_lab::session::Session;
use vms_lab::world::{MAX_SENSORS, SensorKind, World};
use vms_runner::{self as vms, Result};
use vms_vehicle::Params;

/// Inspect, place and edit sensors in a session.
#[derive(Args)]
pub(crate) struct Sensors {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List layouts with their sources, mounting spots and sensor kinds.
    List,
    /// Show every sensor of a session.
    Inspect {
        /// Session file, or - for stdin.
        session: PathBuf,
    },
    /// Replace all sensors with a layout. An ACC keeps its settings.
    Apply {
        /// Session file, or - for stdin.
        session: PathBuf,
        #[arg(value_parser = layout())]
        layout: Layout,
        #[command(flatten)]
        out: Out,
    },
    /// Add one sensor at a mounting spot. Move it with edit.
    Add {
        /// Session file, or - for stdin.
        session: PathBuf,
        #[arg(value_parser = kind())]
        kind: SensorKind,
        #[arg(value_parser = spot())]
        spot: Spot,
        #[command(flatten)]
        out: Out,
    },
    /// Move a sensor to a mounting spot, facing outward.
    Place {
        /// Session file, or - for stdin.
        session: PathBuf,
        id: String,
        #[arg(value_parser = spot())]
        spot: Spot,
        #[command(flatten)]
        out: Out,
    },
    /// Change the given values of one sensor. The others stay.
    Edit {
        /// Session file, or - for stdin.
        session: PathBuf,
        id: String,
        #[command(flatten)]
        values: Values,
        #[command(flatten)]
        out: Out,
    },
    /// Remove one sensor. The one an ACC follows is refused.
    Remove {
        /// Session file, or - for stdin.
        session: PathBuf,
        id: String,
        #[command(flatten)]
        out: Out,
    },
}

#[derive(Args)]
struct Out {
    /// New session file. Without it, or with -, stdout carries the session itself.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
#[group(required = true, multiple = true)]
struct Values {
    /// Resets everything except position and direction to the new kind.
    #[arg(long, value_parser = kind())]
    kind: Option<SensorKind>,
    /// Metres ahead of the centre of gravity.
    #[arg(long, allow_negative_numbers = true)]
    x: Option<f64>,
    /// Metres left of the centre of gravity.
    #[arg(long, allow_negative_numbers = true)]
    y: Option<f64>,
    /// Metres above the road.
    #[arg(long)]
    z: Option<f64>,
    /// Degrees, positive left.
    #[arg(long, allow_negative_numbers = true)]
    yaw: Option<f64>,
    /// Degrees, positive down.
    #[arg(long, allow_negative_numbers = true)]
    pitch: Option<f64>,
    /// Horizontal field of view in degrees.
    #[arg(long)]
    hfov: Option<f64>,
    /// Vertical field of view in degrees.
    #[arg(long)]
    vfov: Option<f64>,
    /// Longest distance in metres.
    #[arg(long)]
    range: Option<f64>,
    /// A multiple of the solver step.
    #[arg(long)]
    period_us: Option<u32>,
    /// From capture to delivery, a multiple of the solver step.
    #[arg(long)]
    delay_us: Option<u32>,
}

impl From<Values> for Change {
    fn from(v: Values) -> Self {
        Self {
            kind: v.kind,
            x_m: v.x,
            y_m: v.y,
            z_m: v.z,
            yaw_deg: v.yaw,
            pitch_deg: v.pitch,
            horizontal_fov_deg: v.hfov,
            vertical_fov_deg: v.vfov,
            range_m: v.range,
            period_us: v.period_us,
            delay_us: v.delay_us,
        }
    }
}

const KINDS: [(&str, SensorKind); 4] = [
    ("radar", SensorKind::Radar),
    ("camera", SensorKind::Camera),
    ("lidar", SensorKind::Lidar),
    ("ultrasonic", SensorKind::Ultrasonic),
];

fn kind() -> impl TypedValueParser<Value = SensorKind> {
    PossibleValuesParser::new(KINDS.map(|k| k.0)).try_map(|name| {
        let found = KINDS.iter().find(|k| k.0 == name);
        found.map(|k| k.1).ok_or("unknown kind")
    })
}
fn layout() -> impl TypedValueParser<Value = Layout> {
    PossibleValuesParser::new(Layout::ALL.map(Layout::id)).try_map(|name| name.parse::<Layout>())
}
fn spot() -> impl TypedValueParser<Value = Spot> {
    PossibleValuesParser::new(Spot::ALL.map(Spot::id)).try_map(|name| name.parse::<Spot>())
}

fn list() -> Value {
    let params = Params::default();
    let layouts = Layout::ALL.map(
        |l| json!({"id":l.id(),"name":l.name(),"sensors":l.sensors(&params).len(),"info":l.info()}),
    );
    let spots = Spot::ALL.map(|s| json!({"id":s.id(),"name":s.name()}));
    reply::body(
        "sensors",
        json!({"status":"available","layouts":layouts,"spots":spots,
            "kinds":KINDS.map(|k| k.0),"max_sensors":MAX_SENSORS}),
    )
}

/// The layout with exactly these sensors on this car, if there is one.
fn known_layout(s: &Session) -> Option<&'static str> {
    let same = |layout: &Layout| {
        let mut world = World::default();
        layouts::apply(&mut world, &s.case.params, s.case.step_us, *layout).is_ok()
            && world.sensors == s.lab.world.sensors
    };
    Layout::ALL.into_iter().find(same).map(Layout::id)
}

fn describe(s: &Session) -> Value {
    let world = &s.lab.world;
    json!({"count":world.sensors.len(),"layout":known_layout(s),
        "acc_sensor":world.acc.as_ref().map(|acc| &acc.sensor),"sensors":world.sensors})
}

/// What a change to the sensors works with.
struct Car<'a> {
    world: &'a mut World,
    params: &'a Params,
    step_us: u32,
    notes: &'a mut Vec<String>,
}

/// Changes a session and hands over the new one. `edit` returns the sensor
/// that it changed.
fn change(
    path: &Path,
    out: Out,
    edit: impl FnOnce(Car<'_>) -> std::result::Result<Option<String>, String>,
) -> Result<Value> {
    let refused = |e: String| invalid(e).at(path.display());
    let mut s = io::session(path)?;
    let followed = |s: &Session| s.lab.world.acc.as_ref().map(|acc| acc.sensor.clone());
    let before = followed(&s);
    let mut notes = Vec::new();
    let id = edit(Car {
        world: &mut s.lab.world,
        params: &s.case.params,
        step_us: s.case.step_us,
        notes: &mut notes,
    })
    .map_err(refused)?;
    let after = followed(&s);
    if after != before
        && let Some(now) = after
    {
        notes.push(format!("the ACC now follows sensor {now}"));
    }

    // Limits of the whole session, such as memory, apply to the new list.
    s.validate().map_err(refused)?;
    let bytes = s.encode().map_err(|e| reply::internal("sensors", e))?;
    io::hand_over(&s, &bytes, out.out, notes, |file, notes| {
        reply::body(
            "sensors",
            json!({"status":"created","file":file,"sensor":id,"notes":notes,
                "session_sha256":vms::digest(&bytes),"summary":describe(&s)}),
        )
    })
}

impl Sensors {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        match self.command {
            Command::List => Ok(list()),
            Command::Inspect { session } => {
                let summary = describe(&io::session(&session)?);
                Ok(reply::body(
                    "sensors",
                    json!({"status":"valid","summary":summary}),
                ))
            }
            Command::Apply {
                session,
                layout,
                out,
            } => change(&session, out, |car| {
                layouts::apply(car.world, car.params, car.step_us, layout).map(|()| None)
            }),
            Command::Add {
                session,
                kind,
                spot,
                out,
            } => change(&session, out, |car| {
                let id = layouts::add(car.world, car.params, car.step_us, kind, spot)?;
                car.notes.push(format!("added sensor {id}"));
                Ok(Some(id))
            }),
            Command::Place {
                session,
                id,
                spot,
                out,
            } => change(&session, out, |car| {
                layouts::place(car.world, car.params, car.step_us, &id, spot).map(|()| Some(id))
            }),
            Command::Edit {
                session,
                id,
                values,
                out,
            } => change(&session, out, |car| {
                layouts::edit(car.world, car.step_us, &id, &values.into()).map(|()| Some(id))
            }),
            Command::Remove { session, id, out } => change(&session, out, |car| {
                layouts::remove(car.world, &id).map(|_| Some(id))
            }),
        }
    }
}
