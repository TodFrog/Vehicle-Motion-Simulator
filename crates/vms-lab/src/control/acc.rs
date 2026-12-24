//! Sample adaptive cruise control. It reads delivered measurements and the
//! speed and yaw rate of its own car, never the true traffic state.

use crate::world::{Measurement, Mount, Outline, Sensor, SensorOutput, check_time, within};
use serde::{Deserialize, Serialize};
use vms_vehicle::ports::Commands;
use vms_vehicle::{GRAVITY, Params, State, idx, powertrain::WHEEL_TORQUE_MAX_NM};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Acc {
    /// Sensor to follow.
    pub sensor: String,
    pub set_speed_kmh: f64,
    pub time_gap_s: f64,
    /// Desired bumper distance at rest.
    pub standstill_m: f64,
    pub max_accel_mps2: f64,
    /// Positive magnitude.
    pub max_decel_mps2: f64,
    pub max_jerk_mps3: f64,
    /// Acceleration per speed error, 1/s.
    pub speed_gain: f64,
    /// Acceleration per distance error, 1/s².
    pub gap_gain: f64,
    /// Acceleration per relative speed, 1/s.
    pub rate_gain: f64,
    pub period_us: u32,
    /// Age since capture after which a measurement is dropped.
    pub timeout_us: u32,
}

impl Default for Acc {
    fn default() -> Self {
        Self {
            sensor: "front-radar".into(),
            set_speed_kmh: 80.,
            time_gap_s: 1.8,
            standstill_m: 4.,
            max_accel_mps2: 1.5,
            max_decel_mps2: 4.,
            max_jerk_mps3: 8.,
            speed_gain: 0.4,
            gap_gain: 0.2,
            rate_gain: 0.8,
            period_us: 20_000,
            timeout_us: 400_000,
        }
    }
}

impl Acc {
    pub(crate) fn check(&self, sensors: &[Sensor], step_us: u32) -> Result<(), String> {
        for (name, value, low, high) in [
            ("set_speed_kmh", self.set_speed_kmh, 0., 250.),
            ("time_gap_s", self.time_gap_s, 0.5, 5.),
            ("standstill_m", self.standstill_m, 1., 20.),
            ("max_accel_mps2", self.max_accel_mps2, 0.1, 4.),
            ("max_decel_mps2", self.max_decel_mps2, 0.1, 8.),
            ("max_jerk_mps3", self.max_jerk_mps3, 0.1, 50.),
            ("speed_gain", self.speed_gain, 0.01, 5.),
            ("gap_gain", self.gap_gain, 0.01, 5.),
            ("rate_gain", self.rate_gain, 0., 5.),
        ] {
            within(format_args!("acc/{name}"), value, low, high)?;
        }
        check_time("acc/period_us", self.period_us, 1, step_us)?;
        check_time("acc/timeout_us", self.timeout_us, 1, step_us)?;
        let Some(sensor) = sensors.iter().find(|s| s.id == self.sensor) else {
            return Err(format!("acc/sensor {:?} is not in sensors", self.sensor));
        };
        if sensor.yaw_deg.abs() > 45. {
            return Err("acc/sensor must point forward, within 45 degrees".into());
        }
        if self.timeout_us < sensor.period_us + sensor.delay_us {
            return Err(
                "acc/timeout_us is shorter than the period plus delay of its sensor".into(),
            );
        }
        Ok(())
    }
}

/// The controller's own estimate, not the truth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct AccOutput {
    pub accel_mps2: f64,
    /// Bumper distance extrapolated to now; `None` without a followed object.
    pub gap_m: Option<f64>,
    pub relative_speed_mps: Option<f64>,
    /// Since the capture of the measurement in use.
    pub age_us: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
struct Track {
    gap: f64,
    rate: f64,
    captured_us: u64,
}

/// The ACC during one run.
#[derive(Clone, Debug)]
pub(crate) struct Controller {
    /// Index of the followed sensor.
    pub sensor: usize,
    track: Option<Track>,
    output: AccOutput,
}

/// Time constant of the relative speed from range differences, s.
const RATE_FILTER_S: f64 = 0.3;

impl Controller {
    /// `None` when its sensor is not in the list.
    pub fn new(acc: &Acc, sensors: &[Sensor]) -> Option<Self> {
        Some(Self {
            sensor: sensors.iter().position(|s| s.id == acc.sensor)?,
            track: None,
            output: AccOutput::default(),
        })
    }

    /// One tick, with the last delivery of its sensor.
    pub fn step(
        &mut self,
        acc: &Acc,
        time_us: u64,
        state: &State,
        sensor: &SensorOutput,
        mount: &Mount,
        car: &Outline,
    ) -> AccOutput {
        if sensor.fresh
            && let Some(captured_us) = sensor.captured_us
        {
            self.receive(
                captured_us,
                sensor.detections.iter().map(|d| d.measurement),
                mount,
                car,
                [state[idx::VX], state[idx::R]],
            );
        }
        if time_us.is_multiple_of(u64::from(acc.period_us)) {
            self.update(acc, time_us, state[idx::VX]);
        }
        self.output
    }

