use super::{Acc, Brake, Traffic, World, default_sensors};
use serde::{Deserialize, Serialize};
use vms_vehicle::Params;

/// Ready-made situations for a car that starts at a given speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Example {
    /// A car ahead at the same constant speed.
    Following,
    /// The car ahead brakes to rest at 5 m/s².
    HardBraking,
    /// A slower car enters the lane from the left.
    CutIn,
}

impl Example {
    pub const ALL: [Self; 3] = [Self::Following, Self::HardBraking, Self::CutIn];

    /// Long enough for the situation to settle.
    pub const fn duration_s(self) -> f64 {
        match self {
            Self::Following => 15.,
            Self::HardBraking | Self::CutIn => 25.,
        }
    }

    /// `sensors` is the number of default sensors. An ACC needs the first one,
    /// so it raises zero to one.
    pub fn world(self, params: &Params, speed_kmh: f64, sensors: usize, acc: bool) -> World {
        let settings = Acc {
            set_speed_kmh: speed_kmh,
            ..Acc::default()
        };
        // Steady following distance of the ACC.
        let gap = settings.standstill_m + settings.time_gap_s * speed_kmh / 3.6;
        let vehicle = match self {
            Self::Following => Traffic::leading("lead", gap, speed_kmh),
            Self::HardBraking => {
                let brake = Brake {
                    start_s: 3.,
                    decel_mps2: 5.,
                    final_speed_kmh: 0.,
                };
                Traffic::braking("lead", gap, speed_kmh, brake)
            }
            Self::CutIn => Traffic::cut_in("cut-in", 0.7 * gap, 3.5, 0.85 * speed_kmh, 2., 3.),
        };
        World {
            seed: 42,
            sensors: default_sensors(sensors.max(usize::from(acc)), params),
            traffic: vec![vehicle],
            acc: acc.then_some(settings),
        }
    }
}
