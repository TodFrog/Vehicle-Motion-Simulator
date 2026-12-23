//! Single full vehicle runs resolve to the reference CPU/f64 solver.
use crate::{APP_VERSION, Error, Result, digest, request, store};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use vms_vehicle::profile::{Profile, ProfileSpec};
use vms_vehicle::{Controls, Input, Method, Params, Road, Stepper};

pub mod scenarios;
pub mod terrain;
pub mod tire_test;
mod trace;
use terrain::Terrain;
pub use trace::{
    Sample, columns, extended_columns, load_trace, load_trace_with_warning, preview,
    preview_with_warning,
};

pub const MODEL: &str = "full-car-14@1.0.0";
pub const EXTENDED: &str = "full-car-14@1.1.0";
pub const DRIVING: &str = "full-car-14@1.2.0";
pub const AERO: &str = "full-car-14@1.3.0";
pub const REFERENCE: &str = "full-car-14@1.4.0";
pub const REFERENCE_SCHEMA: &str = include_str!("../../../examples/full/reference.schema.json");
pub const AERO_SCHEMA: &str = include_str!("../../../examples/full/aero.schema.json");
pub const DRIVING_SCHEMA: &str = include_str!("../../../examples/full/driving.schema.json");
const GARAGE: &str = "garage@1.0.0";
/// Up to 65,536 pairs of SI heights, including round-trip decimals.
pub const CASE_LIMIT: u64 = 8 * 1024 * 1024;
pub const SCHEMA: &str = include_str!("../../../examples/full/request.schema.json");
pub const EXTENDED_SCHEMA: &str = include_str!("../../../examples/full/advanced.schema.json");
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
    /// The spec and table are immutable. A sweep shares the resolved table.
    pub terrain: Option<Arc<Terrain>>,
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
            terrain: None,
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
    road: RoadRequest,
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
struct Bump {
    kind: String,
    #[serde(flatten)]
    road: Road,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum RoadRequest {
    Bump(Bump),
    Profile(ProfileSpec),
}
/// `RoadRequest` can only say that no kind of road matched. Read the road again
/// as the kind that it claims to be, for an error that names the mistake.
fn road_error(bytes: &[u8]) -> Option<Error> {
    #[derive(Deserialize)]
    struct Fields<T> {
        road: T,
    }
    #[derive(Deserialize)]
    #[serde(expecting = "a road with a kind")]
    struct Kind {
        kind: String,
    }
    let road: Kind = match request::decode(bytes) {
        Ok(Fields { road }) => road,
        Err(e) => return Some(e),
    };
    match road.kind.as_str() {
        "raised_cosine" => request::decode::<Fields<Bump>>(bytes).err(),
        "synthetic" | "samples" | "table" => request::decode::<Fields<ProfileSpec>>(bytes).err(),
        _ => Some(Error::invalid(
            "/road/kind",
            "expected raised_cosine, synthetic, samples or table",
        )),
    }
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
    parse_inner(bytes, None)
}

// Params and its axle models accept sparse overrides for the original sedan.
// Check presence against their expanded representation for garage requests,
// including any enabled axle model. No catalog lookup can undo a user's edits.
fn require_expanded(input: &Value, expanded: &Value, path: &str) -> Result<()> {
    match expanded {
        Value::Object(fields) => {
            for (key, child) in fields {
                let next = format!("{path}/{key}");
                let value = input.get(key).ok_or_else(|| {
                    Error::invalid(&next, "garage requires expanded vehicle parameters")
                })?;
                require_expanded(value, child, &next)?;
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                require_expanded(&input[i], child, &format!("{path}/{i}"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn parse_inner(bytes: &[u8], saved: Option<&[u8]>) -> Result<Case> {
    if bytes.len() as u64 > CASE_LIMIT {
        return Err(Error::invalid("/", "case too large"));
    }
    let r: Request = request::decode(bytes).map_err(|e| {
        let road = e.path.as_deref() == Some("/road");
        road.then(|| road_error(bytes)).flatten().unwrap_or(e)
    })?;
    if r.schema_version != "1.0" {
        return Err(Error::invalid("/schema_version", "expected 1.0"));
    }
    if r.model.id != "full-car-14"
        || !matches!(
            r.model.version.as_str(),
            "1.0.0" | "1.1.0" | "1.2.0" | "1.3.0" | "1.4.0"
        )
    {
        return Err(Error::new(
            2,
            "UNSUPPORTED_MODEL",
            "validate",
            format!("supported: {MODEL}, {EXTENDED}, {DRIVING}, {AERO}, {REFERENCE}"),
        )
        .at("/model"));
    }
    let preset = if r.vehicle.params.design.is_some() {
        GARAGE
    } else {
        PRESET
    };
    if r.vehicle.preset != preset {
        return Err(Error::invalid("/vehicle/preset", preset));
    }
    if preset == GARAGE || r.vehicle.params.aero.is_some() {
        // Skip potentially large profile arrays on this second pass.
        #[derive(Deserialize)]
        struct Fields {
            vehicle: Value,
        }
        let fields: Fields = request::decode(bytes)?;
        // Serde structs may also accept positional arrays. The public aero
        // contract uses named values only, even with the sparse sedan preset.
        if r.vehicle.params.aero.is_some() && !fields.vehicle["aero"].is_object() {
            return Err(Error::invalid("/vehicle/aero", "expected an object"));
        }
        if preset == GARAGE {
            require_expanded(&fields.vehicle, &json!(r.vehicle.params), "/vehicle")?;
        }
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
    let (road, terrain) = match r.road {
        RoadRequest::Bump(b) if b.kind == "raised_cosine" && saved.is_none() => (b.road, None),
        RoadRequest::Bump(_) => {
            return Err(Error::invalid(
                "/road/kind",
                "expected raised_cosine without a profile table",
            ));
        }
        RoadRequest::Profile(spec) => (
            terrain::no_bump(),
            Some(Arc::new(Terrain::resolve(spec, r.seed, saved)?)),
        ),
    };
    let case = Case {
        case_id: r.case_id,
        params: r.vehicle.params,
        input: Input {
            speed_kmh: r.speed_kmh,
            road,
            controls: r.controls,
        },
        step_us: r.solver.step_us,
        duration_us: r.solver.duration_us,
        seed: r.seed,
        method: r.solver.method,
        terrain,
    };
    if case.version() != r.model.version {
        return Err(Error::invalid(
            "/model/version",
            &format!(
                "expected {} for these vehicle, control and road features",
                case.version()
            ),
        ));
    }
    case.validate()?;
    Ok(case)
}

/// The field that a message of the vehicle model is about. The message starts
/// with its name, or with an axle, a part and a name ("front tire peak_x ...").
fn locate(input: &Value, message: &str) -> String {
    let words: Vec<_> = message.split_whitespace().take(3).collect();
    let paths = match words[..] {
        [axle @ ("front" | "rear"), part, name] => {
            let part = format!("/vehicle/{part}/{}", usize::from(axle == "rear"));
            vec![format!("{part}/{name}"), part]
        }
        [name, ..] => ["/vehicle", "/road", "/controls", "/solver", ""]
            .map(|parent| format!("{parent}/{name}"))
            .into(),
        [] => vec![],
    };
    let found = paths.into_iter().find(|p| input.pointer(p).is_some());
    found.unwrap_or_else(|| "/".into())
}

impl Case {
    /// Rebuild the resolved road atomically, preserving stored nodes if unchanged.
    pub fn reseed(&mut self, seed: u64) -> Result<()> {
        if let Some(t) = &self.terrain
            && t.seed != seed
        {
            self.terrain = Some(Arc::new(Terrain::resolve(t.spec.clone(), seed, None)?));
        }
        self.seed = seed;
        Ok(())
    }
    fn version(&self) -> &'static str {
        self.model().split_once('@').expect("versioned model").1
    }
    pub fn profile(&self) -> Option<&Profile> {
        self.terrain.as_ref().map(|t| t.table.as_ref())
    }
    pub fn model(&self) -> &'static str {
        if self.params.design.is_some_and(|d| d.variant.is_some()) {
            REFERENCE
        } else if self.params.aero.is_some() {
            AERO
        } else if self.params.design.is_some() || self.input.controls.program.is_some() {
            DRIVING
        } else if self.terrain.is_some()
            || self.params.tire.is_some()
            || self.params.suspension.is_some()
        {
            EXTENDED
        } else {
            MODEL
        }
    }
    pub fn environment(&self) -> vms_vehicle::Environment<'_> {
        vms_vehicle::Environment {
            profile: self.profile(),
            ..Default::default()
        }
    }
    /// Typed form of `method`. `validate` rejects every other name.
    pub fn solver(&self) -> Method {
        Method::parse(&self.method).unwrap_or(Method::Ros2w)
    }
    /// The solver every driver of this case uses.
    pub fn stepper(&self) -> Stepper<'_> {
        Stepper::new(&self.params, &self.input, self.solver(), self.step_us)
    }
    /// Only the W-method with the transient tire divides ticks as it runs.
    fn adaptive(&self) -> bool {
        self.params.tire.is_some() && self.solver() == Method::Ros2w
    }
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
        if Method::parse(&self.method).is_none() {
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
        if let Some(t) = &self.terrain {
            if self.seed != t.seed || self.input.road != terrain::no_bump() {
                return Err(Error::invalid(
                    "/road",
                    "rebuild the profile after changing its seed or road",
                ));
            }
            t.table
                .validate_step(
                    self.input.speed_kmh / 3.6,
                    f64::from(self.step_us) * 1e-6 / f64::from(self.substeps()),
                )
                .map_err(|e| Error::invalid("/road", &e))?;
        }
        self.stepper()
            .validate(&self.environment())
            .map_err(|e| Error::invalid(&locate(&self.to_json(), &e), &e))
    }
    pub fn substeps(&self) -> u32 {
        self.solver().substeps(self.step_us)
    }
    pub fn ticks(&self) -> u32 {
        self.duration_us.checked_div(self.step_us).unwrap_or(0)
    }
    /// Expanded canonical input, including preset defaults and resolved compute.
    pub fn to_json(&self) -> Value {
        let mut vehicle = json!(self.params);
        vehicle["preset"] = json!(if self.params.design.is_some() {
            GARAGE
        } else {
            PRESET
        });
        let road = if let Some(t) = &self.terrain {
            json!(t.spec)
        } else {
            let mut road = json!(self.input.road);
            road["kind"] = json!("raised_cosine");
            road
        };
        json!({
            "schema_version":"1.0","case_id":self.case_id,
            "model":{"id":"full-car-14","version":self.version()},
            "vehicle":vehicle,"speed_kmh":self.input.speed_kmh,"road":road,"controls":self.input.controls,
            "solver":{"method":self.method,"step_us":self.step_us,"duration_us":self.duration_us},
            "compute":{"backend":"cpu","precision":"f64"},"seed":self.seed,
        })
    }
    pub fn hash(&self) -> String {
        self.hash_for(APP_VERSION)
    }
    /// Rebuild a receipt with its original application version during verification.
    pub fn hash_for(&self, version: &str) -> String {
        let mut payload =
            json!({"app_version":version,"model":self.model(),"input":self.to_json()});
        if let Some(t) = &self.terrain {
            payload["profile_sha256"] = json!(t.sha256);
        }
        digest(payload.to_string().as_bytes())
    }
    fn aero_description(&self) -> Option<Value> {
        self.params.aero.map(|aero| {
            json!({
                "model":"longitudinal_still_air",
                "factor_kg_per_m":aero.factor_kg_per_m(),
            })
        })
    }
    pub fn describe(&self) -> Value {
        let mut out = json!({"schema_version":"1.0","kind":"plan","status":"planned","case_id":self.case_id,
            "observation":"at_grid_time","model":self.model(),"plan_hash":self.hash(),"input":self.to_json(),"source":null,
            "method":self.method,"substeps":self.substeps(),"ticks":self.ticks(),"samples":u64::from(self.ticks())+1,
            "backend":"cpu","precision":"f64","reason":"single_run_cpu_reference"});
        if let Some(t) = &self.terrain {
            out["profile"] = t.describe();
        }
        if let Some(info) = self.aero_description() {
            out["aero"] = info;
        }
        if self.model() != MODEL {
            out["tire_model"] = json!(if self.params.tire.is_some() {
                "transient_combined"
            } else {
                "brush"
            });
            out["suspension_model"] = json!(if self.params.suspension.is_some() {
                "nonlinear"
            } else {
                "linear"
            });
            if self.adaptive() {
                out["adaptive_max_substeps"] = json!(vms_vehicle::MAX_SUBDIVISIONS);
                out["substep_policy"] = json!("adaptive_dyadic");
            }
        }
        out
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
            model: case.model(),
            profile: case.terrain.as_ref().map(|t| t.bytes.as_slice()),
            case_id: &case.case_id,
            hash: &case.hash(),
            step_us: case.step_us.into(),
            ticks: case.ticks().into(),
            description: case.describe(),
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
