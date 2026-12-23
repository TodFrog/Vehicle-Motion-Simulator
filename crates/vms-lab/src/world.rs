//! Surrounding traffic, virtual object sensors and a sample ACC (CPU, `f64`).
//!
//! The sensors report objects from geometry. They do not produce images,
//! point clouds or radar signals. `docs/virtual-sensors.md` holds the
//! conventions and limits.

mod check;
mod example;
mod outline;
mod rig;
mod sensing;
mod sensor;
mod spot;
mod traffic;

pub use crate::control::acc::{Acc, AccOutput};
pub(crate) use check::{check_time, within};
pub use example::Example;
pub use outline::Outline;
pub use rig::{Frame, Rig, SensorOutput, TargetState};
pub(crate) use sensing::Mount;
pub use sensing::{Detection, Measurement};
pub use sensor::{Measures, Noise, Sensor, SensorKind, default_sensors};
pub use spot::{Mounting, Spot};
pub use traffic::{Brake, LaneChange, Motion, Pose, Rules, Traffic, Waypoint};

use serde::{Deserialize, Serialize};

pub const MAX_SENSORS: usize = 12;
pub const MAX_TRAFFIC: usize = 16;
/// Per vehicle.
pub const MAX_WAYPOINTS: usize = 20_000;

/// Everything around the simulated car. The default is empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct World {
    /// Seed of the measurement noise and random misses.
    pub seed: u64,
    pub sensors: Vec<Sensor>,
    pub traffic: Vec<Traffic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acc: Option<Acc>,
}

impl World {
    pub fn is_empty(&self) -> bool {
        self.sensors.is_empty() && self.traffic.is_empty() && self.acc.is_none()
    }
}
