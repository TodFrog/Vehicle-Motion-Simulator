//! Fixed-parameter steady-state comparison. Measured forces never enter the model.
use super::Case;
use crate::{APP_VERSION, DATA_LIMIT, Error, Result, digest, read_file, write_new};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use vms_vehicle::tire::{LOAD_FLOOR, Model};

const HEADER: [&str; 6] = ["speed_mps", "fz_n", "kappa", "alpha_rad", "fx_n", "fy_n"];

#[derive(Default)]
struct Stats {
    count: u64,
    sum: [f64; 2],
    squared: [f64; 2],
    peak: [f64; 2],
    relative_squared: f64,
}

impl Stats {
    fn add(&mut self, delta: [f64; 2], load: f64) {
        self.count += 1;
        for (i, error) in delta.into_iter().enumerate() {
            self.sum[i] += error;
            self.squared[i] += error * error;
            self.peak[i] = self.peak[i].max(error.abs());
            self.relative_squared += (error / load).powi(2);
        }
    }
    fn report(&self) -> Value {
        let n = self.count as f64;
        let axis = |i: usize| {
            json!({
                "rmse_n": (self.squared[i]/n).sqrt(), "bias_n": self.sum[i]/n,
                "max_abs_n": self.peak[i],
            })
        };
        json!({
            "samples":self.count,"fx":axis(0),"fy":axis(1),
            "vector_rmse_n":((self.squared[0]+self.squared[1])/n).sqrt(),
            "vector_rmse_per_load":(self.relative_squared/n).sqrt()
        })
    }
}

fn invalid(message: impl ToString) -> Error {
    Error::new(2, "INVALID_TIRE_TEST", "tire_compare", message)
}

fn encode(error: impl ToString) -> Error {
    Error::new(6, "IO_ERROR", "tire_compare", error)
}

/// Read forward-speed bench data in wheel axes, with one row per steady state.
/// Repeated measurements keep their weight. Never sort or combine input rows.
pub fn compare(case: &Case, axle: &str, source: &Path, out: Option<&Path>) -> Result<Value> {
    case.validate()?;
    let index = match axle {
        "front" => 0,
        "rear" => 1,
        _ => return Err(invalid("axle must be front or rear")),
    };
    let Model::Transient(tires) = case.params.tire_model() else {
        return Err(invalid(
            "expected vehicle.tire with both axles in full-car-14@1.1.0",
        ));
    };
    let tire = &tires[index];
    let bytes = read_file(source, DATA_LIMIT)?;
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    if !reader.headers().map_err(invalid)?.iter().eq(HEADER) {
        return Err(invalid(format!("expected CSV header {}", HEADER.join(","))));
    }
    let mut writer = out.map(|_| csv::Writer::from_writer(Vec::new()));
    if let Some(w) = &mut writer {
        let extra = ["model_fx_n", "model_fy_n", "delta_fx_n", "delta_fy_n"];
        w.write_record(HEADER.into_iter().chain(extra))
            .map_err(encode)?;
    }
    let min_load = LOAD_FLOOR * tire.nominal_load_n;
    let mut all = Stats::default();
    let mut groups = BTreeMap::<&str, Stats>::new();
    for (i, result) in reader.deserialize::<[f64; 6]>().enumerate() {
        let bad = |reason: &str| invalid(format!("data row {}: {reason}", i + 1));
        let row = result.map_err(|e| bad(&e.to_string()))?;
        let [speed, load, kappa, alpha, fx, fy] = row;
        if !row.iter().all(|v| v.is_finite()) {
            return Err(bad("every value must be finite"));
        }
        if !(1.0..=100.0).contains(&speed) || !(min_load..=1e6).contains(&load) {
            return Err(bad(&format!(
                "expected speed 1..100 m/s and load {min_load}..1000000 N"
            )));
        }
        if !(-1.0..=2.0).contains(&kappa) || alpha.abs() > 1.0 {
            return Err(bad("expected kappa -1..2 and alpha -1..1 rad"));
        }
        if fx.abs().max(fy.abs()) > 1e7 {
            return Err(bad("expected |fx_n|, |fy_n| <= 10000000 N"));
        }
        // Same low-speed normalization as Tire::respond and the component bench.
        let factor = speed / speed.hypot(tire.low_speed_mps);
        let [px, py] =
            tire.steady_force_n(load, case.params.mu, [kappa * factor, alpha.tan() * factor]);
        let delta = [px - fx, py - fy];
        let kind = match (kappa != 0.0, alpha != 0.0) {
            (false, false) => "zero_slip",
            (true, false) => "pure_x",
            (false, true) => "pure_y",
            (true, true) => "combined",
        };
        groups.entry(kind).or_default().add(delta, load);
        all.add(delta, load);
        if let Some(w) = &mut writer {
            w.serialize((
                speed, load, kappa, alpha, fx, fy, px, py, delta[0], delta[1],
            ))
            .map_err(encode)?;
        }
    }
    if all.count == 0 {
        return Err(invalid("at least one measured row is required"));
    }
    let groups: BTreeMap<_, _> = groups
        .into_iter()
        .map(|(name, group)| (name, group.report()))
        .collect();
    let mut report = json!({
        "kind":"tire_comparison","schema_version":"1.0","app_version":APP_VERSION,
        "status":"evaluated","model":case.model(),"plan_hash":case.hash(),"source_sha256":digest(&bytes),
        "axle":axle,"friction_multiplier":case.params.mu,"backend":"cpu","precision":"f64",
        "scope":"steady_wheel_forces","error_sign":"model_minus_measurement",
        "overall":all.report(),"groups":groups
    });
    if let (Some(path), Some(writer)) = (out, writer) {
        let bytes = writer.into_inner().map_err(encode)?;
        write_new(path, &bytes)?;
        report["output"] = json!({"path":path.to_string_lossy(),"sha256":digest(&bytes)});
    }
    Ok(report)
}
