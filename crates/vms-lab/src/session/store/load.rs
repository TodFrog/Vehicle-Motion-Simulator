//! Reads a run folder and compares a new calculation with it.
use super::{
    FIRST_RUNS, FRAMES, MANIFEST, Manifest, PREFIX, Part, RUN, RUN_STATS, SCHEMA, SEAL, SESSION,
    SIGNALS, STATS, SUCCEEDED, both, err, first_version, frames, signals,
};
use crate::experiment::Outcome;
use crate::session::Session;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
use vms_runner::full::models::{self, Model};
use vms_runner::{digest, read_file};

impl Part {
    pub(super) fn find(&self, dir: &Path) -> Result<PathBuf, String> {
        let path = dir.join(self.name);
        if !path.symlink_metadata().map_err(err)?.is_file() {
            return Err(format!("expected regular file {}", self.name));
        }
        Ok(path)
    }

    pub(super) fn read(&self, dir: &Path) -> Result<Vec<u8>, String> {
        read_file(&self.find(dir)?, self.limit).map_err(err)
    }

    /// Reads in pieces, for the parts that are too large to keep.
    fn verify(&self, dir: &Path, expected: &str, lines: usize) -> Result<(), String> {
        let mut input = File::open(self.find(dir)?)
            .map_err(err)?
            .take(self.limit + 1);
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
            return Err(format!(
                "{} size, line count or checksum mismatch",
                self.name
            ));
        }
        Ok(())
    }
}

/// The recorded signals.csv of a run after a check of all its files.
pub fn read_signals(dir: &Path) -> Result<Vec<u8>, String> {
    let (_, replay) = Session::load_for_replay(dir)?;
    // The file may have changed since it was checked in pieces.
    let data = SIGNALS.read(dir)?;
    if digest(&data) != replay.manifest.signals_sha256 {
        return Err(format!("{} checksum mismatch", SIGNALS.name));
    }
    Ok(data)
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
        let (signals, frames) = both(
            || signals(None, self.model, outcome),
            || frames(None, outcome),
        );
        if signals? != m.signals_sha256 {
            return Err("replay differs from recorded signals.csv".into());
        }
        if frames? != m.frames_sha256 {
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
        let data = MANIFEST.read(dir)?;
        if SEAL.read(dir)? != digest(&data).as_bytes() {
            return Err("manifest checksum mismatch".into());
        }
        let m: Manifest = serde_json::from_slice(&data).map_err(err)?;
        if m.schema_version != SCHEMA
            || m.kind != RUN
            || m.status != SUCCEEDED
            || !models::readable(&m.app_version, FIRST_RUNS)
            || !m.run_id.starts_with(PREFIX)
            || dir.file_name().and_then(|s| s.to_str()) != Some(&m.run_id)
        {
            return Err("unsupported experiment version, identity or status".into());
        }
        let bytes = SESSION.read(dir)?;
        if digest(&bytes) != m.session_sha256 {
            return Err("session checksum mismatch".into());
        }
        let session = Session::decode(&bytes)?;
        drop(bytes);
        let model = models::of(&session.case);
        if m.model != model.name
            || !model.readable_from(&m.app_version)
            || !models::readable(&m.app_version, first_version(&session.lab))
            || m.plan_hash != session.case.hash_for(&m.app_version)
            || m.samples != session.case.ticks() as usize + 1
            || m.input_hash
                != Outcome::hash_inputs_for(&session.case, &session.lab, &m.app_version)?
        {
            return Err("inconsistent session model, input hash or grid".into());
        }
        let stats = STATS.read(dir)?;
        if digest(&stats) != m.stats_sha256 {
            return Err("stats checksum mismatch".into());
        }
        let stats: serde_json::Value = serde_json::from_slice(&stats).map_err(err)?;
        if stats["schema_version"] != SCHEMA
            || stats["kind"] != RUN_STATS
            || !stats["stats"].is_object()
        {
            return Err("unsupported stats format".into());
        }
        let (signals, frames) = both(
            || SIGNALS.verify(dir, &m.signals_sha256, m.samples + 1),
            || FRAMES.verify(dir, &m.frames_sha256, m.samples),
        );
        signals.and(frames)?;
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
