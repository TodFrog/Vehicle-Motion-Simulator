//! Quarter-car batches over a single raised-cosine bump: a sequential f64 CPU
//! reference and an f32 GPU version of the same equations.
//!
//! Both start at static equilibrium, use classical RK4 with road heights at
//! `t`, `t + dt/2` and `t + dt`, and include every tick `0..=steps` in the
//! peaks. The sampling is that of the quarter-car case runner, and so are the
//! input limits, except that `height_m = 0` (flat road) is accepted here.
//!
//! Tradeoffs and limits:
//! - The GPU integrates in f32. Treat it as a screening tool and confirm
//!   selected cases with [`cpu`]. Rounding noise grows relative to the
//!   per-tick increments as the step gets shorter.
//! - Peaks are sampled at ticks, not interpolated between them.
//! - A case is one GPU invocation, so small batches are usually faster on the
//!   CPU. Transfer and waiting time must be part of any comparison.
//! - Only per-case metrics and the final state are returned, no time histories.
//! - Model limits (no bump stops, friction or tire enveloping) are those of
//!   [`vms_engine`].

mod gpu;
#[cfg(test)]
mod tests;

pub use gpu::Gpu;
use vms_engine::{Params, State, Stepper};

/// Largest accepted tick count. Half-tick indices then fit easily in an `i32`.
pub const MAX_STEPS: u32 = 1 << 24;
const MAX_STEP_US: u32 = 10_000;

/// One vehicle and one bump. The bump starts `front_distance_m` ahead.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    pub params: Params,
    pub speed_kmh: f64,
    pub front_distance_m: f64,
    pub height_m: f64,
    pub length_m: f64,
}

/// Peaks are absolute values over all ticks. `state` is the final body height,
/// body velocity, wheel height and wheel velocity, relative to equilibrium.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Outcome {
    pub peak_az_mps2: f64,
    pub peak_heave_m: f64,
    pub min_fz_n: f64,
    pub max_compression_m: f64,
    pub state: [f64; 4],
}

fn check_grid(step_us: u32, steps: u32) -> Result<(), String> {
    if !(1..=MAX_STEP_US).contains(&step_us) {
        return Err(format!("step_us must be 1..={MAX_STEP_US}, got {step_us}"));
    }
    if !(1..=MAX_STEPS).contains(&steps) {
        return Err(format!("steps must be 1..={MAX_STEPS}, got {steps}"));
    }
    Ok(())
}

pub(crate) fn preflight(cases: &[Case], step_us: u32, steps: u32, gpu: bool) -> Result<(), String> {
    check_grid(step_us, steps)?;
    for (i, case) in cases.iter().enumerate() {
        case.check(step_us, steps)
            .map_err(|e| format!("case {i}: {e}"))?;
        if gpu {
            gpu::Packet::new(case, step_us).map_err(|e| format!("case {i}: {e}"))?;
        }
    }
    Ok(())
}

impl Case {
    fn speed_mps(&self) -> f64 {
        self.speed_kmh / 3.6
    }

    fn check(&self, step_us: u32, steps: u32) -> Result<(), String> {
        let dt_s = f64::from(step_us) / 1e6;
        let limit_s = self.params.max_stable_dt_s().map_err(|e| e.to_string())?;
        if dt_s > limit_s {
            return Err(vms_engine::Error::UnstableTimeStep { dt_s, limit_s }.to_string());
        }
        for (name, value, zero_allowed) in [
            ("speed_kmh", self.speed_kmh, false),
            ("length_m", self.length_m, false),
            ("height_m", self.height_m, true),
            ("front_distance_m", self.front_distance_m, true),
        ] {
            if !value.is_finite() || value < 0.0 || (value == 0.0 && !zero_allowed) {
                return Err(format!("invalid {name}: {value}"));
            }
        }
        let travel_m = self.speed_mps() * (u64::from(steps) * u64::from(step_us)) as f64 / 1e6;
        if !travel_m.is_finite() || travel_m <= self.front_distance_m {
            return Err(format!(
                "simulation covers {travel_m} m and must reach the bump at {} m",
                self.front_distance_m
            ));
        }
        if self.length_m / self.speed_mps() < 4.0 * dt_s {
            return Err("use at least four steps per bump length".into());
        }
        Ok(())
    }

    fn road_m(&self, time_s: f64) -> f64 {
        let position = (self.speed_mps() * time_s - self.front_distance_m) / self.length_m;
        if (0.0..=1.0).contains(&position) {
            0.5 * self.height_m * (1.0 - (std::f64::consts::TAU * position).cos())
        } else {
            0.0
        }
    }
}

