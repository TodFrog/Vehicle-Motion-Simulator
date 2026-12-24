//! What the caller asks for, and how it follows and steers a run.
use super::{Failure, Result};
use serde::{Deserialize, Serialize};
use std::thread;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Cpu,
    Gpu,
    #[default]
    Auto,
}

impl Backend {
    pub const ALL: [Self; 3] = [Self::Cpu, Self::Gpu, Self::Auto];

    /// As in commands and results.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Auto => "auto",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Budget {
    Background,
    #[default]
    Balanced,
    Throughput,
}

impl Budget {
    pub const ALL: [Self; 3] = [Self::Background, Self::Balanced, Self::Throughput];

    /// As in commands and results.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Balanced => "balanced",
            Self::Throughput => "throughput",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Proceed,
    Yield,
    Cancel,
}

/// The parts of a run that report progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Adapter,
    PilotCpu,
    PilotGpu,
    Cpu,
    Gpu,
    Recheck,
    BenchmarkCpu,
    BenchmarkGpu,
}

impl Phase {
    /// The text in [`Progress`] and in the progress lines of the command line.
    pub fn id(self) -> &'static str {
        match self {
            Self::Adapter => "adapter",
            Self::PilotCpu => "pilot_cpu",
            Self::PilotGpu => "pilot_gpu",
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Recheck => "recheck",
            Self::BenchmarkCpu => "benchmark_cpu",
            Self::BenchmarkGpu => "benchmark_gpu",
        }
    }
}

/// `phase` is a text because other crates report phases of their own with it.
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
}
pub(super) type Notify<'a> = &'a mut dyn FnMut(Progress) -> Decision;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub backend: Backend,
    pub budget: Budget,
}

pub(super) fn cpu_threads(budget: Budget) -> usize {
    let n = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    match budget {
        Budget::Background => (n / 3).max(1),
        Budget::Balanced => n.saturating_sub(2).max(1),
        Budget::Throughput => n,
    }
}

pub(super) fn notify_at(
    notify: Notify<'_>,
    phase: Phase,
    done: u64,
    total: u64,
) -> Result<Decision> {
    let signal = notify(Progress {
        phase: phase.id(),
        done,
        total,
    });
    if signal == Decision::Cancel {
        return Err(Failure::cancelled());
    }
    Ok(signal)
}
