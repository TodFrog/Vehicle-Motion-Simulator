//! The newest runs of a folder, for a list. Only loading a run checks all of its files.
use super::{MANIFEST, PREFIX, RUN, SEAL, SESSION, SUCCEEDED};
use serde::Deserialize;
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use vms_runner::{digest, full::models};

/// Folders that are opened for a list. Others are older.
const SEARCHED: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    /// `None` for an experiment whose session cannot be read.
    pub case_id: Option<String>,
}

/// Whether this is the ID of an experiment, and not of a run of the runner.
pub fn is_experiment(id: &str) -> bool {
    id.starts_with(PREFIX)
}

/// The folder of an experiment. An ID is never a path.
pub fn run_folder(root: &Path, id: &str) -> Result<PathBuf, String> {
    let plain = |x: u8| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'-';
    if !(5..=64).contains(&id.len()) || !is_experiment(id) || !id.bytes().all(plain) {
        return Err("expected a lab run ID, not a path".into());
    }
    Ok(root.join(id))
}

/// When the run started, for runs whose files have the same time: the first
/// number of the ID. The ID of a run with a request key has no time in it.
fn started(id: &str) -> Option<u64> {
    let mut parts = id.split('-');
    let timed = parts.next()? != "req";
    let start = u64::from_str_radix(parts.next()?, 16).ok();
    start.filter(|_| timed)
}

/// At most `most` finished runs of a full vehicle in `root`, the newest first:
/// experiments and runs of the runner.
pub fn recent(root: &Path, most: usize) -> Vec<Listed> {
    let Ok(dirs) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<_> = dirs
        .flatten()
        .filter_map(|d| {
            if !d.file_type().ok()?.is_dir() {
                return None;
            }
            let id = d.file_name().into_string().ok()?;
            if !is_experiment(&id) && !vms_runner::is_run_id(&id) {
                return None;
            }
            let manifest = d.path().join(MANIFEST.name).metadata().ok()?;
            Some((manifest.modified().ok()?, started(&id), id))
        })
        .collect();
    found.sort_unstable_by(|a, b| b.cmp(a));
    found
        .into_iter()
        .take(SEARCHED)
        .filter_map(|(_, _, id)| {
            let case_id = if is_experiment(&id) {
                experiment(&root.join(&id), &id)?
            } else {
                Some(vms_runner::case_id(root, &id)?)
            };
            Some(Listed { id, case_id })
        })
        .take(most)
        .collect()
}

/// The case ID of an experiment that was written to the end.
fn experiment(dir: &Path, id: &str) -> Option<Option<String>> {
    #[derive(Deserialize)]
    struct Header {
        kind: String,
        status: String,
        run_id: String,
        model: String,
    }
    let manifest = MANIFEST.read(dir).ok()?;
    let h: Header = serde_json::from_slice(&manifest).ok()?;
    let finished = h.kind == RUN
        && h.status == SUCCEEDED
        && h.run_id == id
        && models::find(&h.model).is_some()
        && SEAL.read(dir).ok()? == digest(&manifest).as_bytes();
    finished.then(|| case_id(dir))
}

/// Without the up to 80 MiB of the session. It is written without spaces and
/// the ID is among its first entries.
fn case_id(dir: &Path) -> Option<String> {
    let mut start = Vec::with_capacity(512);
    let file = File::open(SESSION.find(dir).ok()?).ok()?;
    file.take(512).read_to_end(&mut start).ok()?;
    let start = String::from_utf8_lossy(&start);
    let (_, id) = start.split_once("\"case_id\":")?;
    let mut values = serde_json::Deserializer::from_str(id).into_iter();
    values.next()?.ok()
}
