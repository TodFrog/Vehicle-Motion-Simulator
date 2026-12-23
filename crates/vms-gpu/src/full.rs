//! The 14-DOF car: up to 8192 cases per tile, a fixed bound for each command.
use crate::{Device, Error, Pace, Progress, Tile};
use std::collections::HashMap;
use vms_vehicle::{Input, Outcome, Params, profile::Profile, tire::Model};

mod limits;
mod packet;
mod program;
mod record;
use limits::{Bounds, TILE};
pub use limits::{MAX_FULL_GPU_US, preflight};
use packet::Packet;
use program::ProgramPacket;
use record::Record;

pub struct Gpu {
    device: Device,
    module: wgpu::ShaderModule,
    pipelines: [Option<wgpu::ComputePipeline>; 4],
}

#[derive(Clone, Copy)]
struct Features {
    advanced: bool,
    programmed: bool,
}

impl Features {
    fn for_cases(cases: &[(Params, Input)]) -> Self {
        Self {
            advanced: cases.iter().any(|(p, _)| match p.tire_model() {
                Model::Brush(_) => p.suspension.is_some(),
                Model::Transient(_) => true,
            }),
            programmed: cases.iter().any(|(_, u)| u.controls.program.is_some()),
        }
    }

    fn key(self) -> usize {
        usize::from(self.advanced) + 2 * usize::from(self.programmed)
    }

    /// One value for every `override` of the shader.
    fn constants(self) -> HashMap<String, f64> {
        use vms_vehicle::{
            bound,
            powertrain::{SPIN_FLOOR, WHEEL_TORQUE_MAX_NM},
            split,
            suspension::STOP_DEPTH,
            tire::SMALL_SLIP,
        };
        [
            ("ADVANCED", f64::from(self.advanced)),
            ("PROGRAMMED", f64::from(self.programmed)),
            ("SPIN_FLOOR", SPIN_FLOOR),
            ("TORQUE_CAP", WHEEL_TORQUE_MAX_NM),
            ("SUBDIVISIONS", f64::from(vms_vehicle::MAX_SUBDIVISIONS)),
            ("MAX_HEAVE", bound::HEAVE),
            ("MAX_TILT", bound::TILT),
            ("MAX_WHEEL_HEAVE", bound::WHEEL_HEAVE),
            ("MAX_SPEED", bound::SPEED),
            ("MAX_HEAVE_SPEED", bound::HEAVE_SPEED),
            ("MAX_RATE", bound::RATE),
            ("MAX_WHEEL_HEAVE_SPEED", bound::WHEEL_HEAVE_SPEED),
            ("MAX_SPIN", bound::SPIN),
            ("MAX_TIRE", bound::TIRE),
            ("STOP_DEPTH", STOP_DEPTH),
            ("SMALL_SLIP", SMALL_SLIP),
            ("SPLIT_STIFF", split::STIFF),
            ("SPLIT_CHANGE", split::CHANGE),
            ("SPLIT_COUPLING", split::COUPLING),
            ("SPLIT_SLOPE", split::SLOPE),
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
        let device = Device::open()?;
        let module = device.shader(wgpu::include_wgsl!("full/vehicle.wgsl"));
        let mut gpu = Self {
            device,
            module,
            pipelines: [const { None }; 4],
        };
        let features = Features::for_cases(cases);
        gpu.pipelines[features.key()] = Some(gpu.compile(features));
        gpu.device.check()?;
        Ok(gpu)
    }

    fn compile(&self, features: Features) -> wgpu::ComputePipeline {
        self.device
            .compile("14DOF W-method", &self.module, &features.constants())
    }

    pub fn name(&self) -> &str {
        self.device.name()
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
        let mut progress = Progress::start(cases.len(), steps, progress)?;
        // Specialize the common brush/linear batch to reduce register pressure.
        let features = Features::for_cases(cases);
        let key = features.key();
        if self.pipelines[key].is_none() {
            self.pipelines[key] = Some(self.compile(features));
            self.device.check()?;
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
        let road = self.device.upload("left and right Hermite road", &nodes);
        let spacing = profile.map_or(0., |r| r.spacing_m() as f32);
        let bounds = Bounds::of(cases, features);
        let mut out = Vec::new();
        for cases in cases.chunks(TILE) {
            self.device.check()?;
            let packets = cases
                .iter()
                .map(|(p, u)| Packet::new(p, u, spacing))
                .collect::<Result<Vec<_>, String>>()?;
            let count = packets.len() as u32;
            let input = self.device.upload("cases", &packets);
            // A disabled program never reads binding 4. Alias the read-only
            // base packet in that case to avoid a dummy allocation or upload.
            let programs = if features.programmed {
                let data = cases
                    .iter()
                    .map(|(p, u)| ProgramPacket::new(p, u))
                    .collect::<Result<Vec<_>, String>>()?;
                Some(self.device.upload("control programs", &data))
            } else {
                None
            };
            let tile = Tile {
                pipeline,
                cases: &input,
                more: &[&road, programs.as_ref().unwrap_or(&input)],
                count,
                steps,
                pace: Pace::Fixed(bounds.ticks(count)),
                interval: &|ticks| [count, ticks.start, ticks.end - ticks.start, step_us],
            };
            tile.run::<Record>(&self.device, &mut progress, &mut out)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
