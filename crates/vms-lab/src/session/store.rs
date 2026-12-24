//! Run folders: their files in the order in which they are written, their
//! formats, and the application versions whose runs can be read.
use super::{SESSION_LIMIT, Session};
use crate::experiment::{Lab, MAX_TARGETS_SHOWN, Outcome};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    io::{self, BufWriter, Write},
    panic::resume_unwind,
    path::{Path, PathBuf},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
use vms_runner::full::{self, models, models::Model};
use vms_runner::{APP_VERSION, check_new, digest, write_new};

mod artifact;
mod history;
mod load;
use artifact::Artifact;
pub use history::{Listed, is_experiment, recent, run_folder};
pub use load::{load_run, read_signals};

const MIB: u64 = 1024 * 1024;

/// A file of a run folder and the most bytes that it may hold.
struct Part {
    name: &'static str,
    limit: u64,
}

const fn part(name: &'static str, limit: u64) -> Part {
    Part { name, limit }
}

const SESSION: Part = part("session.json", SESSION_LIMIT);
const SIGNALS: Part = part("signals.csv", 100 * MIB);
const FRAMES: Part = part("frames.jsonl", 384 * MIB);
const STATS: Part = part("stats.json", MIB);
const MANIFEST: Part = part("manifest.json", MIB);
/// The checksum of the manifest comes last and marks a finished run.
const SEAL: Part = part("manifest.sha256", 64);

const SCHEMA: &str = "1.0";
const RUN: &str = "vms-lab-run";
const RUN_STATS: &str = "vms-lab-stats";
const SUCCEEDED: &str = "succeeded";
/// How the folder of a run starts.
const PREFIX: &str = "lab-";
/// Application versions that introduced lab runs, and maps in them.
const FIRST_RUNS: &str = "0.5.0";
const FIRST_MAPS: &str = "0.6.0";

/// The first application version that knew every setting of this experiment.
fn first_version(lab: &Lab) -> &'static str {
    let Lab {
        map,
        // Needs a map.
        follow_route: _,
        // From the first runs on.
        world: _,
        ecu: _,
        driver: _,
    } = lab;
    if map.is_some() {
        FIRST_MAPS
    } else {
        FIRST_RUNS
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: String,
    kind: String,
    status: String,
    app_version: String,
    run_id: String,
    model: String,
    plan_hash: String,
    input_hash: String,
    samples: usize,
    session_sha256: String,
    signals_sha256: String,
    frames_sha256: String,
    stats_sha256: String,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Part {
    fn write(&self, dir: &Path, bytes: &[u8]) -> Result<(), String> {
        write_new(&dir.join(self.name), bytes).map_err(err)
    }
}

fn reserve(root: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(root).map_err(err)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_nanos();
    for i in 0..100 {
        let dir = root.join(format!("{PREFIX}{nanos:x}-{:x}-{i}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        }
    }
    Err("cannot reserve a new experiment directory".into())
}

fn signals(dir: Option<&Path>, model: &Model, outcome: &Outcome) -> Result<String, String> {
    let artifact = Artifact::new(dir, &SIGNALS)?;
    let written = full::write_signals(artifact, model, &outcome.samples);
    written.map_err(err)?.finish()
}

fn frames(dir: Option<&Path>, outcome: &Outcome) -> Result<String, String> {
    let artifact = Artifact::new(dir, &FRAMES)?;
    let mut writer = BufWriter::with_capacity(64 * 1024, artifact);
    for frame in &outcome.frames {
        serde_json::to_writer(&mut writer, frame).map_err(err)?;
        writer.write_all(b"\n").map_err(err)?;
    }
    writer.into_inner().map_err(err)?.finish()
}

/// Handles signals.csv and frames.jsonl at the same time and returns both
/// results. The two files hold nearly all bytes of a run.
fn both<T: Send>(signals: impl FnOnce() -> T, frames: impl FnOnce() -> T + Send) -> (T, T) {
    thread::scope(|scope| {
        let frames = scope.spawn(frames);
        let signals = signals();
        (signals, frames.join().unwrap_or_else(|e| resume_unwind(e)))
    })
}

fn check_output(session: &Session, outcome: &Outcome) -> Result<(), String> {
    let n = session.case.ticks() as usize + 1;
    if outcome.input_hash != Outcome::hash_inputs(&session.case, &session.lab)?
        || outcome.samples.len() != n
        || outcome.frames.len() != n
    {
        return Err("experiment inputs or sample count differ from the result".into());
    }
    let step = session.case.step_us;
    let dt = f64::from(step) * 1e-6;
    let world = &session.lab.world;
    for (i, (s, f)) in outcome.samples.iter().zip(&outcome.frames).enumerate() {
        if s.time_s != i as f64 * dt
            || f.time_us != i as u64 * u64::from(step)
            || f.sensors.len() != world.sensors.len()
            || f.targets.len() != session.lab.target_count().min(MAX_TARGETS_SHOWN)
            || f.acc.is_some() != world.acc.is_some()
        {
            return Err(format!("unexpected grid or world at tick {i}"));
        }
    }
    Ok(())
}

/// Checks that `save_run` can store a run here, before a long simulation whose
/// result would be lost otherwise. Creates `root`, but leaves no run folder.
pub fn check_runs_folder(root: &Path) -> Result<(), String> {
    let dir = reserve(root)?;
    let checked = check_new(&dir.join(SESSION.name)).map_err(err);
    let _ = fs::remove_dir(dir);
    checked
}

/// New directory only. An interrupted write is never a completed experiment.
pub fn save_run(root: &Path, session: &Session, outcome: &Outcome) -> Result<PathBuf, String> {
    let bytes = session.encode()?;
    check_output(session, outcome)?;
    let dir = reserve(root)?;
    let session_sha256 = digest(&bytes);
    SESSION.write(&dir, &bytes)?;
    drop(bytes);
    let (signals_sha256, frames_sha256) = both(
        || signals(Some(&dir), models::of(&session.case), outcome),
        || frames(Some(&dir), outcome),
    );
    let (signals_sha256, frames_sha256) = (signals_sha256?, frames_sha256?);
    let stats=serde_json::to_vec_pretty(&json!({
        "schema_version":SCHEMA,"kind":RUN_STATS,"stats":outcome.stats,
        "refinement_limited":outcome.refinement_limited,"warnings":outcome.warnings,"timing":outcome.timing
    })).map_err(err)?;
    if stats.len() as u64 > STATS.limit {
        return Err("oversized stats".into());
    }
    STATS.write(&dir, &stats)?;
    let manifest = Manifest {
        schema_version: SCHEMA.into(),
        kind: RUN.into(),
        status: SUCCEEDED.into(),
        app_version: APP_VERSION.into(),
        run_id: dir.file_name().unwrap().to_string_lossy().into_owned(),
        model: session.case.model().into(),
        plan_hash: session.case.hash(),
        input_hash: outcome.input_hash.clone(),
        samples: outcome.samples.len(),
        session_sha256,
        signals_sha256,
        frames_sha256,
        stats_sha256: digest(&stats),
    };
    let data = serde_json::to_vec_pretty(&manifest).map_err(err)?;
    MANIFEST.write(&dir, &data)?;
    SEAL.write(&dir, digest(&data).as_bytes())?;
    Ok(dir)
}
