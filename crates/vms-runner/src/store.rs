//! Local synchronous store. A keyed run has an exclusive writer until completion.
//! Only a complete manifest, renamed last, marks a successful run.
use crate::simulate::{differences, simulate};
use crate::{
    APP_VERSION, Error, Import, MODEL, Plan, Result, describe_trace, digest, full, read_file,
    request, write_new,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SIGNALS_LIMIT: u64 = 96 * 1024 * 1024;
const MANIFEST_LIMIT: u64 = 24 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: String,
    status: String,
    run_id: String,
    case_id: String,
    app_version: String,
    model: String,
    plan_hash: String,
    backend: String,
    precision: String,
    target_os: String,
    target_arch: String,
    step_us: u64,
    ticks: u64,
    samples: u64,
    plan: Value,
    signals_sha256: String,
    summary: Value,
}
impl Manifest {
    fn response(&self, root: &Path, existing: bool) -> Value {
        json!({"schema_version":"1.0","kind":"run","status":"succeeded",
            "case_id":self.case_id,"run_id":self.run_id,"ticks":self.ticks,"samples":self.samples,
            "results":root.join(&self.run_id).join("manifest.json").to_string_lossy().replace('\\',"/"),
            "observation":self.plan["observation"],
            "plan_hash":self.plan_hash,"backend":self.backend,"precision":self.precision,"reused":existing,"summary":self.summary})
    }
}

/// Whether the store gives this name to a run. It is never a path.
pub fn is_run_id(id: &str) -> bool {
    request::is_name(id, 64) && (id.starts_with("run-") || id.starts_with("req-"))
}

fn path_for(root: &Path, id: &str) -> Result<PathBuf> {
    if !is_run_id(id) {
        return Err(Error::invalid("/run_id", "expected a run ID, not a path"));
    }
    Ok(root.join(id))
}

/// The case ID of a finished run of a full vehicle, for a list. Only loading
/// a run checks all of its files.
pub fn case_id(root: &Path, id: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Header {
        status: String,
        run_id: String,
        case_id: String,
        model: String,
    }
    let path = path_for(root, id).ok()?.join("manifest.json");
    let h: Header = serde_json::from_slice(&read_file(&path, MANIFEST_LIMIT).ok()?).ok()?;
    (h.status == "succeeded" && h.run_id == id && full::models::find(&h.model).is_some())
        .then_some(h.case_id)
}

struct Records {
    manifest: Manifest,
    signals: Vec<u8>,
    profile: Option<Vec<u8>>,
}

fn read_checked(root: &Path, id: &str) -> Result<Records> {
    let dir = path_for(root, id)?;
    let path = dir.join("manifest.json");
    if !path.try_exists().map_err(Error::io)? {
        return Err(Error::new(
            3,
            "NO_COMPLETE_RUN",
            "verify",
            "missing run or incomplete result",
        )
        .at(id));
    }
    let checked = |path: &Path, limit| read_file(path, limit).map_err(Error::integrity);
    let manifest = checked(&path, MANIFEST_LIMIT)?;
    // Detect accidental edits or truncated files. A local checksum is not an
    // authenticity guarantee against an author who rewrites all of the files.
    if checked(&dir.join("manifest.sha256"), 128)? != digest(&manifest).as_bytes() {
        return Err(Error::integrity("manifest checksum mismatch"));
    }
    let m: Manifest = serde_json::from_slice(&manifest).map_err(Error::integrity)?;
    if checked(&dir.join("plan.json"), MANIFEST_LIMIT)?
        != serde_json::to_vec_pretty(&m.plan).map_err(Error::integrity)?
    {
        return Err(Error::integrity("plan.json differs from manifest"));
    }
    if m.run_id != id
        || m.schema_version != "1.0"
        || m.status != "succeeded"
        || m.backend != "cpu"
        || m.precision != "f64"
        || !(1..=10000).contains(&m.step_us)
        || !(1..=200000).contains(&m.ticks)
        || m.samples != m.ticks + 1
        || m.plan["plan_hash"] != m.plan_hash
        || m.plan["model"] != m.model
        || m.plan["case_id"] != m.case_id
        || m.plan["ticks"] != m.ticks
        || m.plan["input"]["solver"]["step_us"] != m.step_us
    {
        return Err(Error::integrity(
            "invalid manifest identity, grid, backend or status",
        ));
    }
    let signals = checked(&dir.join("signals.csv"), SIGNALS_LIMIT)?;
    if digest(&signals) != m.signals_sha256 {
        return Err(Error::integrity("signals.csv does not match manifest"));
    }
    let profile = if let Some(info) = m.plan.get("profile") {
        use full::terrain::{TABLE_LIMIT, TABLE_NAME};
        let data = checked(&dir.join(TABLE_NAME), TABLE_LIMIT)?;
        if !full::models::find(&m.model).is_some_and(|model| model.extended())
            || info["artifact"] != TABLE_NAME
            || info["sha256"] != digest(&data)
        {
            return Err(Error::integrity(
                "invalid road profile identity or checksum",
            ));
        }
        Some(data)
    } else {
        None
    };
    Ok(Records {
        manifest: m,
        signals,
        profile,
    })
}

