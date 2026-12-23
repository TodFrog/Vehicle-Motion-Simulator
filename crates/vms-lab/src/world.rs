//! Surrounding traffic, virtual object sensors and a sample ACC (CPU, `f64`).
//!
//! The sensors report objects from geometry. They do not produce images,
//! point clouds or radar signals. `docs/virtual-sensors.md` holds the
//! conventions and limits.

mod acc;
mod rig;
mod sensing;
mod traffic;

pub use acc::{Acc, AccOutput};
pub use rig::{Frame, Rig, SensorOutput, TargetState};
pub use sensing::{Detection, Measurement};
pub use traffic::{Brake, LaneChange, Motion, Pose, Rules, Traffic, Waypoint};

use crate::kinds::kinds;
use serde::{Deserialize, Serialize};
use vms_vehicle::Params;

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

kinds! {
    SensorKind: Traits {
        /// Range, azimuth and range rate.
        Radar = "radar", "레이더" => Traits {
            fov_deg: [60., 16.], range_m: 160., period_us: 50_000, delay_us: 60_000,
            noise: Noise { range_m: 0.15, angle_deg: 0.3, range_rate_mps: 0.1, ..Noise::NONE },
            measures: Measures { azimuth: true, elevation: false, range_rate: true },
            acc_rank: Some(0),
        },
        /// Azimuth, elevation and a coarse range.
        Camera = "camera", "카메라" => Traits {
            fov_deg: [60., 36.], range_m: 100., period_us: 40_000, delay_us: 80_000,
            noise: Noise { range_m: 0.1, range_ratio: 0.04, angle_deg: 0.1, ..Noise::NONE },
            measures: Measures { azimuth: true, elevation: true, range_rate: false },
            acc_rank: Some(2),
        },
        /// Range, azimuth and elevation.
        Lidar = "lidar", "라이다" => Traits {
            fov_deg: [360., 40.], range_m: 100., period_us: 100_000, delay_us: 50_000,
            noise: Noise { range_m: 0.03, angle_deg: 0.1, ..Noise::NONE },
            measures: Measures { azimuth: true, elevation: true, range_rate: false },
            acc_rank: Some(1),
        },
        /// Range only.
        Ultrasonic = "ultrasonic", "초음파" => Traits {
            fov_deg: [70., 50.], range_m: 5., period_us: 50_000, delay_us: 20_000,
            noise: Noise { range_m: 0.02, ..Noise::NONE },
            measures: Measures { azimuth: false, elevation: false, range_rate: false },
            acc_rank: None,
        },
    }
}

/// What sets one kind apart. The settings are typical of the kind and
/// synthetic, not those of any product.
struct Traits {
    /// Horizontal and vertical.
    fov_deg: [f64; 2],
    range_m: f64,
    period_us: u32,
    delay_us: u32,
    noise: Noise,
    measures: Measures,
    acc_rank: Option<u8>,
}

/// What a kind measures besides the range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measures {
    pub azimuth: bool,
    pub elevation: bool,
    pub range_rate: bool,
}

impl SensorKind {
    pub const fn measures(self) -> Measures {
        self.row().measures
    }
    /// Order in which an ACC chooses its sensor, the lowest first. `None` for
    /// a kind that sees only a few metres.
    pub const fn acc_rank(self) -> Option<u8> {
        self.row().acc_rank
    }
}

/// One standard deviation of independent Gaussian errors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Noise {
    pub range_m: f64,
    /// Additional range error per metre of range.
    pub range_ratio: f64,
    pub angle_deg: f64,
    pub range_rate_mps: f64,
    /// Chance that a visible object is missing from one capture, 0 to 1.
    pub miss_probability: f64,
}

impl Noise {
    const NONE: Self = Self {
        range_m: 0.,
        range_ratio: 0.,
        angle_deg: 0.,
        range_rate_mps: 0.,
        miss_probability: 0.,
    };
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sensor {
    pub id: String,
    pub kind: SensorKind,
    /// Forward and left of the sprung-mass centre of gravity, and height
    /// above the road at rest.
    pub position_m: [f64; 3],
    /// Positive left.
    pub yaw_deg: f64,
    /// Positive down, as the body pitch.
    pub pitch_deg: f64,
    /// Full angles, centred on the viewing axis.
    pub horizontal_fov_deg: f64,
    pub vertical_fov_deg: f64,
    pub range_m: f64,
    pub period_us: u32,
    /// From capture to delivery.
    pub delay_us: u32,
    #[serde(default)]
    pub noise: Noise,
}

impl Sensor {
    /// With the usual settings of the kind.
    pub fn new(id: &str, kind: SensorKind, position_m: [f64; 3], yaw_deg: f64) -> Self {
        let usual = kind.row();
        let [horizontal_fov_deg, vertical_fov_deg] = usual.fov_deg;
        Self {
            id: id.into(),
            kind,
            position_m,
            yaw_deg,
            pitch_deg: 0.,
            horizontal_fov_deg,
            vertical_fov_deg,
            range_m: usual.range_m,
            period_us: usual.period_us,
            delay_us: usual.delay_us,
            noise: usual.noise,
        }
    }
}

/// Outline of the simulated car relative to its centre of gravity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    /// Front bumper, positive.
    pub front_m: f64,
    /// Rear bumper, negative.
    pub rear_m: f64,
    pub width_m: f64,
    pub height_m: f64,
}

impl Outline {
    pub fn of(params: &Params) -> Self {
        let size = params.vehicle_size();
        let rear_overhang = size.length_m - size.wheelbase_m - size.front_overhang_m;
        Self {
            front_m: params.a_m + size.front_overhang_m,
            rear_m: -(params.b_m + rear_overhang),
            width_m: size.width_m,
            height_m: size.height_m,
        }
    }
}

