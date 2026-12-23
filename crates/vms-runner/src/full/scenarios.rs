//! Library of synthetic open-loop tests for one vehicle.
//!
//! A scenario replaces only the road, the commands and the case name. Vehicle,
//! speed, duration, step, method and seed stay as the user set them. Command
//! amplitudes follow from the vehicle and speed, see `docs/scenarios.md`. None
//! of these is a certification test.
//!
//! To add one, append an entry to `list::ALL`. The setup runs top to bottom:
//! set the initial grip before the steering, which is limited by it.

mod list;
mod setup;

use super::Case;
use crate::Result;
use setup::Setup;

pub use list::ALL;

/// Number of leading entries that reproduce the original presets.
pub const BASIC: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct Scenario {
    /// Also the case name of the result.
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    /// What is fed to the vehicle.
    pub description: &'static str,
    /// Which result to look at and what it means.
    pub watch: &'static str,
    /// Suggested conditions. [`apply`] does not use them.
    pub speed_kmh: f64,
    pub duration_us: u32,
    setup: for<'a> fn(Setup<'a>) -> Setup<'a>,
}

pub fn find(id: &str) -> Option<&'static Scenario> {
    ALL.iter().find(|s| s.id == id)
}

/// Returns `base` with the road, commands and case name of `scenario`. The
/// caller validates the result. Apply again after changing the vehicle, speed
/// or duration to adapt the amplitudes and the road length to them.
pub fn apply(scenario: &Scenario, base: &Case) -> Result<Case> {
    (scenario.setup)(Setup::new(base)).finish(scenario.id)
}
