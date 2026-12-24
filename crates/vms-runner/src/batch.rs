//! The CLI and the desktop share axis expansion, input validation and ranking.
//! Only independent, open-loop trajectories enter the GPU path.
use crate::{APP_VERSION, Error, Result, contract, digest, full, is_full, plan};
use axis::{dimension, materialize};
use serde_json::Value;
use vms_compute::{Batch, Cases, quarter};
use vms_vehicle::tire::Model as TireModel;

mod axis;
mod reply;
pub use axis::{Axis, DAMPING_SCALE};
pub use reply::failure;

const MAX_CASES: usize = 65_536;

pub struct Grid {
    pub batch: Batch,
    pub model: &'static str,
    pub axes: Vec<Axis>,
    pub input: Value,
    pub grid_hash: String,
    profile: Option<Value>,
}
impl Grid {
    pub fn build(bytes: &[u8], axes: Vec<Axis>, max_cases: usize) -> Result<Self> {
        Self::build_with_progress(bytes, axes, max_cases, &mut |_| {
            vms_compute::Decision::Proceed
        })
    }

    pub fn build_with_progress(
        bytes: &[u8],
        axes: Vec<Axis>,
        max_cases: usize,
        notify: &mut dyn FnMut(vms_compute::Progress) -> vms_compute::Decision,
    ) -> Result<Self> {
        let full = is_full(bytes)?;
        let mut full_base = None;
        let (input, model, step_us, steps) = if full {
            let c = full::parse(bytes)?;
            if c.method != vms_vehicle::Method::Ros2w {
                return Err(Error::invalid(
                    "/solver/method",
                    "full-car sweeps use ros2w on both devices; use run for reference rk4",
                ));
            }
            if c.profile().is_some() && axes.iter().any(|a| a.path.starts_with("/road/")) {
                return Err(Error::invalid(
                    "/axis",
                    "a grid shares one stationary road profile. Use separate sweeps for different profiles",
                ));
            }
            let brush = match c.params.tire_model() {
                TireModel::Brush(_) => true,
                TireModel::Transient(_) => false,
            };
            for axis in &axes {
                let legacy_spring = matches!(
                    axis.path.as_str(),
                    "/vehicle/spring_n_per_m" | "/vehicle/damper_n_s_per_m"
                );
                let legacy_tire = matches!(
                    axis.path.as_str(),
                    "/vehicle/longitudinal_stiffness_per_load"
                        | "/vehicle/front_cornering_stiffness_per_load"
                        | "/vehicle/rear_cornering_stiffness_per_load"
                        | "/vehicle/slip_speed_mps"
                );
                if (legacy_spring && c.params.suspension.is_some()) || (legacy_tire && !brush) {
                    return Err(Error::invalid(
                        &axis.path,
                        "axis does not change this model's forces. Select a coefficient inside /vehicle/suspension/<axle> or /vehicle/tire/<axle>",
                    ));
                }
            }
            let base = (c.to_json(), c.model(), c.step_us, c.ticks());
            full_base = Some(c);
            base
        } else {
            if let contract::Road::Sampled { .. } = contract::parse(bytes)?.road {
                return Err(Error::invalid("/road", "sweeps require raised_cosine"));
            }
            let c = plan(bytes, None)?;
            (
                c.describe()["input"].take(),
                contract::MODEL,
                c.case.solver.step_us as u32,
                c.ticks() as u32,
            )
        };
        let count = dimension(&input, &axes, max_cases)?;
        if count as u64 * u64::from(steps) > 500_000_000 {
            return Err(Error::new(
                2,
                "WORK_LIMIT",
                "validate",
                "limit is 500000000 case-steps per grid",
            ));
        }
        let mut q = Vec::new();
        let mut f = Vec::new();
        // Never clone thousands of road nodes per row. The table and its
        // spec remain shared. Only the numeric fields on allowed axes vary.
        let mut row_input = input.clone();
        if let Some(base) = &full_base {
            row_input["vehicle"]
                .as_object_mut()
                .unwrap()
                .remove("preset");
            if base.profile().is_some() {
                row_input["road"] = Value::Null;
            } else {
                row_input["road"].as_object_mut().unwrap().remove("kind");
            }
        }
        for i in 0..count {
            if i.is_multiple_of(128)
                && notify(vms_compute::Progress {
                    phase: "grid",
                    done: i as u64,
                    total: count as u64,
                }) == vms_compute::Decision::Cancel
            {
                return Err(Error::new(
                    3,
                    "CANCELLED",
                    "plan",
                    "stopped during grid validation",
                ));
            }
            let mut json = materialize(&row_input, &axes, i);
            let row_error = |mut e: Error| {
                e.message = format!("case {i}: {}", e.message);
                e
            };
            if let Some(base) = &full_base {
                let mut case = base.clone();
                let invalid =
                    |e: serde_json::Error| row_error(Error::invalid("/axis", &e.to_string()));
                case.params = serde_json::from_value(json["vehicle"].take()).map_err(invalid)?;
                case.input.controls =
                    serde_json::from_value(json["controls"].take()).map_err(invalid)?;
                case.input.speed_kmh =
                    serde_json::from_value(json["speed_kmh"].take()).map_err(invalid)?;
                if case.profile().is_none() {
                    case.input.road =
                        serde_json::from_value(json["road"].take()).map_err(invalid)?;
                }
                case.validate().map_err(row_error)?;
                f.push((case.params, case.input));
            } else {
                let buf = serde_json::to_vec(&json).map_err(Error::io)?;
                let case = plan(&buf, None).map_err(row_error)?;
                let contract::Road::RaisedCosine {
                    speed_kmh,
                    front_distance_m,
                    length_m,
                    height_m,
                } = case.case.road
                else {
                    unreachable!("no axis changes the kind of road");
                };
                q.push(quarter::Case {
                    params: case.case.vehicle.params(),
                    speed_kmh,
                    front_distance_m,
                    height_m,
                    length_m,
                });
            }
        }
        let terrain = full_base.and_then(|case| case.terrain);
        let profile = terrain.as_ref().map(|t| t.describe());
        let grid_hash = if let Some(t) = &terrain {
            digest(
                &serde_json::to_vec(&(APP_VERSION, model, &input, &axes, &t.sha256))
                    .map_err(Error::io)?,
            )
        } else {
            digest(&serde_json::to_vec(&(APP_VERSION, model, &input, &axes)).map_err(Error::io)?)
        };
        let cases = if let Some(t) = terrain {
            Cases::Profiled(f, t.table.clone())
        } else if full {
            Cases::Full(f)
        } else {
            Cases::Quarter(q)
        };
        Ok(Self {
            batch: Batch {
                step_us,
                steps,
                cases,
            },
            model,
            axes,
            input,
            grid_hash,
            profile,
        })
    }

    pub fn input_at(&self, index: usize) -> Result<Value> {
        if index >= self.batch.count() {
            return Err(Error::invalid("/index", "case index outside grid"));
        }
        Ok(materialize(&self.input, &self.axes, index))
    }
}

#[cfg(test)]
mod tests;
