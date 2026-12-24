//! The CLI and the desktop share axis expansion, input validation and ranking.
//! Only independent, open-loop trajectories enter the GPU path.
use crate::{APP_VERSION, Error, Result, contract, digest, full, is_full, plan};
use axis::{dimension, place};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vms_compute::{Batch, Cases, Decision, Progress, quarter};
use vms_vehicle::{Method, tire::Model as TireModel};

mod axis;
mod reply;
pub use axis::{Axis, DAMPING_SCALE};
pub use reply::failure;

const MAX_CASES: usize = 65_536;
const MAX_CASE_STEPS: u64 = 500_000_000;

pub struct Grid {
    pub batch: Batch,
    pub model: &'static str,
    pub axes: Vec<Axis>,
    pub input: Value,
    pub grid_hash: String,
    profile: Option<Value>,
}

/// Hears about the progress and can stop the expansion of a large grid.
type Notify<'a> = &'a mut dyn FnMut(Progress) -> Decision;

impl Grid {
    pub fn build(bytes: &[u8], axes: Vec<Axis>, max_cases: usize) -> Result<Self> {
        Self::build_with_progress(bytes, axes, max_cases, &mut |_| Decision::Proceed)
    }

    pub fn build_with_progress(
        bytes: &[u8],
        axes: Vec<Axis>,
        max_cases: usize,
        notify: Notify,
    ) -> Result<Self> {
        if is_full(bytes)? {
            full_cars(full::parse(bytes)?, axes, max_cases, notify)
        } else {
            quarter_cars(bytes, axes, max_cases, notify)
        }
    }

    pub fn input_at(&self, index: usize) -> Result<Value> {
        if index >= self.batch.count() {
            return Err(Error::invalid("/index", "case index outside grid"));
        }
        let mut input = self.input.clone();
        place(&mut input, &self.input, &self.axes, index);
        Ok(input)
    }
}

fn full_cars(base: full::Case, axes: Vec<Axis>, max_cases: usize, notify: Notify) -> Result<Grid> {
    check_full_car(&base, &axes)?;
    let (input, model, steps) = (base.to_json(), base.model(), base.ticks());
    let count = count(&input, &axes, max_cases, steps)?;
    // Never clone thousands of road nodes per row. The table and its
    // spec remain shared. Only the numeric fields on allowed axes vary.
    let mut row = input.clone();
    let remove = |of: &mut Value, key| of.as_object_mut().unwrap().remove(key);
    remove(&mut row["vehicle"], "preset");
    if base.terrain.is_some() {
        row["road"] = Value::Null;
    } else {
        remove(&mut row["road"], "kind");
    }
    let cases = expand(&row, &axes, count, notify, |json| {
        let invalid = |e: serde_json::Error| Error::invalid("/axis", &e.to_string());
        let mut case = base.clone();
        case.params = Deserialize::deserialize(&json["vehicle"]).map_err(invalid)?;
        case.input.controls = Deserialize::deserialize(&json["controls"]).map_err(invalid)?;
        case.input.speed_kmh = Deserialize::deserialize(&json["speed_kmh"]).map_err(invalid)?;
        if case.terrain.is_none() {
            case.input.road = Deserialize::deserialize(&json["road"]).map_err(invalid)?;
        }
        case.validate()?;
        Ok((case.params, case.input))
    })?;
    let (cases, grid_hash, profile) = match &base.terrain {
        Some(terrain) => (
            Cases::Profiled(cases, terrain.table.clone()),
            hash(&(APP_VERSION, model, &input, &axes, &terrain.sha256))?,
            Some(terrain.describe()),
        ),
        None => (
            Cases::Full(cases),
            hash(&(APP_VERSION, model, &input, &axes))?,
            None,
        ),
    };
    let batch = Batch {
        step_us: base.step_us,
        steps,
        cases,
    };
    Ok(Grid {
        batch,
        model,
        axes,
        input,
        grid_hash,
        profile,
    })
}

