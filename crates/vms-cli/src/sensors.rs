//! Sensors of a session file, one change at a time. The input file is never
//! written, and everything but the sensors goes into the new session as it was.
use super::*;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use vms_lab::layouts::{self, Change, Layout, Spot};
use vms_lab::session::{SESSION_LIMIT, Session};
use vms_lab::world::{MAX_SENSORS, SensorKind, World};

#[derive(Subcommand)]
pub(super) enum Command {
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
pub(super) struct Out {
    /// New session file. Without it, or with -, stdout carries the session itself.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
#[group(required = true, multiple = true)]
pub(super) struct Values {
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

fn invalid(message: impl ToString) -> Error {
    Error::new(2, "INVALID_INPUT", "validate", message)
}
fn internal(message: impl ToString) -> Error {
    Error::new(6, "INTERNAL_ERROR", "sensors", message)
}

fn read(path: &Path) -> Result<Session> {
    let bytes = if path == Path::new("-") {
        vms::read_bounded(io::stdin().lock(), SESSION_LIMIT)
    } else {
        vms::read_file(path, SESSION_LIMIT)
    }?;
    Session::decode(&bytes).map_err(|e| invalid(e).at(path.display()))
}

fn list() -> Value {
    let params = vms_vehicle::Params::default();
    let layouts = Layout::ALL.map(
        |l| json!({"id":l.id(),"name":l.name(),"sensors":l.sensors(&params).len(),"info":l.info()}),
    );
    let spots = Spot::ALL.map(|s| json!({"id":s.id(),"name":s.name()}));
    json!({"schema_version":"1.0","kind":"sensors","status":"available",
        "layouts":layouts,"spots":spots,"kinds":KINDS.map(|k| k.0),"max_sensors":MAX_SENSORS})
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

pub(super) fn run(command: Command) -> Result<Value> {
    let (path, out) = match &command {
        Command::List => return Ok(list()),
        Command::Inspect { session } => {
            let s = read(session)?;
            return Ok(
                json!({"schema_version":"1.0","kind":"sensors","status":"valid",
                "summary":describe(&s)}),
            );
        }
        Command::Apply { session, out, .. }
        | Command::Add { session, out, .. }
        | Command::Place { session, out, .. }
        | Command::Edit { session, out, .. }
        | Command::Remove { session, out, .. } => (session.clone(), out.out.clone()),
    };
    let mut s = read(&path)?;
    let (params, step) = (s.case.params, s.case.step_us);
    let world = &mut s.lab.world;
    let followed = world.acc.as_ref().map(|acc| acc.sensor.clone());
    let mut notes = Vec::new();
    let id = match command {
        Command::List | Command::Inspect { .. } => Ok(None),
        Command::Apply { layout, .. } => {
            layouts::apply(world, &params, step, layout).map(|()| None)
        }
        Command::Add { kind, spot, .. } => {
            layouts::add(world, &params, step, kind, spot).map(|id| {
                notes.push(format!("added sensor {id}"));
                Some(id)
            })
        }
        Command::Place { id, spot, .. } => {
            layouts::place(world, &params, step, &id, spot).map(|()| Some(id))
        }
        Command::Edit { id, values: v, .. } => {
            let change = Change {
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
            };
            layouts::edit(world, step, &id, &change).map(|()| Some(id))
        }
        Command::Remove { id, .. } => layouts::remove(world, &id).map(|_| Some(id)),
    }
    .map_err(|e| invalid(e).at(path.display()))?;
    let follows = world.acc.as_ref().map(|acc| acc.sensor.clone());
    if follows != followed
        && let Some(now) = follows
    {
        notes.push(format!("the ACC now follows sensor {now}"));
    }

    // Limits of the whole session, such as memory, apply to the new list.
    s.validate().map_err(|e| invalid(e).at(path.display()))?;
    let bytes = s.encode().map_err(internal)?;
    let same = |text: &[u8]| match Session::decode(text) {
        Ok(read) if read == s => Ok(()),
        Ok(_) => Err(internal("the session changed when it was read back")),
        Err(e) => Err(internal(e)),
    };
    let Some(out) = out.filter(|p| p != Path::new("-")) else {
        let body: Value = serde_json::from_slice(&bytes).map_err(internal)?;
        same(body.to_string().as_bytes())?;
        for note in notes {
            eprintln!("note: {note}");
        }
        return Ok(body);
    };
    same(&bytes)?;
    vms::write_new(&out, &bytes)?;
    Ok(
        json!({"schema_version":"1.0","kind":"sensors","status":"created",
        "file":out.display().to_string(),"sensor":id,"notes":notes,
        "session_sha256":vms::digest(&bytes),"summary":describe(&s)}),
    )
}
