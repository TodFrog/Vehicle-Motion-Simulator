//! The virtual sensors: their kinds, settings and usual places.

use super::Outline;
use crate::kinds::kinds;
use serde::{Deserialize, Serialize};
use vms_vehicle::Params;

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