pub(super) struct RunSpec<'a> {
    pub model: &'static str,
    pub profile: Option<&'a [u8]>,
    pub case_id: &'a str,
    pub hash: &'a str,
    pub step_us: u64,
    pub ticks: u64,
    pub description: Value,
}

fn commit(
    dir: &Path,
    plan: RunSpec<'_>,
    id: &str,
    generate: impl FnOnce() -> Result<(Vec<u8>, Value)>,
) -> Result<Manifest> {
    write_new(
        &dir.join("plan.tmp"),
        &serde_json::to_vec_pretty(&plan.description).map_err(Error::io)?,
    )?;
    fs::rename(dir.join("plan.tmp"), dir.join("plan.json")).map_err(Error::io)?;
    if let Some(bytes) = plan.profile {
        write_new(&dir.join(full::terrain::TABLE_NAME), bytes)?;
    }
    let (signals, summary) = generate()?;
    if signals.len() as u64 > SIGNALS_LIMIT {
        return Err(Error::io("signals exceed store limit"));
    }
    let m = Manifest {
        schema_version: "1.0".into(),
        status: "succeeded".into(),
        run_id: id.into(),
        case_id: plan.case_id.into(),
        app_version: APP_VERSION.into(),
        model: plan.model.into(),
        plan_hash: plan.hash.to_owned(),
        backend: "cpu".into(),
        precision: "f64".into(),
        target_os: std::env::consts::OS.into(),
        target_arch: std::env::consts::ARCH.into(),
        step_us: plan.step_us,
        ticks: plan.ticks,
        samples: plan.ticks + 1,
        plan: plan.description,
        signals_sha256: digest(&signals),
        summary,
    };
    write_new(&dir.join("signals.csv"), &signals)?;
    let tmp = dir.join("manifest.tmp");
    let bytes = serde_json::to_vec_pretty(&m).map_err(Error::io)?;
    write_new(&tmp, &bytes)?;
    write_new(&dir.join("manifest.sha256"), digest(&bytes).as_bytes())?;
    fs::rename(tmp, dir.join("manifest.json")).map_err(Error::io)?;
    Ok(m)
}

pub fn run(
    root: &Path,
    plan: &Plan,
    expected_hash: Option<&str>,
    request_id: Option<&str>,
) -> Result<Value> {
    execute(
        root,
        RunSpec {
            model: MODEL,
            profile: None,
            case_id: plan.case_id(),
            hash: plan.hash(),
            step_us: plan.case.solver.step_us,
            ticks: plan.ticks(),
            description: plan.describe(),
        },
        expected_hash,
        request_id,
        || simulate(plan),
    )
}

pub(super) fn execute(
    root: &Path,
    plan: RunSpec<'_>,
    expected_hash: Option<&str>,
    request_id: Option<&str>,
    generate: impl FnOnce() -> Result<(Vec<u8>, Value)>,
) -> Result<Value> {
    if expected_hash.is_some_and(|h| h != plan.hash) {
        return Err(Error::new(
            3,
            "PLAN_CHANGED",
            "plan",
            "validated input differs from --plan-hash",
        ));
    }
    let id = if let Some(key) = request_id {
        if key.trim().is_empty() || key.len() > 128 || key.chars().any(char::is_control) {
            return Err(Error::invalid(
                "/request_id",
                "expected nonblank, printable key up to 128 bytes",
            ));
        }
        format!("req-{}", &digest(key.as_bytes())[..40])
    } else {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(Error::io)?
            .as_nanos();
        format!("run-{time:x}-{:x}", std::process::id())
    };
    fs::create_dir_all(root).map_err(Error::io)?;
    let dir = path_for(root, &id)?;
    if request_id.is_some() {
        fs::create_dir_all(&dir).map_err(Error::io)?;
    } else {
        fs::create_dir(&dir).map_err(Error::io)?;
    }
    // Lock lifetime also covers result publication. If a process dies, its OS
    // lock goes away, while the input and any partial artifacts stay intact.
    let owner = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("writer.lock"))
        .map_err(Error::io)?;
    let busy = match owner.try_lock() {
        Ok(()) => false,
        Err(fs::TryLockError::WouldBlock) => true,
        Err(fs::TryLockError::Error(e)) => return Err(Error::io(e)),
    };
    let conflict = || {
        Error::new(
            3,
            "REQUEST_CONFLICT",
            "register",
            "the request key belongs to another plan",
        )
        .at(&id)
    };
    if !busy && dir.join("manifest.json").try_exists().map_err(Error::io)? {
        let m = read_checked(root, &id)?.manifest;
        if m.plan_hash != plan.hash || m.model != plan.model {
            return Err(conflict());
        }
        return Ok(m.response(root, true));
    }
    let registered = dir.join("plan.json");
    let started = registered.try_exists().map_err(Error::io)?;
    if started {
        let prev: Value = serde_json::from_slice(&read_file(&registered, MANIFEST_LIMIT)?)
            .map_err(Error::integrity)?;
        if prev["plan_hash"] != plan.hash || prev["model"] != plan.model {
            return Err(conflict());
        }
    }
    if busy {
        let mut err = Error::new(
            3,
            "RUN_IN_PROGRESS",
            "register",
            "request is being processed; retry with the same key",
        )
        .at(id);
        err.retryable = true;
        return Err(err);
    }
    if dir.join("failure.json").try_exists().map_err(Error::io)? {
        return Err(Error::new(
            3,
            "PRIOR_FAILURE",
            "register",
            "inspect failure.json before using a new request key",
        )
        .at(id));
    }
    if started || dir.join("plan.tmp").try_exists().map_err(Error::io)? {
        return Err(Error::new(
            3,
            "RUN_INTERRUPTED",
            "register",
            "incomplete artifacts preserved; use a new request key for a fresh run",
        )
        .at(id));
    }
    match commit(&dir, plan, &id, generate) {
        Ok(m) => Ok(m.response(root, false)),
        Err(e) => {
            let failure = json!({"schema_version":"1.0","run_id":id,"status":"failed","error":e});
            let _ = write_new(&dir.join("failure.json"), failure.to_string().as_bytes());
            Err(e.at(id))
        }
    }
}

