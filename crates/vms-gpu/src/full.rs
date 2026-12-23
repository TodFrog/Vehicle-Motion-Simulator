//! The 14-DOF car: up to 8192 cases per tile, a fixed bound for each command.
use crate::{Error, adapter::compute_adapter, error::DeviceErrors};
use std::collections::HashMap;
use std::sync::mpsc;
use vms_vehicle::{Input, Outcome, Params, profile::Profile};
use wgpu::{BufferUsages as Usage, util::DeviceExt};

mod limits;
mod packet;
mod program;
mod record;
use limits::{MAX_CASE_STEPS, MAX_TICKS, TILE};
pub use limits::{MAX_FULL_GPU_US, preflight};
use packet::Packet;
use program::ProgramPacket;
use record::Record;

/// `@workgroup_size` of the shader.
const WORKGROUP: u32 = 64;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    module: wgpu::ShaderModule,
    pipelines: [Option<wgpu::ComputePipeline>; 4],
    name: String,
    errors: DeviceErrors,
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
        let errors = DeviceErrors::watch(&device);
        let module = device.create_shader_module(wgpu::include_wgsl!("full/vehicle.wgsl"));
        let mut gpu = Self {
            device,
            queue,
            module,
            pipelines: [const { None }; 4],
            name,
            errors,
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
        self.errors.check()
    }

    /// Returns results in input order, or no results on cancellation or failure.
    pub fn run(
        &mut self,
        cases: &[(Params, Input)],
        step_us: u32,
        steps: u32,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<Outcome>, Error> {
        self.run_with(cases, step_us, steps, None, progress)
    }

    pub fn run_with(
        &mut self,
        cases: &[(Params, Input)],
        step_us: u32,
        steps: u32,
        profile: Option<&Profile>,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<Outcome>, Error> {
        preflight(cases, step_us, steps, profile)?;
        let total = (cases.len() as u64)
            .checked_mul(steps.into())
            .ok_or("GPU workload too large")?;
        let mut out = Vec::new();
        if !progress(0, total) {
            return Err(Error::Cancelled);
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
                    return Err(Error::Cancelled);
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
