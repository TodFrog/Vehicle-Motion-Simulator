//! The result of one case and its distance from the reference.
//! Peaks always include the initial value and every accepted step.
use crate::quarter;
use serde::Serialize;
use vms_vehicle::idx;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Metrics {
    pub peak_az_mps2: f64,
    pub peak_heave_m: f64,
    pub min_fz_n: f64,
    pub max_compression_m: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_roll_rad: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_pitch_rad: Option<f64>,
    /// A refinement warning, independent of numerical failures or tolerance.
    #[serde(skip_serializing_if = "is_zero")]
    pub intervals_at_limit: u32,
    /// Retained for CPU/GPU endpoint checks. Not a time history.
    #[serde(skip)]
    pub final_state: Vec<f64>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl From<quarter::Outcome> for Metrics {
    fn from(o: quarter::Outcome) -> Self {
        Self {
            peak_az_mps2: o.peak_az_mps2,
            peak_heave_m: o.peak_heave_m,
            min_fz_n: o.min_fz_n,
            max_compression_m: o.max_compression_m,
            intervals_at_limit: 0,
            peak_roll_rad: None,
            peak_pitch_rad: None,
            final_state: o.state.to_vec(),
        }
    }
}

impl From<vms_vehicle::Outcome> for Metrics {
    fn from(o: vms_vehicle::Outcome) -> Self {
        Self {
            peak_az_mps2: o.peak_az_mps2,
            peak_heave_m: o.peak_heave_m,
            min_fz_n: o.min_fz_n,
            max_compression_m: o.max_compression_m,
            intervals_at_limit: o.intervals_at_limit,
            peak_roll_rad: Some(o.peak_roll_rad),
            peak_pitch_rad: Some(o.peak_pitch_rad),
            final_state: o.state.to_vec(),
        }
    }
}

/// Absolute allowances at the end of a run, the same for both models. For
/// usual quarter cars that is about 30 times the error which the step of the
/// f64 reference makes itself, see `docs/compute.md`.
const HEIGHT_M: f64 = 1e-4;
const VELOCITY_MPS: f64 = 0.002;

/// Name and absolute allowance of a final state of the full car from the heave
/// on. The yaw rate and the position have limits of their own.
fn full_state(state: usize) -> (&'static str, f64) {
    match state {
        idx::TIRE_UX.. => ("final tire deflection_m", 1e-5),
        idx::SPIN.. => ("final wheel spin_rad_s", 0.02),
        idx::WHEEL_VZ.. => ("final wheel vertical velocity_mps", VELOCITY_MPS),
        idx::P.. => ("final angular rate_rad_s", 0.002),
        idx::VX.. => ("final velocity_mps", VELOCITY_MPS),
        idx::WHEEL_ANGLE.. => ("final wheel angle_rad", 0.01),
        idx::WHEEL_Z.. => ("final wheel heave_m", HEIGHT_M),
        idx::ROLL.. => ("final body angle_rad", 1e-4),
        _ => ("final heave_m", HEIGHT_M),
    }
}

/// The same for the states of the quarter car, in their order.
const QUARTER_STATE: [(&str, f64); 4] = [
    ("final body_z_m", HEIGHT_M),
    ("final body_vz_mps", VELOCITY_MPS),
    ("final wheel_z_m", HEIGHT_M),
    ("final wheel_vz_mps", VELOCITY_MPS),
];

/// The quantity that uses the largest part of its limit.
#[derive(Clone, Copy, Debug)]
pub struct Worst {
    pub name: &'static str,
    pub cpu: f64,
    pub gpu: f64,
}

/// Mixed absolute and relative engineering guardrails for search, not a
/// vehicle validation claim. Error is measured against this run's CPU f64.
#[derive(Default, Clone, Debug, Serialize)]
pub struct Deviation {
    pub peak_az_mps2: f64,
    pub peak_heave_m: f64,
    pub peak_roll_rad: f64,
    pub peak_pitch_rad: f64,
    pub min_fz_n: f64,
    pub max_compression_m: f64,
    pub final_position_m: f64,
    pub final_yaw_rate_radps: f64,
    pub final_tire_deformation_m: f64,
    /// Body and wheel of the quarter car, `None` for the full car.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_height_m: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_velocity_mps: Option<f64>,
    pub max_scaled_error: f64,
    /// Explains `max_scaled_error`. `None` without a difference or when the
    /// results do not have the same form.
    #[serde(skip)]
    pub worst: Option<Worst>,
}
impl Deviation {
    pub fn between(cpu: &Metrics, gpu: &Metrics) -> Self {
        let mut diff = Self::default();
        let full = cpu.peak_roll_rad.is_some();
        for m in [cpu, gpu] {
            if m.peak_roll_rad.is_some() != full
                || m.peak_pitch_rad.is_some() != full
                || m.final_state.len() != if full { 36 } else { 4 }
                || !m.final_state.iter().all(|x| x.is_finite())
            {
                diff.max_scaled_error = f64::INFINITY;
                return diff;
            }
        }
        let mut delta = |name: &'static str, cpu: f64, gpu: f64, abs_tol: f64, rel_tol: f64| {
            let worst = Some(Worst { name, cpu, gpu });
            if !cpu.is_finite() || !gpu.is_finite() {
                diff.max_scaled_error = f64::INFINITY;
                diff.worst = worst;
                return f64::INFINITY;
            }
            let error = (cpu - gpu).abs();
            let scaled = error / (abs_tol + rel_tol * cpu.abs());
            if scaled > diff.max_scaled_error {
                diff.max_scaled_error = scaled;
                diff.worst = worst;
            }
            error
        };
        macro_rules! peak {
            ($key:ident, $abs_tol:expr) => {
                diff.$key = delta(stringify!($key), cpu.$key, gpu.$key, $abs_tol, 0.005)
            };
        }
        peak!(peak_az_mps2, 0.01);
        peak!(peak_heave_m, 0.0001);
        peak!(min_fz_n, 5.0);
        peak!(max_compression_m, 0.0001);
        let (a, b) = (&cpu.final_state, &gpu.final_state);
        if let (Some(roll), Some(other)) = (cpu.peak_roll_rad, gpu.peak_roll_rad) {
            diff.peak_roll_rad = delta("peak_roll_rad", roll, other, 0.00005, 0.005);
            diff.peak_pitch_rad = delta(
                "peak_pitch_rad",
                cpu.peak_pitch_rad.unwrap_or_default(),
                gpu.peak_pitch_rad.unwrap_or_default(),
                0.00005,
                0.005,
            );
            diff.final_position_m = delta(
                "final position error_m",
                0.,
                (a[idx::X] - b[idx::X]).hypot(a[idx::Y] - b[idx::Y]),
                0.01,
                0.,
            );
            // Remaining endpoint channels, including both relaxation states
            // per wheel. XY and yaw rate have separate guards.
            for i in 2..a.len() {
                if i == idx::R {
                    continue;
                }
                let (name, allowance) = full_state(i);
                let error = delta(name, a[i], b[i], allowance, 0.005);
                if i >= idx::TIRE_UX {
                    diff.final_tire_deformation_m = diff.final_tire_deformation_m.max(error);
                }
            }
            diff.final_yaw_rate_radps =
                delta("final yaw_rate_radps", a[idx::R], b[idx::R], 0.0002, 0.005);
        } else {
            let [body_z, body_vz, wheel_z, wheel_vz] = std::array::from_fn(|i| {
                let (name, allowance) = QUARTER_STATE[i];
                delta(name, a[i], b[i], allowance, 0.005)
            });
            diff.final_height_m = Some(body_z.max(wheel_z));
            diff.final_velocity_mps = Some(body_vz.max(wheel_vz));
        }
        diff
    }
    pub fn within_limits(&self) -> bool {
        self.max_scaled_error <= 1.0
    }
    pub(crate) fn merge(&mut self, other: &Self) {
        if other.max_scaled_error > self.max_scaled_error {
            self.worst = other.worst;
        }
        let larger = |a: Option<f64>, b| a.into_iter().chain(b).reduce(f64::max);
        self.final_height_m = larger(self.final_height_m, other.final_height_m);
        self.final_velocity_mps = larger(self.final_velocity_mps, other.final_velocity_mps);
        macro_rules! merge_fields {
            ($($key:ident),+) => {$(self.$key=self.$key.max(other.$key);)+};
        }
        merge_fields!(
            peak_az_mps2,
            peak_heave_m,
            peak_roll_rad,
            peak_pitch_rad,
            min_fz_n,
            max_compression_m,
            final_position_m,
            final_yaw_rate_radps,
            final_tire_deformation_m,
            max_scaled_error
        );
    }
}
