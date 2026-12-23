//! Stateless pedal-to-wheel torque. `CATALOG.md` holds the equations and the
//! fixed-width layout that other backends follow.

use serde::{Deserialize, Serialize};

/// Largest drive torque on one wheel, the bound of `Commands::drive_nm`.
pub const WHEEL_TORQUE_MAX_NM: f64 = 10_000.0;
/// Axle speed below which the power limit no longer raises the torque, rad/s.
pub const SPIN_FLOOR: f64 = 1.0;

/// Torque envelope referred to the wheels, both axles together, after
/// driveline losses. An engine is reduced to its envelope over ideally chosen
/// gears, so there is no gear state, shift delay or speed-dependent inertia.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Powertrain {
    /// Torque limits of the engine and of the motor; zero removes a source.
    pub torque_nm: [f64; 2],
    /// Power limits of the same two sources.
    pub power_w: [f64; 2],
    /// Limit on their sum.
    pub total_power_w: f64,
    /// Torque falls linearly to zero between these wheel speeds.
    pub fade_start_rad_s: f64,
    pub fade_end_rad_s: f64,
    /// Fraction of torque and power sent to the front axle.
    pub front_share: f64,
}

impl Powertrain {
    /// Drive torque per wheel, FL, FR, RL, RR. The differentials are open:
    /// both wheels of an axle get the same torque, at their mean speed.
    /// `pedal` is clamped to 0..=1; a NaN gives NaN, which input checks reject.
    pub fn wheel_torque_nm(&self, pedal: f64, spin_rad_s: [f64; 4]) -> [f64; 4] {
        let pedal = pedal.clamp(0.0, 1.0);
        let axle = |left: f64, right: f64, share: f64| {
            let w = (0.5 * (left + right)).abs().max(SPIN_FLOOR);
            let engine = self.torque_nm[0].min(self.power_w[0] / w);
            let motor = self.torque_nm[1].min(self.power_w[1] / w);
            let fade = ((self.fade_end_rad_s - w) / (self.fade_end_rad_s - self.fade_start_rad_s))
                .clamp(0.0, 1.0);
            let total = (engine + motor).min(self.total_power_w / w) * fade;
            pedal * (0.5 * share * total).min(WHEEL_TORQUE_MAX_NM)
        };
        let [fl, fr, rl, rr] = spin_rad_s;
        let front = axle(fl, fr, self.front_share);
        let rear = axle(rl, rr, 1.0 - self.front_share);
        [front, front, rear, rear]
    }

    /// Eight scalars in the order of `CATALOG.md`, two four-wide vectors.
    pub fn packed(&self) -> [f64; 8] {
        let Self {
            torque_nm,
            power_w,
            total_power_w,
            fade_start_rad_s,
            fade_end_rad_s,
            front_share,
        } = *self;
        [
            torque_nm[0],
            power_w[0],
            torque_nm[1],
            power_w[1],
            total_power_w,
            fade_start_rad_s,
            fade_end_rad_s,
            front_share,
        ]
    }
}
