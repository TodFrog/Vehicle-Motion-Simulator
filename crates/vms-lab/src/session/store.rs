//! The checksum of the manifest is the last file and the completion marker.
use super::{SESSION_LIMIT, Session};
use crate::experiment::{MAX_TARGETS_SHOWN, Outcome};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use vms_runner::full::{self, models};
use vms_runner::{APP_VERSION, check_new, digest, read_file, write_new};

const SIGNAL_LIMIT: u64 = 100 * 1024 * 1024;
const FRAME_LIMIT: u64 = 384 * 1024 * 1024;
const META_LIMIT: u64 = 1024 * 1024;
/// Application versions that introduced lab runs, and maps in them.
const FIRST_RUNS: &str = "0.5.0";
const FIRST_MAPS: &str = "0.6.0";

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

fn reserve(root: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(root).map_err(err)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_nanos();
    for i in 0..100 {
        let dir = root.join(format!("lab-{nanos:x}-{:x}-{i}", std::process::id()));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(err(e)),
        }
    }
    Err("cannot reserve a new experiment directory".into())
}

struct Artifact {
    file: Option<File>,
    hash: Sha256,
    remaining: u64,
}

impl Write for Artifact {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.remaining {
            return Err(io::Error::other("experiment artifact size limit exceeded"));
        }
        if let Some(file) = &mut self.file {
            file.write_all(buf)?;
        }
        self.hash.update(buf);
        self.remaining -= buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}

impl Artifact {
    // Replay uses the same encoders and bounds without creating files.
    fn new(dir: Option<&Path>, name: &str, limit: u64) -> Result<Self, String> {
        Ok(Self {
            file: dir
                .map(|d| File::create_new(d.join(name)))
                .transpose()
                .map_err(err)?,
            hash: Sha256::new(),
            remaining: limit,
        })
    }
    fn finish(self) -> Result<String, String> {
        if let Some(file) = self.file {
            file.sync_all().map_err(err)?;
        }
        Ok(format!("{:x}", self.hash.finalize()))
    }
}

fn signals(dir: Option<&Path>, extended: bool, outcome: &Outcome) -> Result<String, String> {
    let artifact = Artifact::new(dir, "signals.csv", SIGNAL_LIMIT)?;
    let mut csv = csv::WriterBuilder::new()
        .has_headers(false)
        .from_writer(artifact);
    let names = if extended {
        full::extended_columns()
    } else {
        full::columns()
    };
    csv.write_record(&names).map_err(err)?;
    for s in &outcome.samples {
        // Same positions as vms-runner Sample::row; keep the 72-column prefix stable.
        let mut row = [0.; 80];
        row[0] = s.time_s;
        row[1..29].copy_from_slice(&s.state[..28]);
        row[29..72].copy_from_slice(&s.obs.channels());
        row[72..].copy_from_slice(&s.state[28..]);
        if !row.iter().all(|x| x.is_finite()) {
            return Err("nonfinite output sample".into());
        }
        csv.serialize(&row[..names.len()]).map_err(err)?;
    }
    csv.into_inner().map_err(err)?.finish()
}

fn frames(dir: Option<&Path>, outcome: &Outcome) -> Result<String, String> {
    let artifact = Artifact::new(dir, "frames.jsonl", FRAME_LIMIT)?;
    let mut writer = BufWriter::with_capacity(64 * 1024, artifact);
    for frame in &outcome.frames {
        serde_json::to_writer(&mut writer, frame).map_err(err)?;
        writer.write_all(b"\n").map_err(err)?;
    }
    writer.into_inner().map_err(err)?.finish()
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
    let checked = check_new(&dir.join("session.json")).map_err(err);
    let _ = fs::remove_dir(dir);
    checked
}