pub(super) struct FullData {
    pub refinement_limited: bool,
    pub plan: Value,
    pub signals: Vec<u8>,
    pub profile: Option<Vec<u8>>,
    pub version: String,
}
pub(super) fn full_data(root: &Path, id: &str) -> Result<FullData> {
    let Records {
        manifest: m,
        signals,
        profile,
    } = read_checked(root, id)?;
    if full::models::find(&m.model).is_none() {
        return Err(Error::new(
            2,
            "MODEL_MISMATCH",
            "load",
            "expected full-car-14",
        ));
    }
    Ok(FullData {
        refinement_limited: m.summary["integration"]["intervals_at_limit"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        plan: m.plan,
        signals,
        profile,
        version: m.app_version,
    })
}

pub fn result(root: &Path, id: &str) -> Result<Value> {
    let m = read_checked(root, id)?.manifest;
    Ok(
        json!({"schema_version":"1.0","kind":"result","run_id":id,"status":"succeeded",
        "case_id":m.case_id,"samples":m.samples,"step_us":m.step_us,"summary":m.summary,"observation":m.plan["observation"],
        "model":m.model,"backend":m.backend,"precision":m.precision,"signals_sha256":m.signals_sha256,"plan_hash":m.plan_hash}),
    )
}

pub fn export(root: &Path, id: &str, out: &Path) -> Result<Value> {
    let Records {
        manifest: m,
        signals,
        ..
    } = read_checked(root, id)?;
    write_new(out, &signals)?;
    Ok(
        json!({"schema_version":"1.0","kind":"export","run_id":id,"status":"exported","path":out.to_string_lossy(),
        "signals_sha256":m.signals_sha256,"samples":m.samples,"observation":m.plan["observation"]}),
    )
}

pub fn compare(root: &Path, id: &str, reference: &Import) -> Result<Value> {
    let Records {
        manifest: m,
        signals,
        ..
    } = read_checked(root, id)?;
    if m.model != MODEL {
        return Err(Error::new(
            2,
            "MODEL_MISMATCH",
            "compare",
            "reference mapping supports quarter-car-2 only",
        ));
    }
    let t = reference.trace()?;
    if m.step_us != t.step_us || m.samples != t.samples.len() as u64 {
        return Err(Error::new(
            2,
            "TIME_GRID_MISMATCH",
            "compare",
            "sample count and step must match exactly",
        ));
    }
    if t.force_observation
        .as_ref()
        .is_some_and(|when| m.plan["observation"] != *when)
    {
        return Err(Error::new(
            2,
            "OBSERVATION_MISMATCH",
            "compare",
            "tire force was observed at a different input update phase",
        ));
    }
    let diff = differences(&signals, &t)?;
    Ok(
        json!({"schema_version":"1.0","kind":"compare","run_id":id,"status":"compared",
        "source":describe_trace(reference,&t),"signals_sha256":m.signals_sha256,
        "observation":m.plan["observation"],"alignment":"same_grid_no_shift","road_tolerance_m":1e-8,"difference":diff,
        "accuracy_verdict":"not_assessed"}),
    )
}
