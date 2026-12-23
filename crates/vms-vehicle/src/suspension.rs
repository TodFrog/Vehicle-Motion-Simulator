//! Nonlinear suspension of one axle: spring, asymmetric digressive damper,
//! bump and rebound stops and anti-roll bar. See `ADVANCED.md`.

use crate::range::check_ranges;
use serde::{Deserialize, Serialize};

/// Stop compression assumed when bounding stop damping, m.
pub(crate) const STOP_DEPTH: f64 = 0.1;

/// Suspension coefficients of one axle, per wheel and at the wheel. The
/// defaults are synthetic, not measured. Compression is positive and measured
/// from static equilibrium.
///
/// Replaces `Params::spring_n_per_m` and `Params::damper_n_s_per_m`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Suspension {
    pub spring_n_per_m: f64,
    /// Damper slope at low and at high speed, and the speed between them.
    pub compression_low_n_s_per_m: f64,
    pub compression_high_n_s_per_m: f64,
    pub compression_knee_mps: f64,
    pub rebound_low_n_s_per_m: f64,
    pub rebound_high_n_s_per_m: f64,
    pub rebound_knee_mps: f64,
    /// Travel from static equilibrium to first contact with each stop.
    pub bump_gap_m: f64,
    pub rebound_gap_m: f64,
    /// Final stiffness of each stop; zero removes it.
    pub bump_stop_n_per_m: f64,
    pub rebound_stop_n_per_m: f64,
    /// Travel over which a stop builds up its stiffness.
    pub stop_blend_m: f64,
    /// Relative increase of stop force per unit closing speed.
    pub stop_damping_s_per_m: f64,
    /// Wheel force per unit difference of left and right compression.
    pub anti_roll_n_per_m: f64,
}

impl Default for Suspension {
    fn default() -> Self {
        Self {
            spring_n_per_m: 30_000.0,
            compression_low_n_s_per_m: 2_200.0,
            compression_high_n_s_per_m: 900.0,
            compression_knee_mps: 0.15,
            rebound_low_n_s_per_m: 3_600.0,
            rebound_high_n_s_per_m: 1_800.0,
            rebound_knee_mps: 0.15,
            bump_gap_m: 0.07,
            rebound_gap_m: 0.08,
            bump_stop_n_per_m: 200_000.0,
            rebound_stop_n_per_m: 200_000.0,
            stop_blend_m: 0.02,
            stop_damping_s_per_m: 0.3,
            anti_roll_n_per_m: 8_000.0,
        }
    }
}

impl Suspension {
    pub(crate) fn check_ranges(&self, axle: &str) -> Result<(), String> {
        check_ranges! { self, format_args!("{axle} suspension "), Suspension {
            spring_n_per_m: 1_000.0..=1_000_000.0,
            compression_low_n_s_per_m: 0.0..=100_000.0,
            compression_high_n_s_per_m: 0.0..=100_000.0,
            compression_knee_mps: 0.005..=5.0,
            rebound_low_n_s_per_m: 0.0..=100_000.0,
            rebound_high_n_s_per_m: 0.0..=100_000.0,
            rebound_knee_mps: 0.005..=5.0,
            bump_gap_m: 0.0..=0.5,
            rebound_gap_m: 0.0..=0.5,
            bump_stop_n_per_m: 0.0..=5e6,
            rebound_stop_n_per_m: 0.0..=5e6,
            stop_blend_m: 0.001..=0.2,
            stop_damping_s_per_m: 0.0..=10.0,
            anti_roll_n_per_m: 0.0..=1e6,
        } }
    }

    /// Change of the force on the body from static equilibrium, positive up,
    /// without the anti-roll bar.
    pub fn force_n(&self, compression_m: f64, rate_mps: f64) -> f64 {
        self.spring_n_per_m * compression_m
            + self.damper_n(rate_mps)
            + self.stop_n(
                self.bump_stop_n_per_m,
                compression_m - self.bump_gap_m,
                rate_mps,
            )
            - self.stop_n(
                self.rebound_stop_n_per_m,
                -compression_m - self.rebound_gap_m,
                -rate_mps,
            )
    }

    /// Damper force; it has the sign of `rate_mps`.
    pub fn damper_n(&self, rate_mps: f64) -> f64 {
        let (low, high, knee) = if rate_mps >= 0.0 {
            (
                self.compression_low_n_s_per_m,
                self.compression_high_n_s_per_m,
                self.compression_knee_mps,
            )
        } else {
            (
                self.rebound_low_n_s_per_m,
                self.rebound_high_n_s_per_m,
                self.rebound_knee_mps,
            )
        };
        let ratio = rate_mps / knee;
        rate_mps * (high + (low - high) / (1.0 + ratio * ratio).sqrt())
    }

    /// Anti-roll force on the left wheel's side; the right side gets its
    /// negative.
    pub fn anti_roll_n(&self, left_m: f64, right_m: f64) -> f64 {
        self.anti_roll_n_per_m * (left_m - right_m)
    }

    /// Energy stored by one wheel's spring and stops.
    pub fn energy_j(&self, compression_m: f64) -> f64 {
        let w = self.stop_blend_m;
        let stop = |stiffness: f64, depth: f64| {
            let x = depth.max(0.0);
            stiffness * (0.5 * x * x - w * x + w * w * (x / w).ln_1p())
        };
        0.5 * self.spring_n_per_m * compression_m * compression_m
            + stop(self.bump_stop_n_per_m, compression_m - self.bump_gap_m)
            + stop(
                self.rebound_stop_n_per_m,
                -compression_m - self.rebound_gap_m,
            )
    }

    /// Pushing force of a stop, never negative.
    fn stop_n(&self, stiffness: f64, depth_m: f64, closing_mps: f64) -> f64 {
        let x = depth_m.max(0.0);
        let elastic = stiffness * x * x / (x + self.stop_blend_m);
        elastic * (1.0 + self.stop_damping_s_per_m * closing_mps).max(0.0)
    }

    /// Largest elastic slope one wheel can see, anti-roll bar included.
    pub(crate) fn max_stiffness(&self) -> f64 {
        self.spring_n_per_m
            + self.bump_stop_n_per_m.max(self.rebound_stop_n_per_m)
            + 2.0 * self.anti_roll_n_per_m
    }

    /// Largest damping slope, with a stop compressed by `depth_m`.
    pub(crate) fn max_damping(&self, depth_m: f64) -> f64 {
        let stop = self.bump_stop_n_per_m.max(self.rebound_stop_n_per_m) * depth_m * depth_m
            / (depth_m + self.stop_blend_m);
        [
            self.compression_low_n_s_per_m,
            self.compression_high_n_s_per_m,
            self.rebound_low_n_s_per_m,
            self.rebound_high_n_s_per_m,
        ]
        .into_iter()
        .fold(0.0, f64::max)
            + stop * self.stop_damping_s_per_m
    }
}