    /// Commands for its last output, see [`torques`].
    pub fn commands(&self, base: Commands, params: &Params, state: &State) -> Commands {
        torques(self.output.accel_mps2, base, params, state)
    }

    /// Keep the nearest delivered object in the expected path.
    fn receive(
        &mut self,
        captured_us: u64,
        measurements: impl Iterator<Item = Measurement>,
        mount: &Mount,
        car: &Outline,
        [speed, yaw_rate]: [f64; 2],
    ) {
        let curvature = if speed > 2. { yaw_rate / speed } else { 0. };
        let nearest = measurements
            .filter_map(|m| {
                let [x, y] = mount.locate(&m);
                let path = 0.5 * curvature * x * x;
                (x > car.front_m - 0.5 && (y - path).abs() < 0.5 * car.width_m + 0.3)
                    .then_some(((x - car.front_m).max(0.), m.range_rate_mps))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        // A single miss keeps the old track until it times out.
        let Some((gap, measured)) = nearest else {
            return;
        };
        let rate = measured.unwrap_or_else(|| {
            self.track.map_or(0., |old| {
                let dt = (captured_us - old.captured_us) as f64 * 1e-6;
                let raw = (gap - old.gap) / dt;
                let jump = gap - (old.gap + old.rate * dt);
                if jump.abs() > 3. + 10. * dt {
                    // Another object: the difference is not a speed.
                    0.
                } else {
                    old.rate + (raw - old.rate) * dt / (dt + RATE_FILTER_S)
                }
            })
        });
        self.track = Some(Track {
            gap,
            rate,
            captured_us,
        });
    }

    fn update(&mut self, acc: &Acc, now_us: u64, speed: f64) {
        let mut wanted = acc.speed_gain * (acc.set_speed_kmh / 3.6 - speed);
        if self
            .track
            .is_some_and(|t| now_us - t.captured_us > u64::from(acc.timeout_us))
        {
            self.track = None;
        }
        let mut output = AccOutput::default();
        if let Some(t) = self.track {
            let age_us = now_us - t.captured_us;
            let gap = (t.gap + t.rate * age_us as f64 * 1e-6).max(0.);
            let error = gap - acc.standstill_m - acc.time_gap_s * speed.max(0.);
            wanted = wanted.min(acc.gap_gain * error + acc.rate_gain * t.rate);
            if t.rate < 0. {
                // Constant deceleration that ends the approach half the
                // standstill distance away.
                let room = (gap - 0.5 * acc.standstill_m).max(0.5);
                let needed = -0.5 * t.rate * t.rate / room;
                if needed < -0.5 * acc.max_decel_mps2 {
                    wanted = wanted.min(needed);
                }
            }
            output.gap_m = Some(gap);
            output.relative_speed_mps = Some(t.rate);
            output.age_us = Some(age_us);
        }
        if speed < 0.2 && wanted <= 0. {
            // Hold the car at rest.
            wanted = wanted.min(-0.5);
        }
        let change = acc.max_jerk_mps3 * f64::from(acc.period_us) * 1e-6;
        let last = self.output.accel_mps2;
        output.accel_mps2 = wanted
            .clamp(-acc.max_decel_mps2, acc.max_accel_mps2)
            .clamp(last - change, last + change);
        self.output = output;
    }
}

/// Wheel torques for an acceleration on a flat road. Steering and any brake
/// of `base` remain; its drive torque is replaced.
fn torques(accel: f64, base: Commands, params: &Params, state: &State) -> Commands {
    let radius = params.wheel_radius_m;
    let mass = params.sprung_mass_kg + 4. * params.unsprung_mass_kg;
    let rotating = 4. * params.wheel_spin_inertia_kg_m2 / (radius * radius);
    let drag = params.aero.map_or(0., |a| a.drag_force_n(state[idx::VX]));
    let torque = ((mass + rotating) * accel - drag) * radius;
    let mut out = Commands {
        drive_nm: [0.; 4],
        ..base
    };
    let axles = |front: f64| {
        [
            0.5 * front,
            0.5 * front,
            0.5 * (1. - front),
            0.5 * (1. - front),
        ]
    };
    if torque > 0. {
        // A driver brake wins over the drive request.
        if base.brake_nm.iter().any(|&b| b > 0.) {
            return out;
        }
        let spin = std::array::from_fn(|i| state[idx::SPIN + i]);
        let powertrain = params.design.map(|d| d.powertrain());
        let share = axles(powertrain.map_or(1., |p| p.front_share));
        let limit = powertrain.map_or([WHEEL_TORQUE_MAX_NM; 4], |p| p.wheel_torque_nm(1., spin));
        out.drive_nm = std::array::from_fn(|i| (share[i] * torque).min(limit[i]));
    } else {
        // Follow the axle loads under this deceleration.
        let wheelbase = params.a_m + params.b_m;
        let front = (params.b_m - accel.min(0.) / GRAVITY * params.cg_height_m) / wheelbase;
        let share = axles(front.clamp(0., 1.));
        out.brake_nm = std::array::from_fn(|i| base.brake_nm[i].max(-share[i] * torque));
    }
    out
}
