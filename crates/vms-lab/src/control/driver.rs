//! Recorded steering and pedals.

use serde::{Deserialize, Serialize};
use vms_runner::full::Case;
use vms_vehicle::{State, idx, ports::Commands};

pub const MAX_DRIVER_SAMPLES: usize = 40_001;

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

/// What a recorded row does not fulfil.
pub(crate) enum Wrong {
    /// The first time is not zero, or a later one does not increase.
    Time,
    /// This value is not between `low` and 1.
    Share { name: &'static str, low: f64 },
}

/// The error holds the index of the first wrong row.
pub(crate) fn check_rows(rows: &[Pedals]) -> Result<(), (usize, Wrong)> {
    let mut previous = -1.;
    for (i, row) in rows.iter().enumerate() {
        let time = row.time_s;
        if !time.is_finite() || (i == 0 && time != 0.) || time <= previous {
            return Err((i, Wrong::Time));
        }
        previous = time;
        for (name, share, low) in [
            ("steering", row.steering, -1.),
            ("throttle", row.throttle, 0.),
            ("brake", row.brake, 0.),
        ] {
            if !(low..=1.).contains(&share) {
                return Err((i, Wrong::Share { name, low }));
            }
        }
    }
    Ok(())
}

impl Driver {
    pub(crate) fn check(&self, case: &Case) -> Result<(), String> {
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
        check_rows(&self.samples).map_err(|(i, wrong)| match wrong {
            Wrong::Time => {
                format!("driver/samples/{i}/time_s must start at zero and increase strictly")
            }
            Wrong::Share { name, low } => {
                format!("driver/samples/{i}/{name} must be in [{low},1]")
            }
        })?;
        let end = self.samples[self.samples.len() - 1].time_s;
        if end < f64::from(case.duration_us) / 1e6 {
            return Err(
                "driver/samples ends before the last simulation tick; extrapolation is disabled"
                    .into(),
            );
        }
        Ok(())
    }

    pub(crate) fn commands(&self, case: &Case, time_us: u64, state: &State) -> Commands {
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
