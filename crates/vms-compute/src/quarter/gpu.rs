use super::{Case, Outcome, check_grid};
use vms_engine::Params;
use vms_gpu::{Device, Error, Pace, Progress, Tile};

/// Trajectories per dispatch. Buffers stay near 3 MiB each.
pub(super) const TILE: usize = 65_536;
/// First and shortest command: at most this many vehicle-steps and ticks.
const FLOOR_CASE_STEPS: u32 = 1 << 20;
const FLOOR_TICKS: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Packet {
    suspension: [f32; 4],
    tire: [f32; 4],
    start_whole: u32,
    start_part: f32,
    rate: f32,
    pad: u32,
}

impl Packet {
    /// Takes the case apart without `..`, so that a new parameter does not
    /// compile until the shader gets it.
    pub(super) fn new(case: &Case, step_us: u32) -> Result<Self, String> {
        let Case {
            params,
            // Behind `speed_mps`.
            speed_kmh: _,
            front_distance_m,
            height_m,
            length_m,
        } = case;
        let Params {
            sprung_mass_kg,
            unsprung_mass_kg,
            spring_n_m,
            damper_n_s_m,
            tire_n_m,
        } = params;
        let half_ticks_per_m = 2e6 / (case.speed_mps() * f64::from(step_us));
        // Splitting off the whole part keeps bump timing accurate in long runs.
        let start = front_distance_m * half_ticks_per_m;
        let whole = start.floor();
        Ok(Self {
            suspension: [
                narrow("spring/sprung mass", spring_n_m / sprung_mass_kg)?,
                narrow("damper/sprung mass", damper_n_s_m / sprung_mass_kg)?,
                narrow("spring/unsprung mass", spring_n_m / unsprung_mass_kg)?,
                narrow("damper/unsprung mass", damper_n_s_m / unsprung_mass_kg)?,
            ],
            tire: [
                narrow("tire_n_m", *tire_n_m)?,
                narrow("1/unsprung mass", unsprung_mass_kg.recip())?,
                narrow("static tire load", params.static_tire_load_n())?,
                narrow("height_m", *height_m)?,
            ],
            // The case check bounds the start by 2 * MAX_STEPS.
            start_whole: whole as u32,
            start_part: (start - whole) as f32,
            rate: narrow("bump rate", (length_m * half_ticks_per_m).recip())?,
            pad: 0,
        })
    }
}

/// Rejects values that f32 would turn into infinity, zero or a subnormal.
fn narrow(name: &str, value: f64) -> Result<f32, String> {
    let x = value as f32;
    if x.is_normal() || value == 0.0 {
        Ok(x)
    } else {
        Err(format!("{name} = {value} is outside the f32 GPU range"))
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Record {
    pub state: [f32; 4],
    pub metrics: [f32; 4],
    pub completed: u32,
    pub failed: u32,
    pub pad: [u32; 2],
}

impl vms_gpu::Record for Record {
    type Outcome = Outcome;

    fn decode(&self, steps: u32) -> Result<Outcome, String> {
        let finite = self
            .state
            .iter()
            .chain(&self.metrics)
            .all(|x| x.is_finite());
        if self.failed != 0 || self.completed != steps || !finite {
            return Err(format!(
                "GPU calculation failed at step {} of {steps}",
                self.completed
            ));
        }
        let [az, heave, compression, fz] = self.metrics.map(f64::from);
        Ok(Outcome {
            peak_az_mps2: az,
            peak_heave_m: heave,
            min_fz_n: fz,
            max_compression_m: compression,
            state: self.state.map(f64::from),
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Interval {
    count: u32,
    start: u32,
    end: u32,
    dt: f32,
    half_dt: f32,
    sixth_dt: f32,
    pad: [u32; 2],
}

/// A hardware device with the compiled quarter-car pipeline.
///
/// Use it from a worker thread: [`Gpu::run`] blocks. After a device error every
/// call fails, and a new `Gpu` is needed.
pub struct Gpu {
    device: Device,
    pipeline: wgpu::ComputePipeline,
}

impl Gpu {
    /// Opens a hardware adapter. There is no software fallback.
    pub fn new() -> Result<Self, String> {
        let device = Device::open()?;
        let module = device.shader(wgpu::include_wgsl!("quarter.wgsl"));
        let pipeline = device.compile("quarter-car RK4", &module, &Default::default());
        device.check()?;
        Ok(Self { device, pipeline })
    }

    /// Adapter name and graphics API.
    pub fn name(&self) -> &str {
        self.device.name()
    }

    /// Runs all cases on one time grid and returns results in input order.
    ///
    /// Every case is checked before GPU work starts. Any invalid case or
    /// numerical failure fails the whole call and names the case index.
    ///
    /// `progress` receives completed and total vehicle-steps, first with zero
    /// and then after each finished command. Nothing is queued while it runs,
    /// so it may pause to yield the GPU. Returning `false` gives
    /// [`Error::Cancelled`]. Command length adapts towards 3 ms, which changes
    /// the callback timing but not the results.
    pub fn run(
        &mut self,
        cases: &[Case],
        step_us: u32,
        steps: u32,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<Outcome>, Error> {
        self.device.check()?;
        check_grid(step_us, steps)?;
        if cases.is_empty() {
            return Err("no cases".into());
        }
        let packets = cases
            .iter()
            .enumerate()
            .map(|(i, case)| {
                case.check(step_us, steps)
                    .and_then(|()| Packet::new(case, step_us))
                    .map_err(|e| format!("case {i}: {e}"))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut progress = Progress::start(cases.len(), steps, progress)?;
        let dt_s = f64::from(step_us) / 1e6;
        let mut out = Vec::new();
        for packets in packets.chunks(TILE) {
            let count = packets.len() as u32;
            let tile = Tile {
                pipeline: &self.pipeline,
                cases: &self.device.upload("quarter cases", packets),
                more: &[],
                count,
                steps,
                pace: Pace::Adaptive((FLOOR_CASE_STEPS / count).clamp(1, FLOOR_TICKS)),
                interval: &|ticks| Interval {
                    count,
                    start: ticks.start,
                    end: ticks.end,
                    dt: dt_s as f32,
                    half_dt: (dt_s / 2.0) as f32,
                    sixth_dt: (dt_s / 6.0) as f32,
                    pad: [0; 2],
                },
            };
            tile.run::<Record>(&self.device, &mut progress, &mut out)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
