//! Independent 14-DOF trajectories in hardware compute. Run on a worker thread.
//! A command finishes before another is issued, providing regular opportunities
//! for cancellation and limiting the amount of queued non-interactive work.
use std::sync::{Arc, Mutex, mpsc};
use vms_vehicle::{Input, Params, check_state, validate};
use wgpu::{BufferUsages as Usage, util::DeviceExt};

mod model;
use model::Packet;

// Work bounds, not latency guarantees. Storage per tile is under 5 MiB.
const TILE: usize = 8192;
const MAX_TICKS: u32 = 128;
const MAX_CASE_STEPS: u32 = 262144;

#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub state: [f64; 28],
    pub peak_heave_m: f64,
    pub peak_roll_rad: f64,
    pub peak_pitch_rad: f64,
    pub peak_az_mps2: f64,
    pub min_fz_n: f64,
    pub max_compression_m: f64,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Record {
    // Position, attitude, wheel heights, wheel angles then respective velocities.
    state: [[f32; 4]; 8],
    peaks: [f32; 4],
    min_fz: f32,
    compression: f32,
    completed: u32,
    failed: u32,
    fractional_motion: [f32; 4],
    fractional_angle: [f32; 4],
}

impl Record {
    fn decode(&self, steps: u32) -> Result<Outcome, String> {
        if self.failed != 0 || self.completed != steps {
            return Err(format!(
                "invalid GPU trajectory at step {} of {steps}",
                self.completed
            ));
        }
        let mut state = [0.; 28];
        let (halves, _) = state.as_chunks_mut::<14>();
        let (packed, _) = self.state.as_chunks::<4>();
        for (dst, src) in halves.iter_mut().zip(packed) {
            for (v, x) in dst.iter_mut().zip(
                src[0][..3]
                    .iter()
                    .chain(&src[1][..3])
                    .chain(&src[2])
                    .chain(&src[3]),
            ) {
                *v = f64::from(*x);
            }
        }
        check_state(&state)?;
        if !self
            .peaks
            .iter()
            .chain([&self.min_fz, &self.compression])
            .all(|x| x.is_finite())
        {
            return Err("non-finite GPU metrics".into());
        }
        let [peak_heave_m, peak_roll_rad, peak_pitch_rad, peak_az_mps2] = self.peaks.map(f64::from);
        Ok(Outcome {
            state,
            peak_heave_m,
            peak_roll_rad,
            peak_pitch_rad,
            peak_az_mps2,
            min_fz_n: self.min_fz.into(),
            max_compression_m: self.compression.into(),
        })
    }
}

/// Use the same adapter policy for both physics profiles. Avoid loading a
/// second driver stack if Vulkan already identifies a discrete compute GPU.
pub fn compute_adapter() -> Result<(wgpu::Adapter, String), String> {
    use wgpu::{Backends, DeviceType, DownlevelFlags};
    let mut integrated = None;
    for backends in [Backends::VULKAN, Backends::DX12 | Backends::METAL] {
        let available = backends & wgpu::Instance::enabled_backend_features();
        if available.is_empty() {
            continue;
        }
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: available,
            ..Default::default()
        });
        for adapter in instance.enumerate_adapters(available) {
            if !adapter
                .get_downlevel_capabilities()
                .flags
                .contains(DownlevelFlags::COMPUTE_SHADERS)
            {
                continue;
            }
            let info = adapter.get_info();
            let driver = format!("{} {}", info.driver, info.driver_info);
            let name = format!("{} ({:?}) {}", info.name, info.backend, driver.trim());
            let candidate = (adapter, name.trim_end().to_owned());
            match info.device_type {
                DeviceType::DiscreteGpu => return Ok(candidate),
                DeviceType::IntegratedGpu if integrated.is_none() => integrated = Some(candidate),
                _ => {}
            }
        }
    }
    integrated.ok_or_else(|| "no hardware compute adapter".into())
}

pub fn adapter_info() -> Result<String, String> {
    compute_adapter().map(|(_, name)| name)
}

