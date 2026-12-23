//! Independent 14-DOF trajectories in hardware compute. Run on a worker thread.
//! A command finishes before another is issued, providing regular opportunities
//! for cancellation and limiting the amount of queued non-interactive work.
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use vms_vehicle::{Input, Params, State, check_state, profile::Profile, validate};
use wgpu::{BufferUsages as Usage, util::DeviceExt};

mod model;
mod program;
use model::Packet;
use program::ProgramPacket;

// Work bounds, not latency guarantees. The shared profile is uploaded once per run.
const TILE: usize = 8192;
const MAX_TICKS: u32 = 128;
const MAX_CASE_STEPS: u32 = 262144;
/// `@workgroup_size` of the shader.
const WORKGROUP: u32 = 64;

/// Full-car f32 time stays below the 16 s binade boundary. The dispatch
/// layer requires an independent f64 check of every lane above 10 s.
pub const MAX_FULL_GPU_US: u32 = 15_000_000;

#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub state: State,
    /// External ticks with an unresolved split trigger at the finest span.
    pub intervals_at_limit: u32,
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
    state: [[f32; 4]; 10],
    peaks: [f32; 4],
    min_fz: f32,
    compression: f32,
    completed: u32,
    failed: u32,
    fractional_motion: [f32; 4],
    fractional_angle: [f32; 4],
    intervals_at_limit: u32,
    // WGSL rounds the array stride to a 16-byte boundary.
    padding: [u32; 3],
}

