//! Desktop adapter for self-contained CPU sessions.
use super::*;
use runner::Error;
use vms_lab::{
    experiment::{self, Lab},
    session::{self, Session},
    world::Rules,
};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Setup {
    pub lab: Lab,
    pub vehicle_label: Option<String>,
}

impl Setup {
    pub fn active(&self) -> bool {
        self.lab != Lab::default()
    }
    pub fn is_session(&self) -> bool {
        self.active() || self.vehicle_label.is_some()
    }
    fn session(&self, case: Case) -> Session {
        Session {
            case,
            lab: self.lab.clone(),
            vehicle_label: self.vehicle_label.clone(),
        }
    }
}

pub struct ExperimentTrace {
    pub setup: Arc<Setup>,
    pub frames: Vec<experiment::Frame>,
    pub stats: experiment::Stats,
    pub warnings: Vec<String>,
    pub timing: experiment::Timing,
}

impl Run {
    pub fn preview_with(case: Case, setup: Arc<Setup>) -> runner::Result<Self> {
        if !setup.is_session() {
            return Self::preview(case);
        }
        simulate(case, setup, None, &mut |_| Decision::Proceed)
    }

    pub fn setup(&self) -> Arc<Setup> {
        self.experiment
            .as_ref()
            .map(|trace| Arc::clone(&trace.setup))
            .unwrap_or_default()
    }

    pub fn matches_setup(&self, setup: &Arc<Setup>) -> bool {
        match &self.experiment {
            Some(trace) => {
                Arc::ptr_eq(&trace.setup, setup) || trace.setup.as_ref() == setup.as_ref()
            }
            None => !setup.is_session(),
        }
    }
}

fn unpack(session: Session) -> (Case, Arc<Setup>) {
    (
        session.case,
        Arc::new(Setup {
            lab: session.lab,
            vehicle_label: session.vehicle_label,
        }),
    )
}

fn invalid(e: String) -> Error {
    Error::new(2, "INVALID_INPUT", "validate", e)
}

pub fn read_input(path: &Path) -> runner::Result<(Case, Arc<Setup>)> {
    let bytes = runner::read_file(path, session::SESSION_LIMIT)?;
    #[derive(serde::Deserialize)]
    struct Header {
        kind: Option<String>,
    }
    let raw = bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes);
    if serde_json::from_slice::<Header>(raw).is_ok_and(|h| h.kind.as_deref() == Some("vms-lab")) {
        Session::decode(&bytes).map(unpack).map_err(invalid)
    } else {
        full::parse(&bytes).map(|c| (c, Arc::default()))
    }
}

pub fn save_input(case: &Case, setup: &Setup, path: &Path) -> runner::Result<()> {
    if !setup.is_session() {
        return save_case(case, path);
    }
    let bytes = setup.session(case.clone()).encode().map_err(invalid)?;
    // Refuse a file that exceeds an inner case limit after expansion.
    Session::decode(&bytes).map_err(invalid)?;
    runner::write_new(path, &bytes)
}

fn cancelled() -> Error {
    Error::new(3, "CANCELLED", "simulate", "실험을 취소했습니다.")
}

pub(super) fn simulate(
    case: Case,
    setup: Arc<Setup>,
    root: Option<&Path>,
    notify: &mut dyn FnMut(Progress) -> Decision,
) -> runner::Result<Run> {
    let unwritable = |e| Error::new(6, "IO_ERROR", "storage", e);
    if let Some(root) = root {
        session::check_runs_folder(root).map_err(unwritable)?;
    }
    let result = calculate(Rules::Current, &case, &setup.lab, root.is_some(), notify)?;
    let (case, run_id) = if let Some(root) = root {
        let input = setup.session(case);
        let path = session::save_run(root, &input, &result).map_err(unwritable)?;
        let id = path
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or_else(|| Error::new(6, "IO_ERROR", "storage", "invalid lab run ID"))?;
        (input.case, Some(id.to_owned()))
    } else {
        (case, None)
    };
    Ok(finish(case, setup, result, run_id))
}

fn calculate(
    rules: Rules,
    case: &Case,
    lab: &Lab,
    saving: bool,
    notify: &mut dyn FnMut(Progress) -> Decision,
) -> runner::Result<experiment::Outcome> {
    let mut progress = Progress {
        phase: "preview",
        done: 0,
        total: u64::from(case.ticks()) + 1,
    };
    let result = experiment::simulate_by(rules, case, lab, || {
        let decision = notify(progress);
        progress.done += 1;
        matches!(decision, Decision::Cancel)
    })
    .map_err(|e| match e {
        experiment::Error::Cancelled => cancelled(),
        experiment::Error::Failed(e) => Error::new(5, "EXPERIMENT_ERROR", "simulate", e),
    })?;
    // Honour cancellation until the commit boundary. Once writing starts,
    // always return the committed ID, even if the client has stopped polling.
    if saving {
        progress.phase = "save";
    }
    if matches!(notify(progress), Decision::Cancel) {
        return Err(cancelled());
    }
    Ok(result)
}

