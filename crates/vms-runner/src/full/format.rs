//! The request of a full car: how it is read and written.
use super::{Case, models, terrain, terrain::Terrain};
use crate::request::{self, Compute, Model};
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use vms_vehicle::profile::ProfileSpec;
use vms_vehicle::{Controls, Input, Method, Params, Road};

const GARAGE: &str = "garage@1.0.0";
/// Up to 65,536 pairs of SI heights, including round-trip decimals.
pub const CASE_LIMIT: u64 = 8 * 1024 * 1024;
const PRESET: &str = "sedan-demo@1.0.0";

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

pub(super) fn parse_inner(bytes: &[u8], saved: Option<&[u8]>) -> Result<Case> {
    let r: Request = request::read(bytes, CASE_LIMIT).map_err(|e| {
        let road = e.path.as_deref() == Some("/road");
        road.then(|| road_error(bytes)).flatten().unwrap_or(e)
    })?;
    request::check_format(&r.schema_version)?;
    r.model.check(&models::names())?;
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
    r.compute
        .check("single runs require CPU/f64; use vms sweep --backend gpu for GPU batches")?;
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
    let method = Method::parse(&r.solver.method).ok_or_else(|| {
        let known = Method::ALL.map(Method::id).join(" or ");
        Error::invalid("/solver/method", &format!("expected {known}"))
    })?;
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
        method,
        terrain,
    };
    let version = models::of(&case).version();
    if version != r.model.version {
        return Err(Error::invalid(
            "/model/version",
            &format!("expected {version} for these vehicle, control and road features"),
        ));
    }
    case.validate()?;
    Ok(case)
}

impl Case {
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
        let mut out = json!({
            "schema_version":"1.0","case_id":self.case_id,
            "model":{"id":models::ID,"version":models::of(self).version()},
            "vehicle":vehicle,"speed_kmh":self.input.speed_kmh,"controls":self.input.controls,
            "solver":{"method":self.method.id(),"step_us":self.step_us,"duration_us":self.duration_us},
            "compute":{"backend":"cpu","precision":"f64"},"seed":self.seed,
        });
        out["road"] = road;
        out
    }
}
