//! Experiments with traffic, sensors, a controller clock or recorded pedals.
//! One session file holds every input, so a run needs nothing else.
use super::*;
use vms_lab::experiment::{self, Ecu, Lab as Experiment};
use vms_lab::session::{self, SESSION_LIMIT, Session};
use vms_lab::world::{Acc, Example, MAX_SENSORS, Motion, World, default_sensors};

#[derive(Args)]
pub(super) struct LabInit {
    /// Full-car case file, or - for one JSON document on stdin.
    case: PathBuf,
    /// Recorded vms-traffic@1 pair, named by its .csv or .json file.
    #[arg(long, conflicts_with = "scene")]
    traffic: Option<PathBuf>,
    /// Synthetic vehicle ahead, placed for the speed of the case.
    #[arg(long, value_parser = ["follow", "brake", "cut-in"])]
    scene: Option<String>,
    /// Number of suggested sensors, 0 to 12. Defaults to 1 with traffic or --acc, otherwise 0.
    #[arg(long)]
    sensors: Option<usize>,
    /// Named sensor placement, e.g. hyundai-ioniq-5-drive. See vms sensors list.
    #[arg(long, conflicts_with = "sensors")]
    layout: Option<String>,
    /// A local map JSON previously made by vms map. Embedded in the resulting session.
    #[arg(long)]
    map: Option<PathBuf>,
    /// Align with this road ID and steer towards its centreline. Retains throttle and brakes.
    #[arg(long, requires = "map", conflicts_with = "driver")]
    route: Option<String>,
    /// Start at the last point of a two-way road and follow it backwards.
    #[arg(long, requires = "route")]
    reverse: bool,
    /// Add the sample cruise controller, set to the speed of the case.
    #[arg(long, conflicts_with = "driver")]
    acc: bool,
    /// Simulated controller period. Any controller option enables the clock [default: 20000]
    #[arg(long)]
    ecu_period_us: Option<u32>,
    /// From computation to effect [default: 1000]
    #[arg(long)]
    delay_us: Option<u32>,
    /// Allowed delay, at most one period [default: the period]
    #[arg(long)]
    deadline_us: Option<u32>,
    /// Recorded steering and pedals as CSV.
    #[arg(long)]
    driver: Option<PathBuf>,
    /// Free text shown with the vehicle. It never changes a parameter.
    #[arg(long)]
    vehicle_label: Option<String>,
    /// New session file. Without it, or with -, stdout carries the session itself.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
pub(super) struct Lab {
    /// Session file, - for stdin, or with --check the folder of a completed run.
    input: PathBuf,
    /// Check the session or the stored run without computing anything.
    #[arg(long)]
    check: bool,
}

fn invalid(message: impl ToString) -> Error {
    Error::new(2, "INVALID_INPUT", "validate", message)
}

fn seconds(us: u32) -> f64 {
    f64::from(us) / 1e6
}

impl LabInit {
    fn ecu(&self) -> Option<Ecu> {
        let given = [self.ecu_period_us, self.delay_us, self.deadline_us];
        given.iter().any(Option::is_some).then(|| {
            let standard = Ecu::default();
            let period_us = self.ecu_period_us.unwrap_or(standard.period_us);
            Ecu {
                period_us,
                delay_us: self.delay_us.unwrap_or(standard.delay_us),
                deadline_us: self.deadline_us.unwrap_or(period_us),
            }
        })
    }

