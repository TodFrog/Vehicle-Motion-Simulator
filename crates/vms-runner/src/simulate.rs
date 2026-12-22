use super::{Error, Import, Plan, Result, contract::Road, digest, write_new};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use vms_engine::{State, observe, step_rk4};
use vms_exchange::Trace;

/// Metadata identifies the original bytes without copying external files into the run store.
pub fn describe_trace(data: &Import, t: &Trace) -> Value {
    json!({"source_tool_reported":t.source_tool,"source_version_reported":t.source_version,
        "source_sha256":digest(&data.source),"mapping_sha256":digest(&data.mapping),
        "step_us":t.step_us,"samples":t.samples.len(),"force_observation":t.force_observation,
        "has_body_az":t.samples[0].body_az_mps2.is_some(),"has_tire_fz":t.samples[0].tire_fz_n.is_some()})
}

fn csv_bytes(w: csv::Writer<Vec<u8>>) -> Result<Vec<u8>> {
    w.into_inner().map_err(Error::io)
}

pub fn normalize(data: &Import, out: &Path) -> Result<Value> {
    let trace = data.trace()?;
    let mut w = csv::Writer::from_writer(Vec::new());
    let mut header = vec!["time_s", "road_z_m"];
    if trace.samples[0].body_az_mps2.is_some() {
        header.push("body_az_mps2")
    }
    if trace.samples[0].tire_fz_n.is_some() {
        header.push("tire_fz_n")
    }
    w.write_record(&header).map_err(Error::io)?;
    for (k, s) in trace.samples.iter().enumerate() {
        let mut line = vec![
            (k as f64 * trace.step_us as f64 / 1e6).to_string(),
            s.road_z_m.to_string(),
        ];
        for value in [s.body_az_mps2, s.tire_fz_n].into_iter().flatten() {
            line.push(value.to_string());
        }
        w.write_record(line).map_err(Error::io)?;
    }
    let bytes = csv_bytes(w)?;
    write_new(out, &bytes)?;
    Ok(
        json!({"schema_version":"1.0","kind":"import","status":"normalized","path":out.to_string_lossy(),
        "source":describe_trace(data,&trace),"columns":header,"sha256":digest(&bytes)}),
    )
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Row {
    pub time_s: f64,
    pub road_z_m: f64,
    pub body_z_m: f64,
    pub body_vz_mps: f64,
    pub wheel_z_m: f64,
    pub wheel_vz_mps: f64,
    pub body_az_mps2: f64,
    pub wheel_az_mps2: f64,
    pub susp_compression_m: f64,
    pub tire_fz_n: f64,
}

fn z_road(road: &Road, time_s: f64) -> f64 {
    let Road::RaisedCosine {
        speed_kmh,
        front_distance_m,
        length_m,
        height_m,
    } = road
    else {
        unreachable!()
    };
    let position = (speed_kmh / 3.6 * time_s - front_distance_m) / length_m;
    if (0.0..=1.0).contains(&position) {
        0.5 * height_m * (1.0 - (std::f64::consts::TAU * position).cos())
    } else {
        0.0
    }
}

pub(crate) fn simulate(plan: &Plan) -> Result<(Vec<u8>, Value)> {
    let p = plan.case.vehicle.params();
    let road = &plan.case.road;
    let hold = matches!(road, Road::Sampled { interpolation } if interpolation == "hold");
    let step = plan.case.solver.step_us;
    let dt = step as f64 / 1e6;
    let mut state = State::default();
    let mut w = csv::Writer::from_writer(Vec::new());
    let mut peak = 0.0f64;
    let mut peak_tick = 0;
    let mut peak_fz = p.static_tire_load_n();
    let mut minimum_fz = f64::INFINITY;
    let mut airborne = 0usize;
    for k in 0..=plan.ticks() {
        let time = (k * step) as f64 / 1e6;
        let z = plan
            .trace
            .as_ref()
            .map_or_else(|| z_road(road, time), |t| t.samples[k as usize].road_z_m);
        let err = |e: vms_engine::Error| {
            Error::new(5, "NUMERICAL_FAILURE", "run", format!("step {k}: {e}"))
        };
        // In a communication step the host reads y(t_k) before applying u(t_k).
        // Preserve the input schedule in the CSV, including the final unused sample.
        let observed_road = match &plan.trace {
            Some(trace) if hold && k > 0 => trace.samples[k as usize - 1].road_z_m,
            _ => z,
        };
        let y = observe(&p, &state, observed_road).map_err(err)?;
        if y.body_az_mps2.abs() > peak.abs() || k == 0 {
            peak = y.body_az_mps2;
            peak_tick = k;
            peak_fz = y.tire_fz_n;
        }
        minimum_fz = minimum_fz.min(y.tire_fz_n);
        if y.tire_fz_n == 0.0 {
            airborne += 1;
        }
        let row = Row {
            time_s: time,
            road_z_m: z,
            body_z_m: state.body_z_m,
            body_vz_mps: state.body_vz_mps,
            wheel_z_m: state.wheel_z_m,
            wheel_vz_mps: state.wheel_vz_mps,
            body_az_mps2: y.body_az_mps2,
            wheel_az_mps2: y.wheel_az_mps2,
            susp_compression_m: y.susp_compression_m,
            tire_fz_n: y.tire_fz_n,
        };
        w.serialize(row).map_err(Error::io)?;
        if k == plan.ticks() {
            break;
        }
        let points = if let Some(trace) = &plan.trace {
            let next = trace.samples[k as usize + 1].road_z_m;
            if hold {
                [z; 3]
            } else {
                [z, z.midpoint(next), next]
            }
        } else {
            [
                z,
                z_road(road, time + dt / 2.0),
                z_road(road, ((k + 1) * step) as f64 / 1e6),
            ]
        };
        state = step_rk4(&p, &state, dt, points).map_err(err)?;
    }
    let summary = json!({"peak_abs_body_az_mps2":peak.abs(),"signed_body_az_at_peak_mps2":peak,
        "peak_tick":peak_tick,"peak_time_s":(peak_tick*step) as f64/1e6,
        "tire_fz_at_peak_n":peak_fz,"min_tire_fz_n":minimum_fz,"zero_load_samples":airborne});
    Ok((csv_bytes(w)?, summary))
}

/// Use a scaled norm to avoid overflowing on otherwise finite samples.
#[derive(Default)]
struct Difference {
    norm: f64,
    peak: f64,
    peak_at: f64,
    count: usize,
}
impl Difference {
    fn add(&mut self, a: f64, b: f64, t: f64) -> Result<()> {
        let d = (a - b).abs();
        self.norm = self.norm.hypot(d);
        if !self.norm.is_finite() {
            return Err(Error::new(
                5,
                "NUMERICAL_FAILURE",
                "compare",
                "nonfinite difference",
            ));
        }
        if d > self.peak {
            self.peak = d;
            self.peak_at = t;
        }
        self.count += 1;
        Ok(())
    }
    fn report(&self) -> Value {
        if self.count == 0 {
            return Value::Null;
        }
        json!({"rms":self.norm/(self.count as f64).sqrt(),"max_abs":self.peak,"max_abs_time_s":self.peak_at,"count":self.count})
    }
}

/// No fitting or time alignment. Input agreement and output disagreement are separate questions.
pub(crate) fn differences(bytes: &[u8], reference: &Trace) -> Result<Value> {
    let mut acc = Difference::default();
    let mut force = Difference::default();
    let mut max_road_error = 0.0f64;
    let mut rows = csv::Reader::from_reader(bytes);
    let mut records = rows.deserialize::<Row>();
    for (idx, s) in reference.samples.iter().enumerate() {
        let row = records
            .next()
            .ok_or_else(|| Error::integrity("too few stored samples"))?
            .map_err(Error::integrity)?;
        let time = idx as f64 * reference.step_us as f64 / 1e6;
        if !row.time_s.is_finite() || (row.time_s - time).abs() > 1e-9 {
            return Err(Error::new(
                2,
                "TIME_GRID_MISMATCH",
                "compare",
                format!("time differs at sample {idx}"),
            ));
        }
        let dz = (row.road_z_m - s.road_z_m).abs();
        if !dz.is_finite() || dz > 1e-8 {
            return Err(Error::new(
                2,
                "ROAD_MISMATCH",
                "compare",
                format!("road differs at sample {idx}; check sign, origin and input"),
            ));
        }
        max_road_error = max_road_error.max(dz);
        if let Some(value) = s.body_az_mps2 {
            acc.add(row.body_az_mps2, value, time)?;
        }
        if let Some(value) = s.tire_fz_n {
            force.add(row.tire_fz_n, value, time)?;
        }
    }
    if records.next().is_some() {
        return Err(Error::integrity("extra stored samples"));
    }
    if acc.count == 0 && force.count == 0 {
        return Err(Error::new(
            2,
            "MISSING_SIGNAL",
            "compare",
            "map body_az or tire_fz to compare outputs",
        ));
    }
    Ok(
        json!({"max_abs_road_error_m":max_road_error,"body_az_mps2":acc.report(),"tire_fz_n":force.report()}),
    )
}
