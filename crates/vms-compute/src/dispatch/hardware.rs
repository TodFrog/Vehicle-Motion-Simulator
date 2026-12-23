//! A device with the kernel of the batch, held under the GPU lease.
use super::{
    Budget, Code, Decision, Failure, Phase, Progress, Result, Timings,
    kernel::Kernel,
    lease::lease,
    options::{Notify, notify_at},
    report::elapsed,
};
use crate::{Batch, Metrics};
use std::fs::File;
use std::thread;
use std::time::{Duration, Instant};

pub(super) struct Hardware {
    kernel: Kernel,
    _lease: File,
}

impl Hardware {
    pub fn start(timings: &mut Timings, batch: &Batch, notify: Notify<'_>) -> Result<Self> {
        notify_at(notify, Phase::Adapter, 0, 1)?;
        let guard = lease()?;
        let start = Instant::now();
        let kernel = Kernel::new(batch).map_err(|e| Failure::new(Code::BackendUnavailable, e));
        timings.device_setup_ms = elapsed(start);
        notify_at(notify, Phase::Adapter, 1, 1)?;
        Ok(Self {
            kernel: kernel?,
            _lease: guard,
        })
    }

    /// Adapter name, graphics API and driver.
    pub fn name(&self) -> &str {
        self.kernel.name()
    }

    pub fn execute(
        &mut self,
        batch: &Batch,
        n: usize,
        budget: Budget,
        phase: Phase,
        timing: &mut Timings,
        notify: Notify<'_>,
    ) -> Result<Vec<Metrics>> {
        let mut last = Instant::now();
        let mut best_per_step = f64::INFINITY;
        let mut previous = 0;
        let mut sleep_credit = 0.;
        let mut submissions = 0;
        let values = self
            .kernel
            .run(batch, n, &mut |done, total| {
                let elapsed_ms = elapsed(last);
                let signal = notify(Progress {
                    phase: phase.id(),
                    done,
                    total,
                });
                if signal == Decision::Cancel {
                    return false;
                }
                if done > previous {
                    submissions += 1;
                    timing.gpu_submissions += 1;
                    timing.max_gpu_interval_ms = timing.max_gpu_interval_ms.max(elapsed_ms);
                    let per_step = elapsed_ms / (done - previous) as f64;
                    // An application that is not rendering still yields if command
                    // latency rises markedly. Never queue the entire sweep at once.
                    let late = submissions > 3 && elapsed_ms > 3. && per_step > best_per_step * 2.5;
                    best_per_step = (best_per_step * 1.02).min(per_step);
                    if done < total {
                        sleep_credit += match budget {
                            Budget::Background => elapsed_ms.min(6.),
                            Budget::Balanced => 0.15 * elapsed_ms.min(6.),
                            Budget::Throughput => 0.,
                        };
                        if signal == Decision::Yield || (late && budget != Budget::Throughput) {
                            sleep_credit += if signal == Decision::Yield { 6. } else { 2. };
                        }
                        if sleep_credit >= 1.0 {
                            let pause = sleep_credit.min(12.);
                            thread::sleep(Duration::from_secs_f64(pause / 1000.));
                            sleep_credit = 0.;
                            timing.yields += 1;
                        }
                    }
                }
                previous = done;
                last = Instant::now();
                true
            })
            .map_err(Failure::gpu)?;
        if values.len() != n {
            return Err(Failure::new(
                Code::GpuExecutionFailed,
                "incomplete GPU readback",
            ));
        }
        Ok(values)
    }
}
