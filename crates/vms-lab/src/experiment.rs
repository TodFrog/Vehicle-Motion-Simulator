//! Single CPU/f64 experiment with virtual sensors and optional sampled commands.
//! All scheduling uses simulated integer microseconds. No hardware clock or I/O.

mod path;
mod record;
pub use path::Tracking;
mod run;

pub use record::{Frame, Outcome, SensorFrame, Stats, Timing};
pub use run::{simulate, simulate_by};

use crate::world::{Detection, TargetState, Waypoint, World};
use serde::{Deserialize, Serialize};
use vms_runner::full::{Case, Sample};
use vms_vehicle::{State, idx, ports::Commands};

pub const MAX_DRIVER_SAMPLES: usize = 40_001;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pedals {
    pub time_s: f64,
    /// Positive left, from -1 to 1.
    pub steering: f64,
    pub throttle: f64,
    pub brake: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Driver {
    pub samples: Vec<Pedals>,
    pub steer_scale_deg: f64,
    pub max_brake_nm: f64,
    pub rear_brake_ratio: f64,
}

impl Default for Driver {
    fn default() -> Self {
        Self {
            samples: Vec::new(),
            steer_scale_deg: 25.,
            max_brake_nm: 1500.,
            rear_brake_ratio: 0.6,
        }
    }
}

impl Driver {
    fn validate(&self, case: &Case) -> Result<(), String> {
        if !(2..=MAX_DRIVER_SAMPLES).contains(&self.samples.len()) {
            return Err(format!(
                "driver/samples needs 2..={MAX_DRIVER_SAMPLES} recorded rows"
            ));
        }
        if case.params.design.is_none() {
            return Err("driver requires a vehicle/design with a powertrain".into());
        }
        if !(0. < self.steer_scale_deg && self.steer_scale_deg <= 45.) {
            return Err("driver/steer_scale_deg must be in (0,45]".into());
        }
        if !(0. < self.max_brake_nm && self.max_brake_nm <= 20_000.) {
            return Err("driver/max_brake_nm must be in (0,20000]".into());
        }
        if !(0.0..=1.).contains(&self.rear_brake_ratio) {
            return Err("driver/rear_brake_ratio must be in [0,1]".into());
        }
        let mut previous = -1.;
        for (i, s) in self.samples.iter().enumerate() {
            if !s.time_s.is_finite() || (i == 0 && s.time_s != 0.) || s.time_s <= previous {
                return Err(format!(
                    "driver/samples/{i}/time_s must start at zero and increase strictly"
                ));
            }
            previous = s.time_s;
            for (name, x, low) in [
                ("steering", s.steering, -1.),
                ("throttle", s.throttle, 0.),
                ("brake", s.brake, 0.),
            ] {
                if !(low..=1.).contains(&x) {
                    return Err(format!("driver/samples/{i}/{name} must be in [{low},1]"));
                }
            }
        }
        if previous < f64::from(case.duration_us) / 1e6 {
            return Err(
                "driver/samples ends before the last simulation tick; extrapolation is disabled"
                    .into(),
            );
        }
        Ok(())
    }

    fn commands(&self, case: &Case, time_us: u64, state: &State) -> Commands {
        // Validation guarantees coverage. Never interpolate from a future sample.
        let n = self
            .samples
            .partition_point(|s| s.time_s <= time_us as f64 / 1e6);
        let s = self.samples[n - 1];
        let steer = (s.steering * self.steer_scale_deg).to_radians();
        let front = s.brake * self.max_brake_nm;
        let rear = front * self.rear_brake_ratio;
        let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
        let power = case
            .params
            .design
            .expect("validated driver vehicle")
            .powertrain();
        Commands {
            steer_rad: [steer, steer, 0., 0.],
            drive_nm: power.wheel_torque_nm(s.throttle, spin),
            brake_nm: [front, front, rear, rear],
        }
    }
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
