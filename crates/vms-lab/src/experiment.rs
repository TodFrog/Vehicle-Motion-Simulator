//! Single CPU/f64 experiment with virtual sensors and optional sampled commands.
//! All scheduling uses simulated integer microseconds. No hardware clock or I/O.

mod record;
mod run;

pub use crate::control::clock::Ecu;
pub use crate::control::driver::{Driver, MAX_DRIVER_SAMPLES, Pedals};
pub use crate::control::path::Tracking;
pub use record::{Frame, Outcome, SensorFrame, Stats, Timing};
pub use run::{simulate, simulate_by};

use crate::control::path;
use crate::world::{Detection, TargetState, Waypoint, World};
use serde::{Deserialize, Serialize};
use vms_runner::full::{Case, Sample};
use vms_vehicle::ports::Commands;

pub const MAX_TARGETS_SHOWN: usize = 4;
pub const MAX_BUFFER_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lab {
    pub world: World,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "provided")]
    pub map: Option<crate::map::Map>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "provided")]
    pub follow_route: Option<crate::map::Route>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "provided")]
    pub ecu: Option<Ecu>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "provided")]
    pub driver: Option<Driver>,
}

// An explicitly configured but missing input is not a request for the base case.
fn provided<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl Lab {
    pub fn target_count(&self) -> usize {
        self.world.traffic.len() + self.map.as_ref().map_or(0, |m| m.obstacles.len())
    }

    /// Detections refer to a stable, session-local index.
    pub fn target_name(&self, index: usize) -> Option<&str> {
        if let Some(t) = self.world.traffic.get(index) {
            return Some(&t.id);
        }
        Some(
            &self
                .map
                .as_ref()?
                .obstacles
                .get(index - self.world.traffic.len())?
                .id,
        )
    }

    pub fn validate(&self, case: &Case) -> Result<(), String> {
        self.estimated_bytes(case).map(|_| ())
    }

    /// Conservative reservation for the result, retained measurements, clock
    /// queue and Rig. Includes allocator allowances, not renderer or JSON text.
    pub fn estimated_bytes(&self, case: &Case) -> Result<usize, String> {
        case.validate().map_err(|e| e.to_string())?;
        self.world
            .validate(case.step_us)
            .map_err(|e| format!("world/{e}"))?;
        if let Some(ecu) = self.ecu {
            if !(1..=1_000_000).contains(&ecu.period_us)
                || !ecu.period_us.is_multiple_of(case.step_us)
            {
                return Err(
                    "ecu/period_us must be in 1..=1000000 and a multiple of step_us".into(),
                );
            }
            if ecu.delay_us > 1_000_000 || !ecu.delay_us.is_multiple_of(case.step_us) {
                return Err("ecu/delay_us must be in 0..=1000000 and a multiple of step_us".into());
            }
            if !(1..=ecu.period_us).contains(&ecu.deadline_us) {
                return Err("ecu/deadline_us must be in 1..=period_us".into());
            }
        }
        if let Some(driver) = &self.driver {
            if self.world.acc.is_some() {
                return Err("driver and world/acc cannot operate together".into());
            }
            driver.validate(case)?;
        }
        let ticks = case.ticks() as usize + 1;
        let traffic = self.target_count();
        if let Some(map) = &self.map {
            map.validate().map_err(|e| format!("map/{e}"))?;
        }
        if self.follow_route.is_some() {
            if self.driver.is_some() {
                return Err(
                    "follow_route and recorded driver steering cannot operate together".into(),
                );
            }
            path::Follower::road(self)?;
        }
        let shown = traffic.min(MAX_TARGETS_SHOWN);
        let mut bytes = ticks
            * (size_of::<Sample>()
                + size_of::<Frame>()
                + shown * size_of::<Option<TargetState>>()
                + self.world.sensors.len() * size_of::<SensorFrame>()
                + 128);
        // Include worst-case command queue, road tables and recording.
        bytes += ticks * 2 * (size_of::<Commands>() + 16) + 16 * 1024 * 1024;
        bytes += self
            .driver
            .as_ref()
            .map_or(0, |d| d.samples.len() * size_of::<Pedals>());
        for target in &self.world.traffic {
            if let crate::world::Motion::Trajectory { points } = &target.motion {
                bytes += 2 * points.len() * size_of::<Waypoint>();
            }
        }
        for s in &self.world.sensors {
            let captures = (case.duration_us / s.period_us + 1) as usize;
            let in_flight = captures.min((s.delay_us / s.period_us + 2) as usize);
            // Every object could be visible in every delivery. Arc slices
            // have exact length. The in-flight Vec can have spare capacity.
            bytes += captures * (64 + traffic * size_of::<Detection>())
                + in_flight * (128 + traffic.max(4).next_power_of_two() * size_of::<Detection>());
        }
        if bytes > MAX_BUFFER_BYTES {
            return Err(format!(
                "world buffer estimate {bytes} exceeds {MAX_BUFFER_BYTES} bytes; reduce duration, sensor rates or traffic"
            ));
        }
        Ok(bytes)
    }
}
