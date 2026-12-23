use super::{Case, Outcome, check_grid};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};
use wgpu::{BufferUsages as Usage, util::DeviceExt};

/// Trajectories per dispatch. Buffers stay near 3 MiB each.
pub(super) const TILE: usize = 65_536;
const WORKGROUP: u32 = 64;
/// First and shortest command: at most this many vehicle-steps and ticks.
const FLOOR_CASE_STEPS: u32 = 1 << 20;
const FLOOR_TICKS: u32 = 1024;
/// Aim below the 5 ms goal. This is a control target, not a guarantee.
const TARGET: Duration = Duration::from_millis(3);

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
    pub(super) fn new(case: &Case, step_us: u32) -> Result<Self, String> {
        let p = &case.params;
        let half_ticks_per_m = 2e6 / (case.speed_mps() * f64::from(step_us));
        // Splitting off the whole part keeps bump timing accurate in long runs.
        let start = case.front_distance_m * half_ticks_per_m;
        let whole = start.floor();
        Ok(Self {
            suspension: [
                narrow("spring/sprung mass", p.spring_n_m / p.sprung_mass_kg)?,
                narrow("damper/sprung mass", p.damper_n_s_m / p.sprung_mass_kg)?,
                narrow("spring/unsprung mass", p.spring_n_m / p.unsprung_mass_kg)?,
                narrow("damper/unsprung mass", p.damper_n_s_m / p.unsprung_mass_kg)?,
            ],
            tire: [
                narrow("tire_n_m", p.tire_n_m)?,
                narrow("1/unsprung mass", p.unsprung_mass_kg.recip())?,
                narrow("static tire load", p.static_tire_load_n())?,
                narrow("height_m", case.height_m)?,
            ],
            // The case check bounds the start by 2 * MAX_STEPS.
            start_whole: whole as u32,
            start_part: (start - whole) as f32,
            rate: narrow("bump rate", (case.length_m * half_ticks_per_m).recip())?,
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

impl Record {
    pub(super) fn decode(&self, steps: u32) -> Result<Outcome, String> {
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

/// Next command length: at most doubles, and shrinks at once when slow.
///
/// The floor matters because `elapsed` includes a submission latency that does
/// not depend on the length. Without it, a latency above the target would
/// shrink small batches to one tick per command.
pub(super) fn next_ticks(ticks: u32, floor: u32, elapsed: Duration) -> u32 {
    let scale = TARGET.as_secs_f64() / elapsed.as_secs_f64().max(1e-6);
    ((f64::from(ticks) * scale.min(2.0)) as u32).max(floor)
}

type Failure = Arc<Mutex<Option<String>>>;

fn record_failure(slot: &Failure, message: String) {
    // Keep the first message: later ones are usually consequences.
    slot.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert(message);
}

/// A hardware device with the compiled quarter-car pipeline.
///
/// Use it from a worker thread: [`Gpu::run`] blocks. After a device error every
/// call fails, and a new `Gpu` is needed.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    name: String,
    failure: Failure,
}

impl Gpu {
    /// Opens a hardware adapter. There is no software fallback.
    pub fn new() -> Result<Self, String> {
        let (adapter, name) = vms_gpu::compute_adapter()?;
        let request = adapter.request_device(&wgpu::DeviceDescriptor::default(), None);
        let (device, queue) = pollster::block_on(request).map_err(|e| e.to_string())?;
        let failure = Failure::default();
        let slot = failure.clone();
        device.on_uncaptured_error(Box::new(move |e| record_failure(&slot, e.to_string())));
        let slot = failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            record_failure(&slot, format!("GPU device lost ({reason:?}): {message}"));
        });
        let module = device.create_shader_module(wgpu::include_wgsl!("quarter.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("quarter-car RK4"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let gpu = Self {
            device,
            queue,
            pipeline,
            name,
            failure,
        };
        gpu.check()?;
        Ok(gpu)
    }

    /// Adapter name and graphics API.
    pub fn name(&self) -> &str {
        &self.name
    }

    fn check(&self) -> Result<(), String> {
        let slot = self.failure.lock().unwrap_or_else(PoisonError::into_inner);
        slot.clone().map_or(Ok(()), Err)
    }

    /// Runs all cases on one time grid and returns results in input order.
    ///
    /// Every case is checked before GPU work starts. Any invalid case or
    /// numerical failure fails the whole call and names the case index.
    ///
    /// `progress` receives completed and total vehicle-steps, first with zero
    /// and then after each finished command. Nothing is queued while it runs,
    /// so it may pause to yield the GPU. Returning `false` gives
    /// `Err("CANCELLED")`. Command length adapts towards 3 ms, which changes
    /// the callback timing but not the results.
    pub fn run(
        &mut self,
        cases: &[Case],
        step_us: u32,
        steps: u32,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<Outcome>, String> {
        self.check()?;
        check_grid(step_us, steps)?;
        if cases.is_empty() {
            return Err("no cases".into());
        }
        let total = (cases.len() as u64)
            .checked_mul(steps.into())
            .ok_or("GPU workload too large")?;
        let packets = cases
            .iter()
            .enumerate()
            .map(|(i, case)| {
                case.check(step_us, steps)
                    .and_then(|()| Packet::new(case, step_us))
                    .map_err(|e| format!("case {i}: {e}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !progress(0, total) {
            return Err("CANCELLED".into());
        }
        let mut out = Vec::with_capacity(cases.len());
        for tile in packets.chunks(TILE) {
            let done = out.len() as u64 * u64::from(steps);
            self.run_tile(tile, step_us, steps, &mut out, &mut |n| {
                progress(done + n, total)
            })?;
        }
        Ok(out)
    }

    fn run_tile(
        &self,
        packets: &[Packet],
        step_us: u32,
        steps: u32,
        out: &mut Vec<Outcome>,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<(), String> {
        let count = packets.len() as u32;
        let bytes =
            size_of_val(packets) as u64 / size_of::<Packet>() as u64 * size_of::<Record>() as u64;
        let input = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("quarter cases"),
                contents: bytemuck::cast_slice(packets),
                usage: Usage::STORAGE,
            });
        let buffer = |label, size, usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let records = buffer("quarter records", bytes, Usage::STORAGE | Usage::COPY_SRC);
        let uniform = buffer(
            "quarter interval",
            size_of::<Interval>() as u64,
            Usage::UNIFORM | Usage::COPY_DST,
        );
        let staging = buffer("quarter readback", bytes, Usage::MAP_READ | Usage::COPY_DST);
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quarter"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: records.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        self.check()?;

        let dt_s = f64::from(step_us) / 1e6;
        let floor = (FLOOR_CASE_STEPS / count).clamp(1, FLOOR_TICKS);
        let mut ticks = floor;
        let mut start = 0;
        while start < steps {
            let end = start + ticks.min(steps - start);
            let interval = Interval {
                count,
                start,
                end,
                dt: dt_s as f32,
                half_dt: (dt_s / 2.0) as f32,
                sixth_dt: (dt_s / 6.0) as f32,
                pad: [0; 2],
            };
            let clock = Instant::now();
            self.queue
                .write_buffer(&uniform, 0, bytemuck::bytes_of(&interval));
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(count.div_ceil(WORKGROUP), 1, 1);
            }
            if end == steps {
                encoder.copy_buffer_to_buffer(&records, 0, &staging, 0, bytes);
            }
            self.queue.submit([encoder.finish()]);
            self.device.poll(wgpu::Maintain::Wait);
            self.check()?;
            // A truncated last interval would only distort the estimate.
            if end - start == ticks {
                ticks = next_ticks(ticks, floor, clock.elapsed());
            }
            start = end;
            if !progress(u64::from(count) * u64::from(end)) {
                return Err("CANCELLED".into());
            }
        }

        let slice = staging.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device.poll(wgpu::Maintain::Wait);
        self.check()?;
        receiver
            .try_recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range();
        for record in bytemuck::cast_slice::<_, Record>(&data) {
            let result = record.decode(steps);
            out.push(result.map_err(|e| format!("case {}: {e}", out.len()))?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
