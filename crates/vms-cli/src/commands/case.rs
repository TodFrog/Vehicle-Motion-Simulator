//! One case: checked, planned or run.
use crate::{io, reply};
use clap::Args;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vms_runner::{self as vms, Error, Import, Result, full};

/// Check a case and any supplied source files, without running it.
#[derive(Args)]
pub(crate) struct Validate {
    #[command(flatten)]
    case: Case,
}

/// Resolve a plan with content hashes, without reserving resources.
#[derive(Args)]
pub(crate) struct Plan {
    #[command(flatten)]
    case: Case,
}

/// Run one complete CPU f64 experiment.
#[derive(Args)]
pub(crate) struct Run {
    #[command(flatten)]
    case: Case,
    #[arg(long)]
    plan_hash: Option<String>,
    #[arg(long)]
    request_id: Option<String>,
}

/// A case of any model, with the table that a sampled road needs.
#[derive(Args)]
pub(super) struct Case {
    /// JSON case file, or - for one JSON document on stdin.
    input: PathBuf,
    /// Measured or exported table for a sampled road.
    #[arg(long, requires = "map")]
    source: Option<PathBuf>,
    /// User-authored mapping with units, reference points and signs.
    #[arg(long, requires = "source")]
    map: Option<PathBuf>,
}
pub(super) enum Resolved {
    Quarter(Box<vms::Plan>),
    Full(Box<full::Case>),
}
impl Resolved {
    fn describe(&self) -> Value {
        match self {
            Self::Quarter(p) => p.describe(),
            Self::Full(c) => c.describe(),
        }
    }
    pub(super) fn quarter(self) -> Result<Box<vms::Plan>> {
        match self {
            Self::Quarter(p) => Ok(p),
            Self::Full(_) => Err(Error::new(
                2,
                "UNSUPPORTED_MODEL",
                "export-road",
                "use the quarter-car two-sided road contract for this exporter",
            )),
        }
    }
}
impl Case {
    pub(super) fn resolve(self) -> Result<Resolved> {
        let bytes = io::case(&self.input)?;
        if vms::is_full(&bytes)? {
            if self.source.is_some() || self.map.is_some() {
                return Err(reply::invalid(
                    "use vms road import to embed distance-based full-car data in a case before simulation",
                ));
            }
            return full::parse(&bytes).map(Box::new).map(Resolved::Full);
        }
        let data = self
            .source
            .zip(self.map)
            .map(|(s, m)| Import::load(&s, &m))
            .transpose()?;
        vms::plan(&bytes, data.as_ref())
            .map(Box::new)
            .map(Resolved::Quarter)
    }
}

impl Validate {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        let plan = self.case.resolve()?.describe();
        Ok(reply::body(
            "validate",
            json!({"status":"valid","case_id":plan["case_id"]}),
        ))
    }
}

impl Plan {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        Ok(self.case.resolve()?.describe())
    }
}

impl Run {
    pub(super) fn run(self, runs: &Path) -> Result<Value> {
        let (hash, request) = (self.plan_hash.as_deref(), self.request_id.as_deref());
        match self.case.resolve()? {
            Resolved::Quarter(plan) => vms::run(runs, &plan, hash, request),
            Resolved::Full(case) => full::run(runs, &case, hash, request),
        }
    }
}
