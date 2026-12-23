//! Grids of independent cases, for a result or for a benchmark.
use crate::{io, reply};
use clap::Args;
use serde_json::{Value, json};
use std::io::{Write, stderr};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vms_compute::{Backend, Budget, Decision, Options, Progress};
use vms_runner::{self as vms, Error, Result, batch};

#[derive(Args)]
struct Work {
    /// JSON case file or standard input (-).
    input: PathBuf,
    /// Numeric input path and comma list or inclusive start:end:count.
    /// Repeat for a Cartesian product. The final axis changes fastest.
    #[arg(long, required = true)]
    axis: Vec<String>,
    /// Fail before execution when the grid exceeds this limit.
    #[arg(long, default_value_t = 4096)]
    max_cases: usize,
    /// Optional complete response file. Refuses to overwrite any file.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Emit progress JSON lines on stderr, leaving stdout machine-readable.
    #[arg(long)]
    progress: bool,
}

impl Work {
    fn grid(&self) -> Result<batch::Grid> {
        let bytes = io::case(&self.input)?;
        let axes = self
            .axis
            .iter()
            .map(|s| batch::Axis::parse(s))
            .collect::<Result<Vec<_>>>()?;
        if let Some(path) = self.out.as_ref()
            && path
                .try_exists()
                .map_err(|e| Error::new(6, "IO_ERROR", "storage", e))?
        {
            return Err(Error::new(
                3,
                "ALREADY_EXISTS",
                "storage",
                "refusing to overwrite output",
            ));
        }
        batch::Grid::build(&bytes, axes, self.max_cases)
    }
    fn callback(&self) -> impl FnMut(Progress) -> Decision + '_ {
        let mut last = Instant::now();
        let mut last_phase = "";
        move |p| {
            if self.progress
                && (p.phase != last_phase
                    || p.done == p.total
                    || last.elapsed() >= Duration::from_millis(200))
            {
                let _ = writeln!(
                    stderr().lock(),
                    "{}",
                    json!({"kind":"progress","phase":p.phase,"done":p.done,"total":p.total})
                );
                last_phase = p.phase;
                last = Instant::now();
            }
            Decision::Proceed
        }
    }
    /// Call this right before the runs start.
    fn check_out(&self) -> Result<()> {
        self.out.as_deref().map_or(Ok(()), vms::check_new)
    }
    fn save(&self, body: &Value) -> Result<()> {
        if let Some(p) = &self.out {
            let bytes = serde_json::to_vec_pretty(body)
                .map_err(|e| Error::new(6, "IO_ERROR", "storage", e))?;
            vms::write_new(p, &bytes)?;
        }
        Ok(())
    }
}
fn budget(name: &str) -> Budget {
    match name {
        "background" => Budget::Background,
        "throughput" => Budget::Throughput,
        _ => Budget::Balanced,
    }
}

/// Run an ordered grid of independent cases on CPU or GPU.
#[derive(Args)]
pub(crate) struct Sweep {
    #[command(flatten)]
    work: Work,
    /// Explicit GPU returns a hardware error if unavailable. Auto can choose CPU.
    #[arg(long,default_value="auto",value_parser=["cpu","gpu","auto"])]
    backend: String,
    #[arg(long,default_value="balanced",value_parser=["background","balanced","throughput"])]
    budget: String,
    /// Limit stdout to the lowest peak vertical acceleration cases. --out retains the grid.
    #[arg(long)]
    top: Option<usize>,
    /// Expand and validate the grid, but do not reserve a device or run a test.
    #[arg(long,conflicts_with_all=["top","grid_hash"])]
    dry_run: bool,
    /// Require the input grid fingerprint from --dry-run.
    #[arg(long)]
    grid_hash: Option<String>,
}
impl Sweep {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let grid = self.work.grid()?;
        if self.top == Some(0) {
            return Err(reply::invalid("--top must be positive"));
        }
        let requested = Options {
            backend: match self.backend.as_str() {
                "gpu" => Backend::Gpu,
                "cpu" => Backend::Cpu,
                _ => Backend::Auto,
            },
            budget: budget(&self.budget),
        };
        if self.dry_run {
            vms_compute::preflight(&grid.batch, requested.backend).map_err(batch::failure)?;
            let mut v = grid.describe();
            v["kind"] = json!("sweep_plan");
            v["requested"] = json!(requested);
            v["status"] = json!("planned");
            self.work.save(&v)?;
            return Ok(v);
        }
        if self.grid_hash.is_some_and(|s| s != grid.grid_hash) {
            return Err(Error::new(
                3,
                "PLAN_CHANGED",
                "plan",
                "expanded input grid differs from --grid-hash",
            ));
        }
        self.work.check_out()?;
        let report = vms_compute::execute(&grid.batch, requested, &mut self.work.callback())
            .map_err(batch::failure)?;
        if self.work.out.is_some() && self.top.is_some() {
            self.work.save(&grid.response(&report, None)?)?;
        }
        let body = grid.response(&report, self.top)?;
        if self.top.is_none() {
            self.work.save(&body)?;
        }
        Ok(body)
    }
}

/// Compare end-to-end timings and errors on the same grid.
#[derive(Args)]
pub(crate) struct Benchmark {
    #[command(flatten)]
    work: Work,
    /// Timed repeats per backend after the separately timed cold pass.
    #[arg(long,default_value_t=3,value_parser=clap::value_parser!(u32).range(1..=15))]
    repeat: u32,
    #[arg(long,default_value="throughput",value_parser=["background","balanced","throughput"])]
    budget: String,
}
impl Benchmark {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let grid = self.work.grid()?;
        self.work.check_out()?;
        let b = vms_compute::benchmark(
            &grid.batch,
            self.repeat,
            budget(&self.budget),
            &mut self.work.callback(),
        )
        .map_err(batch::failure)?;
        let mut body = grid.describe();
        body["kind"] = json!("benchmark");
        body["status"] = json!("completed");
        body["comparison"] = json!(b);
        self.work.save(&body)?;
        Ok(body)
    }
}
