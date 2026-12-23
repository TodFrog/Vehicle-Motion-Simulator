//! Experiments with traffic, sensors, a controller clock or recorded pedals.
//! One session file holds every input, so a run needs nothing else.
use super::map;
use crate::io;
use crate::reply::{self, invalid};
use clap::Args;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vms_lab::experiment::{self, Ecu, Lab as Experiment};
use vms_lab::session::{self, Session};
use vms_lab::world::{Acc, Example, MAX_SENSORS, Motion, World, default_sensors};
use vms_runner::{self as vms, Error, Result};

/// Prepare a local experiment with traffic, sensors or recorded controls.
#[derive(Args)]
pub(crate) struct LabInit {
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

/// Run a CPU experiment, or verify an existing experiment with --check.
#[derive(Args)]
pub(crate) struct Lab {
    /// Session file, - for stdin, or with --check the folder of a completed run.
    input: PathBuf,
    /// Check the session or the stored run without computing anything.
    #[arg(long)]
    check: bool,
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
        let case = io::full_case(&self.case)?;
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
        let mut map = self.map.as_deref().map(map::read).transpose()?;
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
    session.encode().map_err(|e| reply::internal("lab", e))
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

impl LabInit {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let (session, notes) = self.session()?;
        let bytes = encode(&session)?;
        io::hand_over(&session, &bytes, self.out, notes, |file, notes| {
            reply::body(
                "lab-init",
                json!({"status":"created","file":file,"notes":notes,
                "summary":describe(&session, &vms::digest(&bytes))}),
            )
        })
    }
}

impl Lab {
    pub(super) fn run(self, runs: &Path) -> Result<Value> {
        if self.input.is_dir() {
            if !self.check {
                return Err(Error::new(
                    2,
                    "INVALID_ARGUMENT",
                    "parse",
                    "a run folder needs --check",
                )
                .at(self.input.display()));
            }
            let session = session::load_run(&self.input).map_err(|e| {
                Error::new(6, "INTEGRITY_ERROR", "verify", e).at(self.input.display())
            })?;
            return Ok(reply::body(
                "lab",
                json!({"status":"intact","run_dir":self.input.display().to_string(),
                "summary":describe(&session, &vms::digest(&encode(&session)?))}),
            ));
        }
        let session = io::session(&self.input)?;
        let summary = describe(&session, &vms::digest(&encode(&session)?));
        if self.check {
            return Ok(reply::body(
                "lab",
                json!({"status":"valid","summary":summary}),
            ));
        }
        let unwritable = |e| Error::new(6, "IO_ERROR", "storage", e).at(runs.display());
        session::check_runs_folder(runs).map_err(unwritable)?;
        let outcome = experiment::simulate(&session.case, &session.lab, || false)
            .map_err(|e| Error::new(5, "MODEL_RANGE", "simulate", e))?;
        let dir = session::save_run(runs, &session, &outcome).map_err(unwritable)?;
        Ok(reply::body(
            "lab",
            json!({"status":"succeeded","run_dir":dir.display().to_string(),
            "backend":"cpu","precision":"f64",
            "stats":outcome.stats,"warnings":outcome.warnings,
            "refinement_limited":outcome.refinement_limited,"timing":outcome.timing,
            "summary":summary}),
        ))
    }
}