impl Record {
    fn decode(&self, steps: u32) -> Result<Outcome, String> {
        if self.failed != 0 || self.completed != steps || self.intervals_at_limit > steps {
            let reason = match self.failed {
                2 => "wheel travel exceeds road profile spacing",
                3 => "damped suspension stop depth exceeds 0.10 m",
                _ => "invalid or incomplete state",
            };
            return Err(format!(
                "invalid GPU trajectory at step {} of {steps}: {reason}",
                self.completed
            ));
        }
        let mut state = [0.; 36];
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
        for (v, x) in state[28..].iter_mut().zip(self.state[8..].iter().flatten()) {
            *v = f64::from(*x);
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
            intervals_at_limit: self.intervals_at_limit,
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
    preflight_with(cases, step_us, steps, None)
}

pub fn preflight_with(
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
            .and_then(|_| model::check_mass(p))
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

type Failure = Arc<Mutex<Option<String>>>;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    module: wgpu::ShaderModule,
    pipelines: [Option<wgpu::ComputePipeline>; 4],
    name: String,
    failure: Failure,
}

#[derive(Clone, Copy)]
struct Features {
    advanced: bool,
    programmed: bool,
}

impl Features {
    fn for_cases(cases: &[(Params, Input)]) -> Self {
        Self {
            advanced: cases
                .iter()
                .any(|(p, _)| p.tire.is_some() || p.suspension.is_some()),
            programmed: cases.iter().any(|(_, u)| u.controls.program.is_some()),
        }
    }

    fn key(self) -> usize {
        usize::from(self.advanced) + 2 * usize::from(self.programmed)
    }

    /// One value for every `override` of the shader.
    fn constants(self) -> HashMap<String, f64> {
        use vms_vehicle::powertrain::{SPIN_FLOOR, WHEEL_TORQUE_MAX_NM};
        [
            ("ADVANCED", f64::from(self.advanced)),
            ("PROGRAMMED", f64::from(self.programmed)),
            ("SPIN_FLOOR", SPIN_FLOOR),
            ("TORQUE_CAP", WHEEL_TORQUE_MAX_NM),
            ("SUBDIVISIONS", f64::from(vms_vehicle::MAX_SUBDIVISIONS)),
        ]
        .map(|(name, value)| (name.to_owned(), value))
        .into()
    }
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        Self::new_for(&[])
    }

    /// Compile the requested model as part of setup so pilot timings do
    /// not scale a one-time shader compilation by the batch size.
    pub fn new_for(cases: &[(Params, Input)]) -> Result<Self, String> {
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
        let mut gpu = Self {
            device,
            queue,
            module,
            pipelines: [const { None }; 4],
            name,
            failure,
        };
        let features = Features::for_cases(cases);
        gpu.pipelines[features.key()] = Some(gpu.compile(features));
        gpu.check()?;
        Ok(gpu)
    }

    fn compile(&self, features: Features) -> wgpu::ComputePipeline {
        self.device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("14DOF W-method"),
                layout: None,
                module: &self.module,
                entry_point: Some("main"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &features.constants(),
                    ..Default::default()
                },
                cache: None,
            })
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
        self.run_with(cases, step_us, steps, None, progress)
    }

    pub fn run_with(
        &mut self,
        cases: &[(Params, Input)],
        step_us: u32,
        steps: u32,
        profile: Option<&Profile>,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<Outcome>, String> {
        preflight_with(cases, step_us, steps, profile)?;
        let total = (cases.len() as u64)
            .checked_mul(steps.into())
            .ok_or("GPU workload too large")?;
        let mut out = Vec::new();
        if !progress(0, total) {
            return Err("CANCELLED".into());
        }
        // Specialize the common brush/linear batch to reduce register pressure.
        let features = Features::for_cases(cases);
        let key = features.key();
        if self.pipelines[key].is_none() {
            self.pipelines[key] = Some(self.compile(features));
            self.check()?;
        }
        let pipeline = self.pipelines[key].as_ref().unwrap();
        // Non-profile batches still need a valid binding for the shader.
        let nodes: Vec<[f32; 4]> = match profile {
            Some(road) => road
                .nodes()
                .iter()
                .map(|node| node.map(|x| x as f32))
                .collect(),
            None => vec![[0.; 4]],
        };
        let road = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("left and right Hermite road"),
                contents: bytemuck::cast_slice(&nodes),
                usage: Usage::STORAGE,
            });
        let spacing = profile.map_or(0., |r| r.spacing_m() as f32);
        // A fully refined transient-tire tick takes 64 accepted trials
        // and at most 63 retries. Bound both lane and dispatch work.
        let (max_ticks, max_work) = if cases.iter().any(|(p, _)| p.tire.is_some()) {
            (32, 16384)
        } else if features.advanced || features.programmed {
            (MAX_TICKS, MAX_CASE_STEPS / 2)
        } else {
            (MAX_TICKS, MAX_CASE_STEPS)
        };
        for cases in cases.chunks(TILE) {
            self.check()?;
            let packets = cases
                .iter()
                .map(|(p, u)| Packet::new(p, u, spacing))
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
            // A disabled program never reads binding 4. Alias the read-only
            // base packet in that case to avoid a dummy allocation or upload.
            let programs = if features.programmed {
                let data = cases
                    .iter()
                    .map(|(p, u)| ProgramPacket::new(p, u))
                    .collect::<Result<Vec<_>, String>>()?;
                Some(
                    self.device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("control programs"),
                            contents: bytemuck::cast_slice(&data),
                            usage: Usage::STORAGE,
                        }),
                )
            } else {
                None
            };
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
                layout: &pipeline.get_bind_group_layout(0),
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
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: road.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: programs.as_ref().unwrap_or(&input).as_entire_binding(),
                    },
                ],
            });
            self.check()?;
            let mut start = 0;
            while start < steps {
                let ticks = (steps - start).min(max_ticks).min(max_work / count);
                let params = [count, start, ticks, step_us];
                self.queue
                    .write_buffer(&config, 0, bytemuck::cast_slice(&params));
                let mut encoder = self.device.create_command_encoder(&Default::default());
                {
                    let mut pass = encoder.begin_compute_pass(&Default::default());
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.dispatch_workgroups(count.div_ceil(WORKGROUP), 1, 1);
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
