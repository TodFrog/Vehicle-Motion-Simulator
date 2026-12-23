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

impl Ecu {
    pub(crate) fn check(self, step_us: u32) -> Result<(), String> {
        if !(1..=1_000_000).contains(&self.period_us) || !self.period_us.is_multiple_of(step_us) {
            return Err("ecu/period_us must be in 1..=1000000 and a multiple of step_us".into());
        }
        if self.delay_us > 1_000_000 || !self.delay_us.is_multiple_of(step_us) {
            return Err("ecu/delay_us must be in 0..=1000000 and a multiple of step_us".into());
        }
        if !(1..=self.period_us).contains(&self.deadline_us) {
            return Err("ecu/deadline_us must be in 1..=period_us".into());
        }
        Ok(())
    }
}

/// Without an ECU, commands are computed and take effect at every tick.
#[derive(Default)]
pub(crate) struct Clock {
    ecu: Option<Ecu>,
    pending: VecDeque<(u64, Option<Commands>)>,
    /// In effect now, and the tick that it was computed at.
    pub applied: Option<Commands>,
    pub source_us: Option<u64>,
}

impl Clock {
    pub fn new(ecu: Option<Ecu>) -> Self {
        Self {
            ecu,
            // An ECU holds zero until its first commands arrive.
            applied: ecu.map(|_| Commands::default()),
            ..Self::default()
        }
    }

    /// Whether the controller computes at this tick.
    pub fn due(&self, time_us: u64) -> bool {
        let period = self.ecu.map(|e| u64::from(e.period_us));
        period.is_none_or(|period| time_us.is_multiple_of(period))
    }

    /// Sends the decision of the controllers on its way.
    pub fn issue(&mut self, time_us: u64, commands: Option<Commands>, stats: &mut Stats) {
        stats.computations += 1;
        if self.ecu.is_some_and(|e| e.delay_us > e.deadline_us) {
            stats.deadline_misses += 1;
        }
        self.pending.push_back((time_us, commands));
    }

    /// Applies the commands that arrive now. A fixed delay and one issue per
    /// period mean at most one arrival.
    pub fn deliver(&mut self, time_us: u64, stats: &mut Stats) {
        let delay = self.ecu.map_or(0, |e| u64::from(e.delay_us));
        let arrived = |(issued, _): &mut (u64, Option<Commands>)| *issued + delay <= time_us;
        if let Some((issued, commands)) = self.pending.pop_front_if(arrived) {
            self.source_us = Some(issued);
            self.applied = commands;
            stats.applications += 1;
        }
    }
}
