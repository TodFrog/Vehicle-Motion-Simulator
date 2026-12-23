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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Budget {
    Background,
    #[default]
    Balanced,
    Throughput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Proceed,
    Yield,
    Cancel,
}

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
    phase: &'static str,
    done: u64,
    total: u64,
) -> Result<Decision> {
    let signal = notify(Progress { phase, done, total });
    if signal == Decision::Cancel {
        return Err(Failure::cancelled());
    }
    Ok(signal)
}
