//! The CLI and the desktop share axis expansion, input validation and ranking.
//! Only independent, open-loop trajectories enter the GPU path.
use crate::{APP_VERSION, Error, Result, contract, digest, full, is_full, plan};
use serde::Serialize;
use serde_json::{Value, json};
use vms_compute::{Batch, Cases, Code, Failure, Report, quarter};
use vms_vehicle::tire::Model as TireModel;

const MAX_CASES: usize = 65_536;

/// A sweep axis, never a stored vehicle field. Scale both directions at
/// both axles without changing the knee speeds or stop characteristics.
pub const DAMPING_SCALE: &str = "/vehicle/damping_scale";
const DAMPERS: [&str; 4] = [
    "compression_low_n_s_per_m",
    "compression_high_n_s_per_m",
    "rebound_low_n_s_per_m",
    "rebound_high_n_s_per_m",
];

#[derive(Clone, Debug, Serialize)]
pub struct Axis {
    pub path: String,
    pub values: Vec<f64>,
}

impl Axis {
    /// /speed_kmh=20,30,40 or /speed_kmh=20:40:21 (inclusive endpoints).
    pub fn parse(s: &str) -> Result<Self> {
        let invalid = || {
            Error::invalid(
                "/axis",
                "expected /path=1,2,3 or /path=start:end:count with 2..65536 finite samples",
            )
        };
        let (path, list) = s.split_once('=').ok_or_else(invalid)?;
        let number = |s: &str| {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(invalid)
        };
        let values = if list.contains(':') {
            let v = list.split(':').collect::<Vec<_>>();
            if v.len() != 3 {
                return Err(invalid());
            }
            let n = v[2].parse::<usize>().map_err(|_| invalid())?;
            if !(2..=MAX_CASES).contains(&n) {
                return Err(invalid());
            }
            let (a, b) = (number(v[0])?, number(v[1])?);
            let mut xs = (0..n)
                .map(|i| a + (b - a) * (i as f64 / (n - 1) as f64))
                .collect::<Vec<_>>();
            xs[n - 1] = b;
            xs
        } else {
            list.split(',').map(number).collect::<Result<Vec<_>>>()?
        };
        Ok(Self {
            path: path.into(),
            values,
        })
    }
}