    /// The session, and what the user should know about its duration.
    fn session(&self) -> Result<(Session, Vec<String>)> {
        let case = full::parse(&input_bytes(&self.case)?)?;
        let surrounded = self.traffic.is_some() || self.scene.is_some() || self.acc;
        let sensors = self.sensors.unwrap_or(usize::from(surrounded));
        if sensors > MAX_SENSORS {
            return Err(invalid(format!("expected 0 to {MAX_SENSORS} sensors")).at("--sensors"));
        }
        if self.acc && sensors == 0 {
            return Err(invalid("--acc needs at least one sensor").at("--sensors"));
        }
        let (speed, duration) = (case.input.speed_kmh, seconds(case.duration_us));
        let mut notes = Vec::new();
        let mut world = if let Some(name) = &self.scene {
            let scene = match name.as_str() {
                "follow" => Example::Following,
                "brake" => Example::HardBraking,
                _ => Example::CutIn,
            };
            if duration < scene.duration_s() {
                notes.push(format!(
                    "the case lasts {duration} s and was not changed; this scene is suggested for {} s",
                    scene.duration_s()
                ));
            }
            scene.world(&case.params, speed, sensors, self.acc)
        } else {
            let traffic = match &self.traffic {
                Some(path) => vms_lab::import::load_traffic(path)
                    .map_err(|e| invalid(e).at(path.display()))?,
                None => Vec::new(),
            };
            let end = traffic
                .iter()
                .filter_map(|t| match &t.motion {
                    Motion::Trajectory { points } => points.last().map(|p| p.time_s),
                    Motion::Drive { .. } => None,
                })
                .fold(0., f64::max);
            if !traffic.is_empty() && end < duration {
                notes.push(format!(
                    "recorded vehicles are gone after {end} s; the case continues to {duration} s"
                ));
            }
            World {
                seed: 42,
                sensors: default_sensors(sensors, &case.params),
                traffic,
                acc: self.acc.then(|| Acc {
                    set_speed_kmh: speed,
                    ..Acc::default()
                }),
            }
        };
        if let Some(name) = &self.layout {
            let layout = name
                .parse()
                .map_err(|e: String| invalid(e).at("--layout"))?;
            vms_lab::layouts::apply(&mut world, &case.params, case.step_us, layout)
                .map_err(|e| invalid(e).at("--layout"))?;
        }
        let mut map = self.map.as_deref().map(maps::read).transpose()?;
        let follow_route = if let Some(id) = &self.route {
            let m = map
                .as_mut()
                .ok_or_else(|| invalid("--route requires --map"))?;
            let i = m
                .roads
                .iter()
                .position(|road| road.id == *id)
                .ok_or_else(|| invalid("unknown road id").at("--route"))?;
            let start = if self.reverse {
                m.roads[i].centerline.len() - 1
            } else {
                0
            };
            m.align_road(i, start, self.reverse)
                .map_err(|e| invalid(e).at("--route"))?;
            notes.push("The selected road defines the origin and heading. Pure pursuit replaces steering. Inputs for speed and braking are preserved.".into());
            Some(vms_lab::map::Route {
                road_id: id.clone(),
                reverse: self.reverse,
            })
        } else {
            None
        };
        let driver = self
            .driver
            .as_deref()
            .map(|path| session::read_driver(path).map_err(|e| invalid(e).at(path.display())))
            .transpose()?;
        let session = Session {
            case,
            lab: Experiment {
                world,
                ecu: self.ecu(),
                driver,
                map,
                follow_route,
            },
            vehicle_label: self.vehicle_label.clone(),
        };
        session.validate().map_err(invalid)?;
        Ok((session, notes))
    }
}

fn encode(session: &Session) -> Result<Vec<u8>> {
    session
        .encode()
        .map_err(|e| Error::new(6, "INTERNAL_ERROR", "lab", e))
}

/// What the experiment contains, without the recorded points.
fn describe(s: &Session, sha256: &str) -> Value {
    let world = &s.lab.world;
    json!({"case_id":s.case.case_id,"model":s.case.model(),"plan_hash":s.case.hash(),
        "session_sha256":sha256,"vehicle_label":s.vehicle_label,
        "speed_kmh":s.case.input.speed_kmh,"duration_s":seconds(s.case.duration_us),
        "step_us":s.case.step_us,"samples":u64::from(s.case.ticks())+1,"method":s.case.method,
        "map":s.lab.map.as_ref().map(|m| json!({"roads":m.roads.len(),"obstacles":m.obstacles.iter().map(|o|&o.id).collect::<Vec<_>>(),"osm":m.osm,"origin":m.origin})),
        "follow_route":s.lab.follow_route,
        "traffic":world.traffic.iter().map(|t| &t.id).collect::<Vec<_>>(),
        "sensors":world.sensors.iter().map(|x| &x.id).collect::<Vec<_>>(),
        "acc":world.acc.is_some(),"ecu":s.lab.ecu,"driver":s.lab.driver.is_some()})
}

pub(super) fn init(args: LabInit) -> Result<Value> {
    let (session, notes) = args.session()?;
    let bytes = encode(&session)?;
    let changed = |e: String| Error::new(6, "INTERNAL_ERROR", "lab", e);
    // What a later command reads must be the session that was checked here.
    let same = |text: &[u8]| -> Result<()> {
        let read = Session::decode(text).map_err(changed)?;
        if encode(&read)? == bytes {
            Ok(())
        } else {
            Err(changed("the session changed when it was read back".into()))
        }
    };
    let Some(out) = args.out.filter(|p| p != Path::new("-")) else {
        let body: Value = serde_json::from_slice(&bytes).map_err(|e| changed(e.to_string()))?;
        same(body.to_string().as_bytes())?;
        for note in notes {
            eprintln!("note: {note}");
        }
        return Ok(body);
    };
    same(&bytes)?;
    vms::write_new(&out, &bytes)?;
    Ok(
        json!({"schema_version":"1.0","kind":"lab-init","status":"created",
        "file":out.display().to_string(),"notes":notes,
        "summary":describe(&session, &vms::digest(&bytes))}),
    )
}

pub(super) fn run(args: Lab, root: &Path) -> Result<Value> {
    if args.input.is_dir() {
        if !args.check {
            return Err(
                Error::new(2, "INVALID_ARGUMENT", "parse", "a run folder needs --check")
                    .at(args.input.display()),
            );
        }
        let session = session::load_run(&args.input)
            .map_err(|e| Error::new(6, "INTEGRITY_ERROR", "verify", e).at(args.input.display()))?;
        return Ok(
            json!({"schema_version":"1.0","kind":"lab","status":"intact",
            "run_dir":args.input.display().to_string(),
            "summary":describe(&session, &vms::digest(&encode(&session)?))}),
        );
    }
    let bytes = if args.input == Path::new("-") {
        vms::read_bounded(io::stdin().lock(), SESSION_LIMIT)
    } else {
        vms::read_file(&args.input, SESSION_LIMIT)
    }?;
    let session = Session::decode(&bytes).map_err(|e| invalid(e).at(args.input.display()))?;
    let summary = describe(&session, &vms::digest(&encode(&session)?));
    if args.check {
        return Ok(json!({"schema_version":"1.0","kind":"lab","status":"valid","summary":summary}));
    }
    let outcome = experiment::simulate(&session.case, &session.lab, || false)
        .map_err(|e| Error::new(5, "MODEL_RANGE", "simulate", e))?;
    let dir = session::save_run(root, &session, &outcome)
        .map_err(|e| Error::new(6, "IO_ERROR", "storage", e).at(root.display()))?;
    Ok(
        json!({"schema_version":"1.0","kind":"lab","status":"succeeded",
        "run_dir":dir.display().to_string(),"backend":"cpu","precision":"f64",
        "stats":outcome.stats,"warnings":outcome.warnings,
        "refinement_limited":outcome.refinement_limited,"timing":outcome.timing,
        "summary":summary}),
    )
}
