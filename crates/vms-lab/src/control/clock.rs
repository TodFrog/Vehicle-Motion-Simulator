//! The clock of the simulated controller: when it computes and when its
//! commands take effect.

use crate::experiment::Stats;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use vms_vehicle::ports::Commands;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ecu {
    pub period_us: u32,
    pub delay_us: u32,
    pub deadline_us: u32,
}

impl Default for Ecu {
    fn default() -> Self {
        Self {
            period_us: 20_000,
            delay_us: 1_000,
            deadline_us: 20_000,
        }
    }
}

#[derive(Default)]
pub(crate) struct Clock {
    pending: VecDeque<(u64, Commands)>,
    pub command: Commands,
    pub source_us: Option<u64>,
}

impl Clock {
    pub fn due(ecu: Option<Ecu>, time_us: u64) -> bool {
        ecu.is_none_or(|e| time_us.is_multiple_of(u64::from(e.period_us)))
    }

    pub fn update(
        &mut self,
        ecu: Option<Ecu>,
        time_us: u64,
        stats: &mut Stats,
        compute: impl FnOnce() -> Result<Commands, String>,
    ) -> Result<bool, String> {
        let due = Self::due(ecu, time_us);
        let delay = ecu.map_or(0, |e| u64::from(e.delay_us));
        if due {
            let command = compute()?;
            stats.computations += 1;
            if ecu.is_some_and(|e| e.delay_us > e.deadline_us) {
                stats.deadline_misses += 1;
            }
            self.pending.push_back((time_us, command));
        }
        // Fixed delay and one issue per period mean at most one arrival.
        if self
            .pending
            .front()
            .is_some_and(|(t, _)| t + delay <= time_us)
        {
            let (from, c) = self.pending.pop_front().expect("due command");
            self.source_us = Some(from);
            self.command = c;
            stats.applications += 1;
        }
        Ok(due)
    }
}