/// Check GPU eligibility without loading a driver, acquiring a device or dispatching work.
pub fn preflight(cases: &[(Params, Input)], step_us: u32, steps: u32) -> Result<(), String> {
    if cases.is_empty() || steps == 0 {
        return Err("GPU needs nonempty cases and positive steps".into());
    }
    if !(100..=1000).contains(&step_us)
        || steps > 40_000
        || u64::from(step_us) * u64::from(steps) > 10_000_000
    {
        return Err("GPU f32 supports 100..=1000 us, at most 40000 steps and at most 10 s. Use the CPU f64 path for other valid workloads.".into());
    }
    for (i, (p, u)) in cases.iter().enumerate() {
        validate(p, u, step_us)
            .and_then(|_| model::check_mass(p))
            .map_err(|e| format!("case {i}: {e}"))?;
    }
    Ok(())
}

type Failure = Arc<Mutex<Option<String>>>;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    name: String,
    failure: Failure,
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        let (adapter, name) = compute_adapter()?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
                .map_err(|e| e.to_string())?;
        let failure = Failure::default();
        let f = failure.clone();
        device.on_uncaptured_error(Box::new(move |e| *f.lock().unwrap() = Some(e.to_string())));
        let f = failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            *f.lock().unwrap() = Some(format!("GPU device lost ({reason:?}): {message}"))
        });
        let module = device.create_shader_module(wgpu::include_wgsl!("vehicle.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("14DOF W-method"),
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

    pub fn name(&self) -> &str {
        &self.name
    }

    fn check(&self) -> Result<(), String> {
        match self.failure.lock().unwrap().as_ref() {
            Some(msg) => Err(msg.clone()),
            None => Ok(()),
        }
    }

    /// Returns results in input order, or no results on cancellation or failure.
    pub fn run(
        &mut self,
        cases: &[(Params, Input)],
        step_us: u32,
        steps: u32,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<Outcome>, String> {
        preflight(cases, step_us, steps)?;
        let total = (cases.len() as u64)
            .checked_mul(steps.into())
            .ok_or("GPU workload too large")?;
        let mut out = Vec::new();
        if !progress(0, total) {
            return Err("CANCELLED".into());
        }
        for cases in cases.chunks(TILE) {
            self.check()?;
            let packets = cases
                .iter()
                .map(|(p, u)| Packet::new(p, u))
                .collect::<Result<Vec<_>, String>>()?;
            let count = packets.len() as u32;
            let bytes = u64::from(count) * size_of::<Record>() as u64;
            let input = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cases"),
                    contents: bytemuck::cast_slice(&packets),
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
            let output = buffer("state", bytes, Usage::STORAGE | Usage::COPY_SRC);
            let config = buffer("interval", 16, Usage::UNIFORM | Usage::COPY_DST);
            let staging = buffer("readback", bytes, Usage::MAP_READ | Usage::COPY_DST);
            self.check()?;
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: config.as_entire_binding(),
                    },
                ],
            });
            self.check()?;
            let mut start = 0;
            while start < steps {
                let ticks = (steps - start).min(MAX_TICKS).min(MAX_CASE_STEPS / count);
                let params = [count, start, ticks, step_us];
                self.queue
                    .write_buffer(&config, 0, bytemuck::cast_slice(&params));
                let mut encoder = self.device.create_command_encoder(&Default::default());
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.dispatch_workgroups(count.div_ceil(64), 1, 1);
                }
                start += ticks;
                if start == steps {
                    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, bytes)
                }
                self.queue.submit([encoder.finish()]);
                self.device.poll(wgpu::Maintain::Wait);
                self.check()?;
                let done =
                    (out.len() as u64) * u64::from(steps) + u64::from(count) * u64::from(start);
                if !progress(done, total) {
                    return Err("CANCELLED".into());
                }
                std::thread::yield_now();
            }
            let slice = staging.slice(..);
            let (tx, rx) = mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            self.device.poll(wgpu::Maintain::Wait);
            self.check()?;
            rx.try_recv()
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            {
                let data = slice.get_mapped_range();
                out.try_reserve(cases.len()).map_err(|e| e.to_string())?;
                for rec in bytemuck::cast_slice::<_, Record>(&data) {
                    out.push(
                        rec.decode(steps)
                            .map_err(|e| format!("case {}: {e}", out.len()))?,
                    );
                }
            }
            staging.unmap();
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
