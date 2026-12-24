//! The request of the quarter car and its plan.
use crate::request::{self, Compute, Model};
use crate::{Error, INPUT_LIMIT, Import, Result, describe_trace, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vms_engine::Params;
use vms_exchange::{MAX_SAMPLES, Trace};

pub const MODEL: &str = "quarter-car-2@0.1.0";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const SCHEMA: &str = include_str!("../../../examples/quarter/request.schema.json");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Case {
    schema_version: String,
    pub case_id: String,
    model: Model,
    pub vehicle: Vehicle,
    pub road: Road,
    pub solver: Solver,
    compute: Compute,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Solver {
    method: String,
    pub step_us: u64,
    pub duration_us: u64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Vehicle {
    sprung_mass_kg: f64,
    unsprung_mass_kg: f64,
    spring_n_m: f64,
    damper_n_s_m: f64,
    tire_n_m: f64,
}
impl Vehicle {
    pub fn params(&self) -> Params {
        Params {
            sprung_mass_kg: self.sprung_mass_kg,
            unsprung_mass_kg: self.unsprung_mass_kg,
            spring_n_m: self.spring_n_m,
            damper_n_s_m: self.damper_n_s_m,
            tire_n_m: self.tire_n_m,
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Road {
    RaisedCosine {
        speed_kmh: f64,
        front_distance_m: f64,
        length_m: f64,
        height_m: f64,
    },
    Sampled {
        interpolation: String,
    },
}

pub struct Plan {
    pub(crate) case: Case,
    pub(crate) trace: Option<Trace>,
    pub(crate) source: Option<Value>,
    pub(crate) plan_hash: String,
}
impl Plan {
    pub fn ticks(&self) -> u64 {
        self.case.solver.duration_us / self.case.solver.step_us
    }
    pub fn case_id(&self) -> &str {
        &self.case.case_id
    }
    pub fn hash(&self) -> &str {
        &self.plan_hash
    }
    pub fn describe(&self) -> Value {
        let sampling = match &self.case.road {
            Road::Sampled { interpolation } if interpolation == "hold" => "before_input_change",
            _ => "at_grid_time",
        };
        json!({"schema_version":"1.0","kind":"plan","status":"planned","case_id":self.case_id(),
         "observation":sampling,
         "model": MODEL,"plan_hash":self.hash(),"input":self.case,"source":self.source,
         "ticks":self.ticks(),"samples":self.ticks()+1,
         "backend":"cpu","precision":"f64","reason":if self.case.compute.backend=="cpu"{"explicit"}else{"only_qualified_backend"}})
    }
}
pub(crate) fn parse(bytes: &[u8]) -> Result<Case> {
    request::read(bytes, INPUT_LIMIT)
}

pub fn plan(bytes: &[u8], import: Option<&Import>) -> Result<Plan> {
    let case = parse(bytes)?;
    let (trace, source) = resolve(&case, import)?;
    let encoded = serde_json::to_vec(&(APP_VERSION, MODEL, &case, &source)).map_err(Error::io)?;
    Ok(Plan {
        case,
        trace,
        source,
        plan_hash: digest(&encoded),
    })
}

/// Checks a case. A sampled road also gives its samples and their description.
pub(crate) fn resolve(
    case: &Case,
    import: Option<&Import>,
) -> Result<(Option<Trace>, Option<Value>)> {
    request::check_format(&case.schema_version)?;
    request::check_case_id(&case.case_id)?;
    case.model.check(&[MODEL])?;
    case.compute
        .check("no qualified GPU backend in this build")?;
    let solver = &case.solver;
    if solver.method != "rk4" {
        return Err(Error::invalid("/solver/method", "expected rk4"));
    }
    let p = case.vehicle.params();
    p.validate().map_err(|e| {
        let mut path = "/vehicle".to_string();
        if let vms_engine::Error::InvalidParameter { name, .. } = e {
            path.push('/');
            path.push_str(name);
        }
        Error::new(2, "INVALID_INPUT", "validate", e).at(path)
    })?;
    let limit = p
        .max_stable_dt_s()
        .map_err(|e| Error::new(2, "INVALID_INPUT", "validate", e).at("/vehicle"))?;
    if !p.static_tire_load_n().is_finite() {
        return Err(Error::invalid("/vehicle", "nonfinite static load"));
    }
    if !(1..=10000).contains(&solver.step_us) || solver.step_us as f64 / 1e6 > limit {
        return Err(Error::invalid(
            "/solver/step_us",
            "expected 1..10000 us within the model stability bound",
        ));
    }
    if solver.duration_us == 0
        || !solver.duration_us.is_multiple_of(solver.step_us)
        || solver.duration_us / solver.step_us >= MAX_SAMPLES as u64
    {
        return Err(Error::invalid(
            "/solver/duration_us",
            "expected 1..200000 integer steps",
        ));
    }
    match &case.road {
        Road::RaisedCosine {
            speed_kmh,
            front_distance_m,
            length_m,
            height_m,
        } => {
            if import.is_some() {
                return Err(Error::invalid(
                    "/road",
                    "remove external source or select sampled road",
                ));
            }
            for (key, n) in [
                ("speed_kmh", speed_kmh),
                ("length_m", length_m),
                ("height_m", height_m),
            ] {
                if *n <= 0.0 {
                    return Err(Error::invalid(
                        &format!("/road/{key}"),
                        "expected positive value",
                    ));
                }
            }
            if *front_distance_m < 0.0 {
                return Err(Error::invalid(
                    "/road/front_distance_m",
                    "distance must be nonnegative",
                ));
            }
            let travel = speed_kmh / 3.6 * solver.duration_us as f64 / 1e6;
            if !travel.is_finite() || travel <= *front_distance_m {
                return Err(Error::invalid("/road", "simulation must reach the bump"));
            }
            if length_m / (speed_kmh / 3.6) < 4.0 * solver.step_us as f64 / 1e6 {
                return Err(Error::invalid(
                    "/solver/step_us",
                    "use at least four steps per bump length",
                ));
            }
            Ok((None, None))
        }
        Road::Sampled { interpolation } => {
            if !matches!(interpolation.as_str(), "linear" | "hold") {
                return Err(Error::invalid(
                    "/road/interpolation",
                    "expected linear or hold",
                ));
            }
            let data = import
                .ok_or_else(|| Error::invalid("/road", "sampled road needs --source and --map"))?;
            let t = data.trace()?;
            if t.step_us != solver.step_us
                || t.samples.len() as u64 != 1 + solver.duration_us / solver.step_us
            {
                return Err(Error::new(
                    2,
                    "TIME_GRID_MISMATCH",
                    "plan",
                    "step and sample count must exactly match the case",
                ));
            }
            if t.samples[0].road_z_m.abs() > 1e-8 {
                return Err(Error::new(
                    2,
                    "ROAD_ORIGIN_MISMATCH",
                    "plan",
                    "expected a flat zero datum at the first sample (tolerance 1e-8 m). Verify the surveyed reference before adjusting a copy.",
                ));
            }
            let s = describe_trace(data, &t);
            Ok((Some(t), Some(s)))
        }
    }
}
