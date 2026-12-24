//! One time grid for all cases of a batch. Each case is one complete trajectory.
use crate::{Metrics, quarter};
use vms_vehicle::{Environment, Input, Method, Params, Stepper, profile::Profile};

pub enum Cases {
    Quarter(Vec<quarter::Case>),
    Full(Vec<(Params, Input)>),
    Profiled(Vec<(Params, Input)>, std::sync::Arc<Profile>),
}

pub struct Batch {
    pub cases: Cases,
    pub step_us: u32,
    pub steps: u32,
}

impl Batch {
    pub(crate) fn profile(&self) -> Option<&Profile> {
        match &self.cases {
            Cases::Profiled(_, road) => Some(road),
            Cases::Quarter(_) | Cases::Full(_) => None,
        }
    }
    pub(crate) fn validate_inputs(&self, gpu: bool) -> Result<(), String> {
        match &self.cases {
            Cases::Quarter(q) => quarter::preflight(q, self.step_us, self.steps, gpu),
            Cases::Full(f) | Cases::Profiled(f, _) if gpu => {
                vms_gpu::preflight(f, self.step_us, self.steps, self.profile())
            }
            Cases::Full(f) | Cases::Profiled(f, _) => {
                f.iter().enumerate().try_for_each(|(i, (p, u))| {
                    vms_vehicle::validate(p, u, self.step_us)
                        .and_then(|_| {
                            if let Some(road) = self.profile() {
                                road.validate_step(
                                    u.speed_kmh / 3.6,
                                    f64::from(self.step_us) * 1e-6,
                                )?;
                            }
                            Ok(())
                        })
                        .map_err(|e| format!("case {i}: {e}"))
                })
            }
        }
    }
    pub fn count(&self) -> usize {
        match &self.cases {
            Cases::Quarter(q) => q.len(),
            Cases::Full(f) | Cases::Profiled(f, _) => f.len(),
        }
    }
    pub fn total_steps(&self) -> u64 {
        self.count() as u64 * u64::from(self.steps)
    }
    pub(crate) fn reference(&self, index: usize) -> Result<Metrics, String> {
        match &self.cases {
            Cases::Quarter(q) => quarter::cpu(&q[index], self.step_us, self.steps).map(Into::into),
            Cases::Full(f) | Cases::Profiled(f, _) => {
                let (p, input) = &f[index];
                vms_vehicle::validate(p, input, self.step_us)?;
                let env = Environment {
                    profile: self.profile(),
                    ..Default::default()
                };
                Stepper::new(p, input, Method::Ros2w, self.step_us)
                    .run(env, self.steps)
                    .map(Into::into)
            }
        }
    }
}