/// What a single run allows, but not a grid.
fn check_full_car(case: &full::Case, axes: &[Axis]) -> Result<()> {
    if case.method != Method::Ros2w {
        return Err(Error::invalid(
            "/solver/method",
            "full-car sweeps use ros2w on both devices; use run for reference rk4",
        ));
    }
    if case.terrain.is_some() && axes.iter().any(|a| a.path.starts_with("/road/")) {
        return Err(Error::invalid(
            "/axis",
            "a grid shares one stationary road profile. Use separate sweeps for different profiles",
        ));
    }
    let brush = match case.params.tire_model() {
        TireModel::Brush(_) => true,
        TireModel::Transient(_) => false,
    };
    for axis in axes {
        let used = match axis.path.as_str() {
            "/vehicle/spring_n_per_m" | "/vehicle/damper_n_s_per_m" => {
                case.params.suspension.is_none()
            }
            "/vehicle/longitudinal_stiffness_per_load"
            | "/vehicle/front_cornering_stiffness_per_load"
            | "/vehicle/rear_cornering_stiffness_per_load"
            | "/vehicle/slip_speed_mps" => brush,
            _ => true,
        };
        if !used {
            return Err(Error::invalid(
                &axis.path,
                "axis does not change this model's forces. Select a coefficient inside /vehicle/suspension/<axle> or /vehicle/tire/<axle>",
            ));
        }
    }
    Ok(())
}

fn quarter_cars(bytes: &[u8], axes: Vec<Axis>, max_cases: usize, notify: Notify) -> Result<Grid> {
    if let contract::Road::Sampled { .. } = contract::parse(bytes)?.road {
        return Err(Error::invalid("/road", "sweeps require raised_cosine"));
    }
    let base = plan(bytes, None)?;
    let (input, steps) = (base.describe()["input"].take(), base.ticks() as u32);
    let count = count(&input, &axes, max_cases, steps)?;
    let cases = expand(&input, &axes, count, notify, |json| {
        let invalid = |e: serde_json::Error| Error::invalid("/axis", &e.to_string());
        let case = contract::Case::deserialize(json).map_err(invalid)?;
        contract::resolve(&case, None)?;
        let contract::Road::RaisedCosine {
            speed_kmh,
            front_distance_m,
            length_m,
            height_m,
        } = case.road
        else {
            unreachable!("no axis changes the kind of road");
        };
        Ok(quarter::Case {
            params: case.vehicle.params(),
            speed_kmh,
            front_distance_m,
            height_m,
            length_m,
        })
    })?;
    let batch = Batch {
        step_us: base.case.solver.step_us as u32,
        steps,
        cases: Cases::Quarter(cases),
    };
    let model = contract::MODEL;
    Ok(Grid {
        batch,
        model,
        grid_hash: hash(&(APP_VERSION, model, &input, &axes))?,
        axes,
        input,
        profile: None,
    })
}

/// The number of cases, if it and the steps of all of them are allowed.
fn count(input: &Value, axes: &[Axis], max_cases: usize, steps: u32) -> Result<usize> {
    let count = dimension(input, axes, max_cases)?;
    if count as u64 * u64::from(steps) > MAX_CASE_STEPS {
        let message = format!("limit is {MAX_CASE_STEPS} case-steps per grid");
        return Err(Error::new(2, "WORK_LIMIT", "validate", message));
    }
    Ok(count)
}

/// Reads the input of every case. An error names its case.
fn expand<T>(
    input: &Value,
    axes: &[Axis],
    count: usize,
    notify: Notify,
    read: impl Fn(&Value) -> Result<T>,
) -> Result<Vec<T>> {
    let mut cases = Vec::with_capacity(count);
    // One document for all cases. Copies of it took most of the time.
    let mut row = input.clone();
    for i in 0..count {
        let progress = Progress {
            phase: "grid",
            done: i as u64,
            total: count as u64,
        };
        if i.is_multiple_of(128) && notify(progress) == Decision::Cancel {
            let message = "stopped during grid validation";
            return Err(Error::new(3, "CANCELLED", "plan", message));
        }
        place(&mut row, input, axes, i);
        cases.push(read(&row).map_err(|mut e| {
            e.message = format!("case {i}: {}", e.message);
            e
        })?);
    }
    Ok(cases)
}

fn hash(inputs: &impl Serialize) -> Result<String> {
    Ok(digest(&serde_json::to_vec(inputs).map_err(Error::io)?))
}

#[cfg(test)]
mod tests;