/// New directory only. An interrupted write is never a completed experiment.
pub fn save_run(root: &Path, session: &Session, outcome: &Outcome) -> Result<PathBuf, String> {
    let bytes = session.encode()?;
    check_output(session, outcome)?;
    let dir = reserve(root)?;
    let session_sha256 = digest(&bytes);
    write_new(&dir.join("session.json"), &bytes).map_err(err)?;
    drop(bytes);
    let signals_sha256 = signals(Some(&dir), session.case.model() != full::MODEL, outcome)?;
    let frames_sha256 = frames(Some(&dir), outcome)?;
    let stats=serde_json::to_vec_pretty(&json!({
        "schema_version":"1.0","kind":"vms-lab-stats","stats":outcome.stats,
        "refinement_limited":outcome.refinement_limited,"warnings":outcome.warnings,"timing":outcome.timing
    })).map_err(err)?;
    if stats.len() as u64 > META_LIMIT {
        return Err("oversized stats".into());
    }
    write_new(&dir.join("stats.json"), &stats).map_err(err)?;
    let manifest = Manifest {
        schema_version: "1.0".into(),
        kind: "vms-lab-run".into(),
        status: "succeeded".into(),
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
    write_new(&dir.join("manifest.json"), &data).map_err(err)?;
    write_new(&dir.join("manifest.sha256"), digest(&data).as_bytes()).map_err(err)?;
    Ok(dir)
}

fn regular(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = dir.join(name);
    if !path.symlink_metadata().map_err(err)?.is_file() {
        return Err(format!("expected regular file {name}"));
    }
    Ok(path)
}

fn verify(dir: &Path, name: &str, limit: u64, expected: &str, lines: usize) -> Result<(), String> {
    let mut input = File::open(regular(dir, name)?)
        .map_err(err)?
        .take(limit + 1);
    let mut buf = [0u8; 65536];
    let mut hash = Sha256::new();
    let mut count = 0;
    loop {
        let n = input.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        count += buf[..n].iter().filter(|&&b| b == b'\n').count();
    }
    if input.limit() == 0 || count != lines || format!("{:x}", hash.finalize()) != expected {
        return Err(format!("{name} size, line count or checksum mismatch"));
    }
    Ok(())
}

/// Verify all fixed-name artifacts and return the input for an explicit rerun.
pub fn load_run(dir: &Path) -> Result<Session, String> {
    Session::load_for_replay(dir).map(|(session, _)| session)
}

/// Checksums and summaries from the same verified snapshot as the input.
pub struct Replay {
    expected_input: String,
    manifest: Manifest,
    stats: serde_json::Value,
}

impl Replay {
    /// Verify the recomputation before attributing the original ID to it.
    /// Wall-clock timings naturally differ between executions.
    pub fn verify(&self, outcome: &Outcome) -> Result<(), String> {
        let m = &self.manifest;
        if self.expected_input != outcome.input_hash
            || m.samples != outcome.samples.len()
            || m.samples != outcome.frames.len()
        {
            return Err("replay input or sample count mismatch".into());
        }
        if signals(None, m.model != full::MODEL, outcome)? != m.signals_sha256 {
            return Err("replay differs from recorded signals.csv".into());
        }
        if frames(None, outcome)? != m.frames_sha256 {
            return Err("replay differs from recorded frames.jsonl".into());
        }
        if self.stats["stats"] != json!(outcome.stats)
            || self.stats["warnings"] != json!(outcome.warnings)
            || self.stats["refinement_limited"] != outcome.refinement_limited
        {
            return Err("replay differs from recorded stats.json".into());
        }
        Ok(())
    }
}

impl Session {
    pub fn load_for_replay(dir: &Path) -> Result<(Self, Replay), String> {
        let read = |name: &str, limit| read_file(&regular(dir, name)?, limit).map_err(err);
        let data = read("manifest.json", META_LIMIT)?;
        if read("manifest.sha256", 64)? != digest(&data).as_bytes() {
            return Err("manifest checksum mismatch".into());
        }
        let m: Manifest = serde_json::from_slice(&data).map_err(err)?;
        if m.schema_version != "1.0"
            || m.kind != "vms-lab-run"
            || m.status != "succeeded"
            || !models::readable(&m.app_version, FIRST_RUNS)
            || !m.run_id.starts_with("lab-")
            || dir.file_name().and_then(|s| s.to_str()) != Some(&m.run_id)
        {
            return Err("unsupported experiment version, identity or status".into());
        }
        let bytes = read("session.json", SESSION_LIMIT)?;
        if digest(&bytes) != m.session_sha256 {
            return Err("session checksum mismatch".into());
        }
        let session = Session::decode(&bytes)?;
        drop(bytes);
        if m.model != session.case.model()
            || !models::of(&session.case).readable_from(&m.app_version)
            || (session.lab.map.is_some() && !models::readable(&m.app_version, FIRST_MAPS))
            || m.plan_hash != session.case.hash_for(&m.app_version)
            || m.samples != session.case.ticks() as usize + 1
            || m.input_hash
                != Outcome::hash_inputs_for(&session.case, &session.lab, &m.app_version)?
        {
            return Err("inconsistent session model, input hash or grid".into());
        }
        let stats = read("stats.json", META_LIMIT)?;
        if digest(&stats) != m.stats_sha256 {
            return Err("stats checksum mismatch".into());
        }
        let stats: serde_json::Value = serde_json::from_slice(&stats).map_err(err)?;
        if stats["schema_version"] != "1.0"
            || stats["kind"] != "vms-lab-stats"
            || !stats["stats"].is_object()
        {
            return Err("unsupported stats format".into());
        }
        verify(
            dir,
            "signals.csv",
            SIGNAL_LIMIT,
            &m.signals_sha256,
            m.samples + 1,
        )?;
        verify(
            dir,
            "frames.jsonl",
            FRAME_LIMIT,
            &m.frames_sha256,
            m.samples,
        )?;
        let expected_input = Outcome::hash_inputs(&session.case, &session.lab)?;
        Ok((
            session,
            Replay {
                expected_input,
                manifest: m,
                stats,
            },
        ))
    }
}
