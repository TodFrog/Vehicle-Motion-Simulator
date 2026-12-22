//! Single full vehicle runs resolve to the reference CPU/f64 solver.
use crate::{APP_VERSION, Error, INPUT_LIMIT, Result, digest, store};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use vms_vehicle::{Controls, Input, Params, Road};

mod trace;
pub use trace::{Sample, columns, load_trace, preview};

pub const MODEL: &str = "full-car-14@1.0.0";
pub const SCHEMA: &str = include_str!("../../../examples/full/request.schema.json");
const PRESET: &str = "sedan-demo@1.0.0";
const MAX_TICKS: u32 = 40_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub case_id: String,
    pub params: Params,
    pub input: Input,
    pub step_us: u32,
    pub duration_us: u32,
    pub seed: u64,
    pub method: String,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            case_id: "ride-01".into(),
            params: Params::default(),
            input: Input {
                speed_kmh: 30.,
                road: Road {
                    track: vms_vehicle::Track::Both,
                    front_distance_m: 5.,
                    height_m: 0.05,
                    length_m: 1.,
                },
                controls: Controls::default(),
            },
            step_us: 1000,
            duration_us: 2_400_000,
            seed: 42,
            method: "ros2w".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema_version: String,
    case_id: String,
    model: Model,
    vehicle: Vehicle,
    speed_kmh: f64,
    road: Profile,
    #[serde(default)]
    controls: Controls,
    solver: Solver,
    compute: Compute,
    seed: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    id: String,
    version: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Vehicle {
    preset: String,
    #[serde(flatten)]
    params: Params,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    kind: String,
    #[serde(flatten)]
    road: Road,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Solver {
    method: String,
    step_us: u32,
    duration_us: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Compute {
    backend: String,
    precision: String,
}

pub fn parse(bytes: &[u8]) -> Result<Case> {
    if bytes.len() as u64 > INPUT_LIMIT {
        return Err(Error::invalid("/", "case too large"));
    }
    let mut de =
        serde_json::Deserializer::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes));
    let r: Request = serde_path_to_error::deserialize(&mut de).map_err(|e| {
        let parent = e.path().to_string();
        Error::new(2, "INVALID_INPUT", "validate", e.inner())
            .at(format!("/{}", parent.trim_matches('.').replace('.', "/")))
    })?;
    de.end()
        .map_err(|e| Error::new(2, "INVALID_INPUT", "validate", e))?;
    if r.schema_version != "1.0" {
        return Err(Error::invalid("/schema_version", "expected 1.0"));
    }
    if r.model.id != "full-car-14" || r.model.version != "1.0.0" {
        return Err(Error::new(
            2,
            "UNSUPPORTED_MODEL",
            "validate",
            format!("supported: {MODEL}"),
        )
        .at("/model"));
    }
    if r.vehicle.preset != PRESET {
        return Err(Error::invalid("/vehicle/preset", PRESET));
    }
    if r.road.kind != "raised_cosine" {
        return Err(Error::invalid("/road/kind", "expected raised_cosine"));
    }
    match (r.compute.backend.as_str(), r.compute.precision.as_str()) {
        ("cpu", "f64") | ("auto", "auto") => {}
        ("gpu", "f32") => {
            return Err(Error::new(
                4,
                "BACKEND_UNAVAILABLE",
                "plan",
                "single runs require CPU/f64; use vms sweep --backend gpu for GPU batches",
            )
            .at("/compute"));
        }
        _ => return Err(Error::invalid("/compute", "expected cpu/f64 or auto/auto")),
    }
    let case = Case {
        case_id: r.case_id,
        params: r.vehicle.params,
        input: Input {
            speed_kmh: r.speed_kmh,
            road: r.road.road,
            controls: r.controls,
        },
        step_us: r.solver.step_us,
        duration_us: r.solver.duration_us,
        seed: r.seed,
        method: r.solver.method,
    };
    case.validate()?;
    Ok(case)
}

impl Case {
    pub fn validate(&self) -> Result<()> {
        if !self
            .case_id
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
            || self.case_id.len() > 48
            || !self
                .case_id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(Error::invalid("/case_id", "use [a-z][a-z0-9-]{0,47}"));
        }
        if !matches!(self.method.as_str(), "ros2w" | "rk4") {
            return Err(Error::invalid("/solver/method", "expected ros2w or rk4"));
        }
        if !(1..=1_000).contains(&self.step_us) {
            return Err(Error::invalid(
                "/solver/step_us",
                "expected 1..1000 us within model bounds",
            ));
        }
        if !self.duration_us.is_multiple_of(self.step_us)
            || !(1..=MAX_TICKS).contains(&self.ticks())
        {
            return Err(Error::invalid(
                "/solver/duration_us",
                "expected 1..40000 integer steps",
            ));
        }
        let check = if self.method == "rk4" {
            vms_vehicle::validate_rk4
        } else {
            vms_vehicle::validate
        };
        check(&self.params, &self.input, self.step_us).map_err(|e| {
            let key = e.split_whitespace().next().unwrap_or("");
            let input = self.to_json();
            let path = ["/vehicle", "/road", "/controls", "/solver", ""]
                .into_iter()
                .map(|parent| format!("{parent}/{key}"))
                .find(|path| input.pointer(path).is_some())
                .unwrap_or_else(|| "/".into());
            Error::invalid(&path, &e)
        })
    }
    pub fn substeps(&self) -> u32 {
        if self.method == "rk4" {
            vms_vehicle::rk4_substeps(self.step_us)
        } else {
            1
        }
    }
    pub fn ticks(&self) -> u32 {
        self.duration_us.checked_div(self.step_us).unwrap_or(0)
    }
    /// Expanded canonical input, including preset defaults and resolved compute.
    pub fn to_json(&self) -> Value {
        let mut vehicle = json!(self.params);
        vehicle["preset"] = json!(PRESET);
        let mut road = json!(self.input.road);
        road["kind"] = json!("raised_cosine");
        json!({
            "schema_version":"1.0","case_id":self.case_id,
            "model":{"id":"full-car-14","version":"1.0.0"},
            "vehicle":vehicle,"speed_kmh":self.input.speed_kmh,"road":road,"controls":self.input.controls,
            "solver":{"method":self.method,"step_us":self.step_us,"duration_us":self.duration_us},
            "compute":{"backend":"cpu","precision":"f64"},"seed":self.seed,
        })
    }
    pub fn hash(&self) -> String {
        digest(
            json!({"app_version":APP_VERSION,"model":MODEL,"input":self.to_json()})
                .to_string()
                .as_bytes(),
        )
    }
    pub fn describe(&self) -> Value {
        json!({"schema_version":"1.0","kind":"plan","status":"planned","case_id":self.case_id,
            "observation":"at_grid_time","model":MODEL,"plan_hash":self.hash(),"input":self.to_json(),"source":null,
            "method":self.method,"substeps":self.substeps(),"ticks":self.ticks(),"samples":u64::from(self.ticks())+1,
            "backend":"cpu","precision":"f64","reason":"single_run_cpu_reference"})
    }
}

fn execute(
    root: &Path,
    case: &Case,
    expected_hash: Option<&str>,
    request_id: Option<&str>,
    trace: &mut Vec<Sample>,
) -> Result<Value> {
    case.validate()?;
    store::execute(
        root,
        store::RunSpec {
            model: MODEL,
            case_id: &case.case_id,
            hash: &case.hash(),
            step_us: case.step_us.into(),
            ticks: case.ticks().into(),
            description: case.describe(),
        },
        expected_hash,
        request_id,
        || {
            *trace = preview(case)?;
            trace::encode(trace)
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
