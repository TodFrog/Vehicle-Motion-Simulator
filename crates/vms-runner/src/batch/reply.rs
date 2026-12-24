//! What a grid and its results look like in JSON.
use super::{
    DAMPING_SCALE, Grid,
    axis::{DAMPERS, position},
};
use crate::{APP_VERSION, Error, Result};
use serde_json::{Value, json};
use vms_compute::{Code, Failure, Report};

impl Grid {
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