/// Runs one case in f64 on the calling thread using the engine's [`Stepper`].
///
/// Parameters and stability are checked before the first step. State, road and
/// results are checked on every step. It is scalar code without SIMD batching.
pub fn cpu(case: &Case, step_us: u32, steps: u32) -> Result<Outcome, String> {
    check_grid(step_us, steps)?;
    case.check(step_us, steps)?;
    let dt_s = f64::from(step_us) / 1e6;
    let stepper = Stepper::new(&case.params, dt_s).map_err(|e| e.to_string())?;
    let time_s = |k: u32| (u64::from(k) * u64::from(step_us)) as f64 / 1e6;
    let mut state = State::default();
    let mut road = case.road_m(0.0);
    let mut out = Outcome {
        peak_az_mps2: 0.0,
        peak_heave_m: 0.0,
        min_fz_n: f64::INFINITY,
        max_compression_m: 0.0,
        state: [0.0; 4],
    };
    for k in 0..=steps {
        let failed = |e: vms_engine::Error| format!("step {k}: {e}");
        let y = stepper.observe(&state, road).map_err(failed)?;
        out.peak_az_mps2 = out.peak_az_mps2.max(y.body_az_mps2.abs());
        out.peak_heave_m = out.peak_heave_m.max(state.body_z_m.abs());
        out.min_fz_n = out.min_fz_n.min(y.tire_fz_n);
        out.max_compression_m = out.max_compression_m.max(y.susp_compression_m.abs());
        if k < steps {
            let middle = case.road_m(time_s(k) + dt_s / 2.0);
            let next = case.road_m(time_s(k + 1));
            state = stepper.step(&state, [road, middle, next]).map_err(failed)?;
            road = next;
        }
    }
    out.state = [
        state.body_z_m,
        state.body_vz_mps,
        state.wheel_z_m,
        state.wheel_vz_mps,
    ];
    Ok(out)
}

#[cfg(test)]
mod stepper_tests {
    use super::*;
    use std::time::Instant;
    use vms_engine::{observe, step_rk4};

    /// The loop of [`cpu`] with the engine calls that revalidate every step.
    fn revalidating(case: &Case, step_us: u32, steps: u32) -> Result<Outcome, String> {
        check_grid(step_us, steps)?;
        case.check(step_us, steps)?;
        let dt_s = f64::from(step_us) / 1e6;
        let time_s = |k: u32| (u64::from(k) * u64::from(step_us)) as f64 / 1e6;
        let mut s = State::default();
        let (mut az, mut heave, mut fz, mut compression) = (0.0f64, 0.0f64, f64::INFINITY, 0.0f64);
        for k in 0..=steps {
            let failed = |e: vms_engine::Error| format!("step {k}: {e}");
            let road = case.road_m(time_s(k));
            let y = observe(&case.params, &s, road).map_err(failed)?;
            az = az.max(y.body_az_mps2.abs());
            heave = heave.max(s.body_z_m.abs());
            fz = fz.min(y.tire_fz_n);
            compression = compression.max(y.susp_compression_m.abs());
            if k < steps {
                let middle = case.road_m(time_s(k) + dt_s / 2.0);
                let next = case.road_m(time_s(k + 1));
                s = step_rk4(&case.params, &s, dt_s, [road, middle, next]).map_err(failed)?;
            }
        }
        Ok(Outcome {
            peak_az_mps2: az,
            peak_heave_m: heave,
            min_fz_n: fz,
            max_compression_m: compression,
            state: [s.body_z_m, s.body_vz_mps, s.wheel_z_m, s.wheel_vz_mps],
        })
    }

    #[test]
    fn prepared_steps_match_revalidating_calls() {
        let base = Case {
            params: Params::default(),
            speed_kmh: 30.0,
            front_distance_m: 2.0,
            height_m: 0.02,
            length_m: 1.0,
        };
        let mut bad_params = base;
        bad_params.params.tire_n_m = f64::NAN;
        let mut stiff = base;
        stiff.params.tire_n_m = 4e6;
        let cases = [
            base,
            Case {
                height_m: 0.0,
                ..base
            },
            Case {
                height_m: 0.1,
                speed_kmh: 70.0,
                ..base
            },
            // Accepted input that overflows while running.
            Case {
                height_m: 1e305,
                ..base
            },
            bad_params,
            stiff,
            Case {
                length_m: 0.0,
                ..base
            },
            Case {
                speed_kmh: f64::NAN,
                ..base
            },
        ];
        let mut errors = Vec::new();
        for (step_us, steps) in [
            (1000, 3000),
            (125, 20_000),
            (10_000, 500),
            (0, 10),
            (1000, 0),
        ] {
            for case in &cases {
                let expected = revalidating(case, step_us, steps);
                let actual = cpu(case, step_us, steps);
                // Debug output of f64 is exact.
                assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
                errors.extend(actual.err());
            }
        }
        assert!(
            errors
                .iter()
                .any(|e| e.starts_with("step ") && e.contains("non-finite"))
        );
        assert!(errors.iter().any(|e| e.contains("stability")));
    }

    #[test]
    #[ignore = "prints CPU timings"]
    fn prepared_step_timing() {
        let case = Case {
            params: Params::default(),
            speed_kmh: 30.0,
            front_distance_m: 2.0,
            height_m: 0.02,
            length_m: 1.0,
        };
        for _ in 0..3 {
            for (name, run) in [
                ("revalidating", revalidating as fn(&Case, u32, u32) -> _),
                ("prepared", cpu),
            ] {
                let clock = Instant::now();
                std::hint::black_box(run(std::hint::black_box(&case), 1000, 2_000_000).unwrap());
                eprintln!(
                    "{name}: {:.1} ns/step",
                    clock.elapsed().as_nanos() as f64 / 2e6
                );
            }
        }
    }
}
