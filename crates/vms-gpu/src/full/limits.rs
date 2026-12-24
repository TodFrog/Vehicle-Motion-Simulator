//! Which batches the shader accepts, and how much work one command holds.
use super::{Features, packet, packet::Packet, program::ProgramPacket};
use vms_vehicle::{Input, Params, profile::Profile, validate};

/// Cases in the device buffers at once. The shared profile is uploaded once per run.
pub(super) const TILE: usize = 8192;

/// Work of one command. These are bounds, not latency guarantees.
pub(super) struct Bounds {
    ticks: u32,
    vehicle_steps: u32,
}

impl Bounds {
    pub fn of(cases: &[(Params, Input)], features: Features) -> Self {
        let (ticks, vehicle_steps) = if cases.iter().any(|(p, _)| p.tire_model().deflects()) {
            // A fully refined transient-tire tick takes 64 accepted trials
            // and at most 63 retries. Bound both lane and dispatch work.
            (32, 16_384)
        } else if features.advanced || features.programmed {
            (128, 131_072)
        } else {
            (128, 262_144)
        };
        Self {
            ticks,
            vehicle_steps,
        }
    }

    /// Ticks of one command for a tile of this size. No tick at all would
    /// repeat the command forever.
    pub fn ticks(&self, cases: u32) -> u32 {
        self.ticks.min(self.vehicle_steps / cases).max(1)
    }
}

/// Full-car f32 time stays below the 16 s binade boundary. The dispatch
/// layer requires an independent f64 check of every lane above 10 s.
pub const MAX_FULL_GPU_US: u32 = 15_000_000;

/// Check GPU eligibility without loading a driver, acquiring a device or dispatching work.
pub fn preflight(
    cases: &[(Params, Input)],
    step_us: u32,
    steps: u32,
    profile: Option<&Profile>,
) -> Result<(), String> {
    if let Some(road) = profile
        && road
            .nodes()
            .iter()
            .flatten()
            .any(|&x| x != 0. && !(x as f32).is_normal())
    {
        return Err("GPU profile exceeds normal f32 range. Use CPU f64.".into());
    }
    if cases.is_empty() || steps == 0 {
        return Err("GPU needs nonempty cases and positive steps".into());
    }
    if !(100..=1000).contains(&step_us)
        || steps > 40_000
        || u64::from(step_us) * u64::from(steps) > u64::from(MAX_FULL_GPU_US)
    {
        return Err("GPU f32 supports 100..=1000 us, at most 40000 steps and at most 15 s. Use the CPU f64 path for other valid workloads.".into());
    }
    for (i, (p, u)) in cases.iter().enumerate() {
        validate(p, u, step_us)
            .and_then(|_| packet::check_mass(p))
            .and_then(|_| {
                if let Some(road) = profile {
                    road.validate_step(u.speed_kmh / 3.6, f64::from(step_us) * 1e-6)?;
                }
                Packet::new(p, u, 0.)?;
                if u.controls.program.is_some() {
                    ProgramPacket::new(p, u)?;
                }
                Ok(())
            })
            .map_err(|e| format!("case {i}: {e}"))?;
    }
    Ok(())
}