pub struct Grid {
    pub batch: Batch,
    pub model: &'static str,
    pub axes: Vec<Axis>,
    pub input: Value,
    pub grid_hash: String,
    profile: Option<Value>,
}
fn position(axes: &[Axis], index: usize) -> Vec<f64> {
    let mut remaining = index;
    let mut coords = Vec::with_capacity(axes.len());
    for axis in axes.iter().rev() {
        coords.push(axis.values[remaining % axis.values.len()]);
        remaining /= axis.values.len();
    }
    coords.reverse();
    coords
}
fn materialize(input: &Value, axes: &[Axis], index: usize) -> Value {
    let mut next = input.clone();
    for (axis, x) in axes.iter().zip(position(axes, index)) {
        if axis.path == DAMPING_SCALE {
            for axle in next["vehicle"]["suspension"]
                .as_array_mut()
                .expect("validated suspension")
            {
                for field in DAMPERS {
                    axle[field] = json!(axle[field].as_f64().expect("expanded damper") * x);
                }
            }
            continue;
        }
        // Axis existence and numeric type were checked once during expansion.
        *next.pointer_mut(&axis.path).expect("validated axis") = json!(x);
    }
    next
}
fn dimension(input: &Value, axes: &[Axis], max_cases: usize) -> Result<usize> {
    if !(1..=MAX_CASES).contains(&max_cases) || axes.is_empty() || axes.len() > 8 {
        return Err(Error::invalid(
            "/axis",
            "use 1..8 axes and a case limit of 1..65536",
        ));
    }
    let mut n = 1usize;
    for (i, a) in axes.iter().enumerate() {
        let scale = a.path == DAMPING_SCALE;
        if scale {
            let available = input
                .pointer("/vehicle/suspension")
                .and_then(Value::as_array)
                .is_some_and(|list| {
                    list.len() == 2
                        && list
                            .iter()
                            .all(|v| DAMPERS.iter().all(|&k| v[k].is_number()))
                });
            let overlaps = axes.iter().any(|other| {
                other.path.starts_with("/vehicle/suspension/")
                    && DAMPERS.contains(&other.path.rsplit('/').next().unwrap_or(""))
            });
            if !available || overlaps || a.values.iter().any(|&v| v < 0.) {
                return Err(Error::invalid(
                    DAMPING_SCALE,
                    "use nonnegative scale factors for nonlinear suspension without overlapping damper axes",
                ));
            }
        }
        let allowed = a.path == "/speed_kmh"
            || ["/vehicle/", "/controls/", "/road/"]
                .iter()
                .any(|prefix| a.path.starts_with(prefix));
        if !allowed
            || (!scale && !input.pointer(&a.path).is_some_and(Value::is_number))
            || axes[..i].iter().any(|p| p.path == a.path)
        {
            return Err(Error::invalid(
                "/axis",
                "expected a unique numeric road, vehicle, speed or control field",
            )
            .at(&a.path));
        }
        if a.values.is_empty() || a.values.iter().any(|x| !x.is_finite()) {
            return Err(Error::invalid("/axis", "expected finite values").at(&a.path));
        }
        n = n
            .checked_mul(a.values.len())
            .filter(|&x| x <= max_cases)
            .ok_or_else(|| {
                Error::new(
                    2,
                    "WORK_LIMIT",
                    "validate",
                    format!("grid exceeds --max-cases {max_cases}"),
                )
            })?;
    }
    Ok(n)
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
            if c.solver() != vms_vehicle::Method::Ros2w {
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

    pub fn describe(&self) -> Value {
        let mut record = json!({"schema_version":"1.0","app_version":APP_VERSION,"model":self.model,
            "grid_hash":self.grid_hash,"case_id":self.input["case_id"],"base_input":self.input,
            "axes":self.axes,"order":"last_axis_fastest","count":self.batch.count(),
            "steps_per_case":self.batch.steps,"step_us":self.batch.step_us});
        if let Some(profile) = &self.profile {
            record["profile"] = profile.clone();
            record["profile"]
                .as_object_mut()
                .unwrap()
                .remove("artifact");
        }
        if self.axes.iter().any(|axis| axis.path == DAMPING_SCALE) {
            record["damping_scale"] = json!({"axles":["front","rear"],"multiply": DAMPERS});
        }
        record
    }

    pub fn response(&self, report: &Report, top: Option<usize>) -> Result<Value> {
        let mut body = self.describe();
        let mut order = (0..report.results.len()).collect::<Vec<_>>();
        if let Some(n) = top {
            if n == 0 {
                return Err(Error::invalid("/top", "expected at least one result"));
            }
            order.sort_by(|&a, &b| {
                report.results[a]
                    .peak_az_mps2
                    .total_cmp(&report.results[b].peak_az_mps2)
            });
            order.truncate(n);
        }
        let rows = order
            .into_iter()
            .map(|i| {
                json!({"index":i,"values":position(&self.axes,i),
            "metrics":report.results[i]})
            })
            .collect::<Vec<_>>();
        body["kind"] = json!("sweep");
        body["status"] = json!("succeeded");
        body["compute"] = serde_json::to_value(report).map_err(Error::io)?;
        // A filtered top-N view can hide a difficult landing in another row.
        let limited = report
            .results
            .iter()
            .filter(|m| m.intervals_at_limit != 0)
            .count();
        let rechecked = report
            .cpu_rechecks
            .iter()
            .filter(|c| c.cpu_f64.intervals_at_limit != 0)
            .count();
        if limited + rechecked > 0 {
            body["refinement"] = json!({
                "limited_cases":limited,
                "limited_cpu_rechecks":rechecked,
                "warning":"Tire refinement reached its limit. Repeat with a smaller step_us before interpreting contact loads."
            });
        }
        body["objective"] = json!("minimize_peak_abs_body_az");
        body["selection_scope"] = json!(if report.backend == vms_compute::Backend::Gpu {
            "gpu_candidate_nominal_cpu_recheck"
        } else {
            "cpu_grid_minimum"
        });
        body["selected_input"] = self.input_at(report.selected_index)?;
        body["rows"] = Value::Array(rows);
        body["row_order"] = json!(if top.is_some() {
            "ascending_peak_az"
        } else {
            "grid"
        });
        Ok(body)
    }
}

pub fn failure(error: Failure) -> Error {
    let exit = match error.code {
        Code::WorkLimit | Code::InvalidInput => 2,
        Code::Cancelled => 3,
        Code::NumericalFailure => 5,
        Code::CpuPoolError
        | Code::BackendUnavailable
        | Code::GpuBusy
        | Code::GpuLockError
        | Code::GpuExecutionFailed
        | Code::GpuToleranceFailed => 4,
    };
    let mut out = Error::new(exit, error.code.id(), "run", error.message);
    out.retryable = matches!(error.code, Code::GpuBusy | Code::GpuLockError);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const FULL: &[u8] = include_bytes!("../../../examples/full/bump.json");
    const Q: &[u8] = include_bytes!("../../../examples/quarter/bump.json");
    fn axes(rows: &[&str]) -> Vec<Axis> {
        rows.iter().map(|s| Axis::parse(s).unwrap()).collect()
    }
    #[test]
    fn cartesian_grid_preserves_order() {
        let g = Grid::build(
            FULL,
            axes(&["/speed_kmh=20:40:3", "/vehicle/damper_n_s_per_m=1400,1800"]),
            6,
        )
        .unwrap();
        assert_eq!(g.batch.count(), 6);
        assert_eq!(g.input_at(2).unwrap()["speed_kmh"], 30.);
        assert_eq!(g.input_at(3).unwrap()["vehicle"]["damper_n_s_per_m"], 1800.);
        assert_eq!(g.input_at(5).unwrap()["speed_kmh"], 40.);
        assert!(g.input_at(6).is_err());
        let q = Grid::build(Q, axes(&["/road/speed_kmh=25,35"]), 2).unwrap();
        assert_eq!(q.batch.count(), 2);
    }
    #[test]
    fn nonlinear_damping_scale_resolves_all_eight_slopes_and_no_other_fields() {
        let source = include_bytes!("../../../examples/full/driving.json");
        let baseline = full::parse(source).unwrap();
        let grid = Grid::build(
            source,
            axes(&["/speed_kmh=24,32", "/vehicle/damping_scale=0.8,1,1.2"]),
            6,
        )
        .unwrap();
        for index in 0..6 {
            let value = grid.input_at(index).unwrap();
            assert!(value.pointer(DAMPING_SCALE).is_none());
            let scale = [0.8, 1., 1.2][index % 3];
            let mut expected = baseline.clone();
            expected.input.speed_kmh = [24., 32.][index / 3];
            for suspension in expected.params.suspension.as_mut().unwrap() {
                suspension.compression_low_n_s_per_m *= scale;
                suspension.compression_high_n_s_per_m *= scale;
                suspension.rebound_low_n_s_per_m *= scale;
                suspension.rebound_high_n_s_per_m *= scale;
            }
            assert_eq!(full::parse(value.to_string().as_bytes()).unwrap(), expected);
        }
        let bad = "/vehicle/damping_scale=1,1.1";
        for bytes in [FULL, Q] {
            assert!(Grid::build(bytes, axes(&[bad]), 2).is_err());
        }
        assert!(
            Grid::build(
                source,
                axes(&[bad, "/vehicle/suspension/0/rebound_low_n_s_per_m=1,5"]),
                4
            )
            .is_err()
        );
        assert!(Grid::build(source, axes(&["/vehicle/damping_scale=-0.2,1"]), 2).is_err());
    }
    #[test]
    fn a_measured_road_is_refused_by_its_kind() {
        let replay = include_bytes!("../../../examples/quarter/replay.json");
        let damper = axes(&["/vehicle/damper_n_s_m=1000,1500"]);
        let error = Grid::build(replay, damper, 2).err().unwrap();
        assert_eq!(error.path.unwrap(), "/road");
        assert_eq!(error.message, "sweeps require raised_cosine");
    }
    #[test]
    fn reject_malformed_stale_or_oversize_grid() {
        for a in [
            "/speed_kmh=NaN",
            "/speed_kmh=0:1:1",
            "/foo=1,",
            "/foo=0:1:70000",
            "bad",
        ] {
            assert!(Axis::parse(a).is_err(), "{a}");
        }
        for a in [
            "/model/id=1",
            "/solver/step_us=0",
            "/speed_kmh=5,900",
            "/vehicle/invalid=42",
        ] {
            assert!(Grid::build(FULL, axes(&[a]), 16).is_err(), "{a}");
        }
        assert!(Grid::build(FULL, axes(&["/speed_kmh=10", "/speed_kmh=15"]), 2).is_err());
        assert!(Grid::build(FULL, axes(&["/speed_kmh=10:20:3"]), 2).is_err());
    }
}
