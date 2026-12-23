//! Reads a run folder and compares a new calculation with it.
use super::{
    FIRST_MAPS, FIRST_RUNS, FRAME_LIMIT, META_LIMIT, Manifest, SIGNAL_LIMIT, err, frames, signals,
};
use crate::experiment::Outcome;
use crate::session::{SESSION_LIMIT, Session};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
use vms_runner::full::models::{self, Model};
use vms_runner::{digest, read_file};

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
    model: &'static Model,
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
        if signals(None, self.model, outcome)? != m.signals_sha256 {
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
        let model = models::of(&session.case);
        if m.model != model.name
            || !model.readable_from(&m.app_version)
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
                model,
                manifest: m,
                stats,
            },
        ))
    }
}