fn finish(
    case: Case,
    setup: Arc<Setup>,
    result: experiment::Outcome,
    run_id: Option<String>,
) -> Run {
    Run {
        case,
        run_id,
        samples: result.samples,
        refinement_limited: result.refinement_limited,
        experiment: Some(Arc::new(ExperimentTrace {
            setup,
            frames: result.frames,
            stats: result.stats,
            warnings: result.warnings.iter().map(ToString::to_string).collect(),
            timing: result.timing,
        })),
    }
}

fn lab_dir(root: &Path, id: &str) -> runner::Result<PathBuf> {
    if !(5..=64).contains(&id.len())
        || !id.starts_with("lab-")
        || !id
            .bytes()
            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'-')
    {
        return Err(invalid("expected a lab run ID, not a path".into()));
    }
    let dir = root.join(id);
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(Error::new(
            3,
            "NO_COMPLETE_RUN",
            "verify",
            "실험 기록 폴더가 없습니다.",
        ));
    }
    Ok(dir)
}

fn integrity(e: impl ToString) -> Error {
    Error::new(6, "INTEGRITY_ERROR", "verify", e)
}

/// Export the recorded signal bytes, never a newly calculated trajectory.
pub fn export_signals(root: &Path, id: &str, path: &Path) -> runner::Result<()> {
    if !id.starts_with("lab-") {
        return runner::export(root, id, path).map(|_| ());
    }
    let dir = lab_dir(root, id)?;
    session::load_run(&dir).map_err(integrity)?;
    // Validate the snapshot again so the bytes handed to write_new are
    // covered even if signals.csv changed since the streaming integrity pass.
    let manifest = runner::read_file(&dir.join("manifest.json"), 1024 * 1024).map_err(integrity)?;
    if runner::read_file(&dir.join("manifest.sha256"), 64).map_err(integrity)?
        != runner::digest(&manifest).as_bytes()
    {
        return Err(integrity("manifest checksum mismatch"));
    }
    #[derive(serde::Deserialize)]
    struct Hashes {
        signals_sha256: String,
    }
    let hashes: Hashes = serde_json::from_slice(&manifest).map_err(integrity)?;
    let data = runner::read_file(&dir.join("signals.csv"), 100 * 1024 * 1024).map_err(integrity)?;
    if runner::digest(&data) != hashes.signals_sha256 {
        return Err(integrity("signals.csv checksum mismatch"));
    }
    runner::write_new(path, &data)
}

pub(super) fn restore(
    root: &Path,
    id: &str,
    notify: &mut dyn FnMut(Progress) -> Decision,
) -> runner::Result<Run> {
    let progress = Progress {
        phase: "load",
        done: 0,
        total: 1,
    };
    if matches!(notify(progress), Decision::Cancel) {
        return Err(cancelled());
    }
    let dir = lab_dir(root, id)?;
    let (input, replay) = Session::load_for_replay(&dir).map_err(integrity)?;
    let mut result = calculate(Rules::Current, &input.case, &input.lab, false, notify)?;
    let mut check = replay.verify(&result);
    if check.is_err() && !input.lab.world.traffic.is_empty() {
        // The run may be older than a correction to the other vehicles.
        result = calculate(Rules::Early, &input.case, &input.lab, false, notify)?;
        check = replay.verify(&result);
    }
    check.map_err(integrity)?;
    let (case, setup) = unpack(input);
    Ok(finish(case, setup, result, Some(id.to_owned())))
}

/// The compact session serializer puts the case ID near the start. Avoid
/// parsing up to 80 MiB of saved traffic in the synchronous history panel.
/// Labels are only hints. The load path verifies all files independently.
pub(super) fn recent_title(dir: &Path, manifest: &[u8]) -> Option<String> {
    use std::io::Read;
    if runner::read_file(&dir.join("manifest.sha256"), 64).ok()?
        != runner::digest(manifest).as_bytes()
    {
        return None;
    }
    let mut prefix = Vec::with_capacity(512);
    std::fs::File::open(dir.join("session.json"))
        .ok()?
        .take(512)
        .read_to_end(&mut prefix)
        .ok()?;
    let text = String::from_utf8_lossy(&prefix);
    let title = text.split_once("\"case_id\":").and_then(|(_, v)| {
        serde_json::Deserializer::from_str(v)
            .into_iter::<String>()
            .next()?
            .ok()
    });
    Some(title.map_or_else(|| "실험".to_owned(), |s| format!("실험 {s}")))
}