/// Suggested placement of the first `count` sensors, at most twelve. A larger
/// count keeps the sensors of a smaller one.
pub fn default_sensors(count: usize, params: &Params) -> Vec<Sensor> {
    use SensorKind::{Camera, Lidar, Radar, Ultrasonic};
    let car = Outline::of(params);
    let (front, rear) = (car.front_m, car.rear_m);
    let (side, corner) = (0.45 * car.width_m, 0.3 * car.width_m);
    let roof = car.height_m + 0.1;
    let windshield = 0.4 * params.a_m;
    [
        ("front-radar", Radar, [front, 0., 0.5], 0.),
        (
            "front-camera",
            Camera,
            [windshield, 0., 0.9 * car.height_m],
            0.,
        ),
        ("roof-lidar", Lidar, [0., 0., roof], 0.),
        ("rear-radar", Radar, [rear, 0., 0.5], 180.),
        ("front-left-radar", Radar, [front - 0.2, side, 0.5], 60.),
        ("front-right-radar", Radar, [front - 0.2, -side, 0.5], -60.),
        ("rear-left-radar", Radar, [rear + 0.2, side, 0.5], 120.),
        ("rear-right-radar", Radar, [rear + 0.2, -side, 0.5], -120.),
        (
            "front-left-ultrasonic",
            Ultrasonic,
            [front, corner, 0.5],
            0.,
        ),
        (
            "front-right-ultrasonic",
            Ultrasonic,
            [front, -corner, 0.5],
            0.,
        ),
        (
            "rear-left-ultrasonic",
            Ultrasonic,
            [rear, corner, 0.5],
            180.,
        ),
        (
            "rear-right-ultrasonic",
            Ultrasonic,
            [rear, -corner, 0.5],
            180.,
        ),
    ]
    .into_iter()
    .take(count)
    .map(|(id, kind, position, yaw)| Sensor::new(id, kind, position, yaw))
    .collect()
}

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

impl World {
    pub fn is_empty(&self) -> bool {
        self.sensors.is_empty() && self.traffic.is_empty() && self.acc.is_none()
    }

    /// Errors start with the JSON path of the value inside this object.
    pub fn validate(&self, step_us: u32) -> Result<(), String> {
        if step_us == 0 {
            return Err("step_us must be positive".into());
        }
        if self.sensors.len() > MAX_SENSORS {
            return Err(format!("sensors: at most {MAX_SENSORS}"));
        }
        if self.traffic.len() > MAX_TRAFFIC {
            return Err(format!("traffic: at most {MAX_TRAFFIC}"));
        }
        for (i, s) in self.sensors.iter().enumerate() {
            let at = format!("sensors/{i}");
            check_id(&at, &s.id, self.sensors[..i].iter().map(|s| &s.id))?;
            let n = &s.noise;
            for (name, value, low, high) in [
                ("position_m/0", s.position_m[0], -10., 10.),
                ("position_m/1", s.position_m[1], -3., 3.),
                ("position_m/2", s.position_m[2], 0., 5.),
                ("yaw_deg", s.yaw_deg, -180., 180.),
                ("pitch_deg", s.pitch_deg, -90., 90.),
                ("horizontal_fov_deg", s.horizontal_fov_deg, 0.1, 360.),
                ("vertical_fov_deg", s.vertical_fov_deg, 0.1, 180.),
                ("range_m", s.range_m, 0.1, 500.),
                ("noise/range_m", n.range_m, 0., 10.),
                ("noise/range_ratio", n.range_ratio, 0., 0.5),
                ("noise/angle_deg", n.angle_deg, 0., 10.),
                ("noise/range_rate_mps", n.range_rate_mps, 0., 10.),
                ("noise/miss_probability", n.miss_probability, 0., 1.),
            ] {
                within(&format!("{at}/{name}"), value, low, high)?;
            }
            check_time(&format!("{at}/period_us"), s.period_us, 1, step_us)?;
            check_time(&format!("{at}/delay_us"), s.delay_us, 0, step_us)?;
        }
        let mut names = std::collections::HashMap::new();
        for (i, t) in self.traffic.iter().enumerate() {
            let at = format!("traffic/{i}");
            // Names from other simulators, such as `42` or `flow.0`.
            let length = t.id.chars().count();
            if !(1..=64).contains(&length) || t.id.chars().any(char::is_control) {
                return Err(format!("{at}/id needs 1 to 64 printable characters"));
            }
            if names.insert(t.id.as_str(), i).is_some() {
                return Err(format!("{at}/id repeats {}", t.id));
            }
            t.check(&at)?;
        }
        if let Some(acc) = &self.acc {
            acc.check(&self.sensors, step_us)?;
        }
        Ok(())
    }
}

fn check_id<'a>(
    at: &str,
    id: &str,
    mut earlier: impl Iterator<Item = &'a String>,
) -> Result<(), String> {
    let valid = id.len() <= 48
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !valid {
        return Err(format!("{at}/id must match [a-z][a-z0-9-]{{0,47}}"));
    }
    if earlier.any(|other| other == id) {
        return Err(format!("{at}/id repeats {id}"));
    }
    Ok(())
}

// NaN is outside every range.
fn within(name: &str, value: f64, low: f64, high: f64) -> Result<(), String> {
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!("{name} must be in [{low}, {high}], got {value}"))
    }
}

/// Rounding to the grid would silently change the requested timing.
fn check_time(name: &str, value: u32, low: u32, step_us: u32) -> Result<(), String> {
    if !(low..=1_000_000).contains(&value) {
        return Err(format!("{name} must be in [{low}, 1000000], got {value}"));
    }
    if !value.is_multiple_of(step_us) {
        return Err(format!(
            "{name} must be a multiple of the {step_us} us step, got {value}"
        ));
    }
    Ok(())
}
