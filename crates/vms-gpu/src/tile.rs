//! The run of one tile, the same for every kernel: buffers, commands,
//! progress, cancellation and readback.
use crate::{Device, Error};
use bytemuck::Pod;
use std::ops::Range;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use wgpu::BufferUsages as Usage;

/// `@workgroup_size` of every kernel.
pub const WORKGROUP: u32 = 64;

/// What a shader keeps for one case. Its first value is all zeros.
pub trait Record: Pod {
    type Outcome;
    /// Refuses lanes that failed or did not reach the last tick.
    fn decode(&self, steps: u32) -> Result<Self::Outcome, String>;
}

/// Ticks of one command.
#[derive(Clone, Copy, Debug)]
pub enum Pace {
    Fixed(u32),
    /// Starts with this length, which is also the shortest one, and then
    /// follows the time that the commands take.
    Adaptive(u32),
}

/// Counts finished vehicle-steps for the caller, who can stop the run.
pub struct Progress<'a> {
    notify: &'a mut dyn FnMut(u64, u64) -> bool,
    done: u64,
    total: u64,
}

impl<'a> Progress<'a> {
    /// Reports zero steps. `notify` gets finished and total vehicle-steps and
    /// returns `false` to cancel.
    pub fn start(
        cases: usize,
        steps: u32,
        notify: &'a mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Self, Error> {
        let total = (cases as u64)
            .checked_mul(steps.into())
            .ok_or("GPU workload too large")?;
        let mut progress = Self {
            notify,
            done: 0,
            total,
        };
        progress.advance(0)?;
        Ok(progress)
    }

    fn advance(&mut self, vehicle_steps: u64) -> Result<(), Error> {
        self.done += vehicle_steps;
        if (self.notify)(self.done, self.total) {
            Ok(())
        } else {
            Err(Error::Cancelled)
        }
    }
}

/// Cases that advance together.
///
/// Every kernel binds its cases at 0, the records that it updates at 1 and
/// the interval of the command at 2. More read-only buffers follow from 3 on.
pub struct Tile<'a, I> {
    pub pipeline: &'a wgpu::ComputePipeline,
    pub cases: &'a wgpu::Buffer,
    pub more: &'a [&'a wgpu::Buffer],
    pub count: u32,
    pub steps: u32,
    pub pace: Pace,
    /// The interval that the shader reads for these ticks.
    pub interval: &'a dyn Fn(Range<u32>) -> I,
}

impl<I: Pod> Tile<'_, I> {
    /// Runs all ticks and appends the outcomes in case order. An error names
    /// the case by its position in `out`.
    ///
    /// Each command has finished before `progress` hears of it, and nothing is
    /// queued meanwhile, so the callback may pause to yield the GPU.
    pub fn run<R: Record>(
        &self,
        device: &Device,
        progress: &mut Progress,
        out: &mut Vec<R::Outcome>,
    ) -> Result<(), Error> {
        let bytes = u64::from(self.count) * size_of::<R>() as u64;
        let buffer = |label, size, usage| {
            device.raw.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let records = buffer("records", bytes, Usage::STORAGE | Usage::COPY_SRC);
        let uniform = Usage::UNIFORM | Usage::COPY_DST;
        let interval = buffer("interval", size_of::<I>() as u64, uniform);
        let readback = buffer("readback", bytes, Usage::MAP_READ | Usage::COPY_DST);
        let bound = [self.cases, &records, &interval];
        let entries: Vec<_> = (0..)
            .zip(bound.iter().chain(self.more))
            .map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        let group = device.raw.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        device.check()?;

        let (Pace::Fixed(mut ticks) | Pace::Adaptive(mut ticks)) = self.pace;
        let mut start = 0;
        while start < self.steps {
            let end = start + ticks.min(self.steps - start);
            let clock = Instant::now();
            let content = (self.interval)(start..end);
            device
                .queue
                .write_buffer(&interval, 0, bytemuck::bytes_of(&content));
            let mut encoder = device.raw.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(self.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(self.count.div_ceil(WORKGROUP), 1, 1);
            }
            if end == self.steps {
                encoder.copy_buffer_to_buffer(&records, 0, &readback, 0, bytes);
            }
            device.queue.submit([encoder.finish()]);
            device.raw.poll(wgpu::Maintain::Wait);
            device.check()?;
            // A truncated last interval would only distort the estimate.
            if let Pace::Adaptive(floor) = self.pace
                && end - start == ticks
            {
                ticks = next_ticks(ticks, floor, clock.elapsed());
            }
            progress.advance(u64::from(self.count) * u64::from(end - start))?;
            start = end;
            std::thread::yield_now();
        }

        let slice = readback.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device.raw.poll(wgpu::Maintain::Wait);
        device.check()?;
        receiver
            .try_recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let data = slice.get_mapped_range();
        out.try_reserve(self.count as usize)
            .map_err(|e| e.to_string())?;
        for record in bytemuck::cast_slice::<_, R>(&data) {
            let outcome = record.decode(self.steps);
            out.push(outcome.map_err(|e| format!("case {}: {e}", out.len()))?);
        }
        Ok(())
    }
}

/// Aim below the 5 ms goal. This is a control target, not a guarantee.
const TARGET: Duration = Duration::from_millis(3);

/// Next command length: at most doubles, and shrinks at once when slow.
///
/// The floor matters because `elapsed` includes a submission latency that does
/// not depend on the length. Without it, a latency above the target would
/// shrink small batches to one tick per command.
fn next_ticks(ticks: u32, floor: u32, elapsed: Duration) -> u32 {
    let scale = TARGET.as_secs_f64() / elapsed.as_secs_f64().max(1e-6);
    ((f64::from(ticks) * scale.min(2.0)) as u32).max(floor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_length_adapts() {
        let ms = Duration::from_millis;
        assert_eq!(next_ticks(100, 1, Duration::ZERO), 200);
        assert_eq!(next_ticks(100, 1, ms(3)), 100);
        assert_eq!(next_ticks(100, 1, ms(30)), 10);
        assert_eq!(next_ticks(100, 64, ms(30)), 64);
    }

    #[test]
    fn progress_counts_all_tiles_and_can_cancel() {
        let mut seen = Vec::new();
        let mut notify = |done, total| {
            seen.push((done, total));
            done < 6
        };
        let mut progress = Progress::start(4, 3, &mut notify).unwrap();
        progress.advance(3).unwrap();
        assert_eq!(progress.advance(3), Err(Error::Cancelled));
        assert_eq!(seen, [(0, 12), (3, 12), (6, 12)]);
        assert!(matches!(
            Progress::start(1, 1, &mut |_, _| false),
            Err(Error::Cancelled)
        ));
        assert!(matches!(
            Progress::start(usize::MAX, 2, &mut |_, _| true),
            Err(Error::Failed(_))
        ));
    }
}
