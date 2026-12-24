//! Runs of a full car, stored in the runs folder.
use super::{Case, Sample, trace};
use crate::{Result, store};
use serde_json::Value;
use std::path::Path;

fn execute(
    root: &Path,
    case: &Case,
    expected_hash: Option<&str>,
    request_id: Option<&str>,
    trace: &mut Vec<Sample>,
) -> Result<Value> {
    case.validate()?;
    let description = case.describe();
    let hash = description["plan_hash"]
        .as_str()
        .expect("a hash")
        .to_owned();
    store::execute(
        root,
        store::RunSpec {
            model: case.model(),
            profile: case.terrain.as_ref().map(|t| t.bytes.as_slice()),
            case_id: &case.case_id,
            hash: &hash,
            step_us: case.step_us.into(),
            ticks: case.ticks().into(),
            description,
        },
        expected_hash,
        request_id,
        || {
            let (samples, counters) = trace::simulate(case)?;
            *trace = samples;
            trace::encode(case, trace, counters)
        },
    )
}

pub fn run(
    root: &Path,
    case: &Case,
    expected_hash: Option<&str>,
    request_id: Option<&str>,
) -> Result<Value> {
    execute(root, case, expected_hash, request_id, &mut Vec::new())
}

pub fn run_with_trace(root: &Path, case: &Case) -> Result<(Value, Vec<Sample>)> {
    let mut samples = Vec::new();
    let receipt = execute(root, case, None, None, &mut samples)?;
    Ok((receipt, samples))
}
