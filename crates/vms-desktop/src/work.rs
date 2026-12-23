//! The render loop only exchanges immutable work items and completed results.
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use vms_compute::{Backend, Budget, Decision, Options, Progress, Report};
use vms_runner::{
    self as runner,
    batch::{self, Axis, Grid},
    full::{self, Case, Sample},
};

pub mod dialogs;
mod lab;
pub use lab::{ExperimentTrace, Setup, export_signals, read_input, save_input};
#[cfg(test)]
mod tests;

// Kept as a strict single-case API for callers that cannot accept a lab.
#[cfg_attr(not(test), allow(dead_code))]
pub fn read_case(path: &Path) -> runner::Result<Case> {
    full::parse(&runner::read_file(path, full::CASE_LIMIT)?)
}

pub fn save_case(case: &Case, path: &Path) -> runner::Result<()> {
    case.validate()?;
    let json = case.to_json();
    let mut bytes = serde_json::to_vec_pretty(&json).expect("finite case");
    if bytes.len() as u64 > full::CASE_LIMIT {
        bytes = json.to_string().into_bytes();
    }
    // A large table may expand during serialization. Never save an unreadable file.
    full::parse(&bytes)?;
    runner::write_new(path, &bytes)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepConfig {
    pub speed: [f64; 2],
    pub damping: [f64; 2],
    pub scale: [f64; 2],
    pub samples: [u32; 2],
    pub options: Options,
}

impl Default for SweepConfig {
    fn default() -> Self {
        Self {
            speed: [20., 60.],
            damping: [1200., 3000.],
            scale: [0.7, 1.3],
            samples: [8, 8],
            options: Options::default(),
        }
    }
}
impl SweepConfig {
    pub fn specs(&self, case: &Case) -> [String; 2] {
        let (axis, range) = if case.params.suspension.is_some() {
            (batch::DAMPING_SCALE, self.scale)
        } else {
            ("/vehicle/damper_n_s_per_m", self.damping)
        };
        [
            format!(
                "/speed_kmh={}:{}:{}",
                self.speed[0], self.speed[1], self.samples[0]
            ),
            format!("{axis}={}:{}:{}", range[0], range[1], self.samples[1]),
        ]
    }
    pub fn cli(&self, case: &Case) -> String {
        let [a, b] = self.specs(case);
        let bkend = match self.options.backend {
            Backend::Cpu => "cpu",
            Backend::Gpu => "gpu",
            Backend::Auto => "auto",
        };
        let budget = match self.options.budget {
            Budget::Background => "background",
            Budget::Balanced => "balanced",
            Budget::Throughput => "throughput",
        };
        format!(
            "sweep - --axis {a} --axis {b} --max-cases 65536 --backend {bkend} --budget {budget} --top 10"
        )
    }
}

#[derive(Clone)]
pub struct Run {
    pub experiment: Option<Arc<ExperimentTrace>>,
    pub case: Case,
    pub samples: Vec<Sample>,
    pub run_id: Option<String>,
    pub refinement_limited: bool,
}
impl Run {
    pub fn preview(case: Case) -> runner::Result<Self> {
        let (samples, refinement_limited) = full::preview_with_warning(&case)?;
        Ok(Self {
            experiment: None,
            case,
            samples,
            run_id: None,
            refinement_limited,
        })
    }
    pub fn initial_pose(case: Case, setup: &Setup) -> runner::Result<Self> {
        case.validate()?;
        if setup.active() {
            setup
                .lab
                .validate(&case)
                .map_err(|e| runner::Error::new(2, "INVALID_INPUT", "validate", e))?;
        }
        let state = vms_vehicle::initial(&case.params, &case.input);
        let obs =
            vms_vehicle::observe_with(&case.params, &case.input, 0., &state, case.environment());
        Ok(Self {
            case,
            samples: vec![Sample {
                time_s: 0.,
                state,
                obs,
            }],
            run_id: None,
            experiment: None,
            refinement_limited: false,
        })
    }
    pub fn load(root: &Path, id: &str) -> runner::Result<Self> {
        if id.starts_with("lab-") {
            return lab::restore(root, id, &mut |_| Decision::Proceed);
        }
        let (case, samples, refinement_limited) = full::load_trace_with_warning(root, id)?;
        Ok(Self {
            experiment: None,
            case,
            samples,
            run_id: Some(id.to_owned()),
            refinement_limited,
        })
    }
}
pub struct Search {
    pub case_input: Case,
    pub config: SweepConfig,
    pub grid: Grid,
    pub report: Report,
    pub order: Vec<usize>,
}
impl Search {
    pub fn case(&self, i: usize) -> runner::Result<Case> {
        let json = self.grid.input_at(i)?;
        full::parse(json.to_string().as_bytes())
    }
}
pub enum Request {
    Preview,
    Persist,
    Load(String),
    Sweep(SweepConfig),
}
pub enum Output {
    Simulation(Box<Run>),
    Search(Box<Search>),
}

pub struct Job {
    rx: mpsc::Receiver<Result<Output, String>>,
    cancel: Arc<AtomicBool>,
    pub pressure: Arc<AtomicBool>,
    pub progress: Arc<Mutex<Progress>>,
    pub batch: bool,
    pub preview: bool,
    input: (Case, Arc<Setup>),
}

impl Job {
    pub fn start(
        ctx: &egui::Context,
        root: &Path,
        case: Case,
        setup: Arc<Setup>,
        job: Request,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let pressure = Arc::new(AtomicBool::new(false));
        let batch = matches!(job, Request::Sweep(_));
        if batch && setup.active() {
            return Err("실험 설정을 사용 중에는 여러 조건을 비교할 수 없습니다. 단일 시험을 실행하거나 실험 설정을 초기화하세요.".into());
        }
        let phase = match &job {
            Request::Preview => "preview",
            Request::Persist => "save",
            Request::Load(_) => "load",
            Request::Sweep(_) => "grid",
        };
        let progress = Arc::new(Mutex::new(Progress {
            phase,
            done: 0,
            total: 1,
        }));
        let task = Self {
            rx,
            cancel: cancel.clone(),
            pressure: pressure.clone(),
            progress: progress.clone(),
            batch,
            preview: matches!(job, Request::Preview),
            input: (case.clone(), Arc::clone(&setup)),
        };
        let root = root.to_owned();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("vms-experiment".into())
            .spawn(move || {
                let result = run(root, case, setup, job, &mut |p| {
                    if let Ok(mut guard) = progress.lock() {
                        *guard = p;
                    }
                    if cancel.load(Ordering::Relaxed) {
                        Decision::Cancel
                    } else if pressure.load(Ordering::Relaxed) {
                        Decision::Yield
                    } else {
                        Decision::Proceed
                    }
                });
                let _ = tx.send(result.map_err(|e| e.to_string()));
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        Ok(task)
    }
    pub fn poll(&self) -> Option<Result<Output, String>> {
        match self.rx.try_recv() {
            Ok(data) => Some(data),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("작업 스레드와 연결이 끊겼습니다.".into()))
            }
        }
    }
    /// The input is still the one that was given to this job.
    pub fn answers(&self, case: &Case, setup: &Arc<Setup>) -> bool {
        let (old, before) = &self.input;
        old == case && (Arc::ptr_eq(before, setup) || before == setup)
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
#[cfg(test)]
impl Job {
    /// A job for this input that ends when the test sends its result.
    pub fn held(
        preview: bool,
        case: &Case,
        setup: &Arc<Setup>,
    ) -> (Self, mpsc::Sender<Result<Output, String>>) {
        let (tx, rx) = mpsc::channel();
        let progress = Progress {
            phase: "save",
            done: 0,
            total: 1,
        };
        let job = Self {
            rx,
            cancel: Arc::default(),
            pressure: Arc::default(),
            progress: Arc::new(Mutex::new(progress)),
            batch: false,
            preview,
            input: (case.clone(), Arc::clone(setup)),
        };
        (job, tx)
    }
    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}
fn run(
    root: PathBuf,
    case: Case,
    setup: Arc<Setup>,
    job: Request,
    notify: &mut dyn FnMut(Progress) -> Decision,
) -> runner::Result<Output> {
    let result = match job {
        Request::Preview if setup.is_session() => lab::simulate(case, setup, None, notify)?,
        Request::Persist if setup.is_session() => lab::simulate(case, setup, Some(&root), notify)?,
        Request::Preview => Run::preview(case)?,
        Request::Persist => {
            let (receipt, samples) = full::run_with_trace(&root, &case)?;
            let run_id = receipt["run_id"].as_str().map(str::to_owned);
            Run {
                experiment: None,
                case,
                samples,
                run_id,
                refinement_limited: receipt["summary"]["integration"]["intervals_at_limit"]
                    .as_u64()
                    .unwrap_or(0)
                    > 0,
            }
        }
        Request::Load(id) if id.starts_with("lab-") => lab::restore(&root, &id, notify)?,
        Request::Load(id) => Run::load(&root, &id)?,
        Request::Sweep(spec) => {
            let axes = spec
                .specs(&case)
                .iter()
                .map(|s| Axis::parse(s))
                .collect::<runner::Result<Vec<_>>>()?;
            let grid = Grid::build_with_progress(
                case.to_json().to_string().as_bytes(),
                axes,
                65_536,
                notify,
            )?;
            let report =
                vms_compute::execute(&grid.batch, spec.options, notify).map_err(batch::failure)?;
            let mut order = (0..grid.batch.count()).collect::<Vec<_>>();
            order.sort_by(|&i, &j| {
                report.results[i]
                    .peak_az_mps2
                    .total_cmp(&report.results[j].peak_az_mps2)
            });
            return Ok(Output::Search(Box::new(Search {
                case_input: case,
                config: spec,
                grid,
                report,
                order,
            })));
        }
    };
    Ok(Output::Simulation(Box::new(result)))
}

/// Discover names only. The runner checks the manifest, plan and entire CSV on load.
pub fn recent(root: &Path) -> Vec<(String, String)> {
    let Ok(dirs) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut candidates: Vec<_> = dirs
        .flatten()
        .filter_map(|d| {
            if !d.file_type().ok()?.is_dir() {
                return None;
            }
            let id = d.file_name().into_string().ok()?;
            if !id.starts_with("run-") && !id.starts_with("req-") && !id.starts_with("lab-") {
                return None;
            }
            let path = d.path().join("manifest.json");
            Some((path.metadata().ok()?.modified().ok()?, id, path))
        })
        .collect();
    candidates.sort_unstable_by_key(|x| std::cmp::Reverse(x.0));
    candidates
        .into_iter()
        .take(100)
        .filter_map(|(_, id, path)| {
            #[derive(serde::Deserialize)]
            struct Header {
                model: String,
                status: String,
                run_id: String,
                case_id: Option<String>,
                kind: Option<String>,
            }
            let bytes = runner::read_file(
                &path,
                if id.starts_with("lab-") {
                    1024 * 1024
                } else {
                    24 * 1024 * 1024
                },
            )
            .ok()?;
            let doc: Header = serde_json::from_slice(&bytes).ok()?;
            if !matches!(
                doc.model.as_str(),
                full::MODEL | full::EXTENDED | full::DRIVING | full::AERO | full::REFERENCE
            ) || doc.status != "succeeded"
                || doc.run_id != id
            {
                return None;
            }
            let title = if id.starts_with("lab-") {
                if doc.kind.as_deref() != Some("vms-lab-run") {
                    return None;
                }
                lab::recent_title(path.parent()?, &bytes)?
            } else {
                doc.case_id?
            };
            Some((id, title))
        })
        .take(12)
        .collect()
}
