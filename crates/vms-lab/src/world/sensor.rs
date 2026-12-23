//! The virtual sensors: their kinds, settings and usual places.

use super::{MAX_SENSORS, Spot};
use crate::kinds::kinds;
use SensorKind::{Camera, Lidar, Radar, Ultrasonic};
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

/// The usual sensors, in the order in which they are added.
const USUAL: [(&str, SensorKind, Spot); MAX_SENSORS] = [
    ("front-radar", Radar, Spot::Front),
    ("front-camera", Camera, Spot::Windshield),
    ("roof-lidar", Lidar, Spot::Roof),
    ("rear-radar", Radar, Spot::Rear),
    ("front-left-radar", Radar, Spot::FrontLeftCorner),
    ("front-right-radar", Radar, Spot::FrontRightCorner),
    ("rear-left-radar", Radar, Spot::RearLeftCorner),
    ("rear-right-radar", Radar, Spot::RearRightCorner),
    ("front-left-ultrasonic", Ultrasonic, Spot::FrontLeft),
    ("front-right-ultrasonic", Ultrasonic, Spot::FrontRight),
    ("rear-left-ultrasonic", Ultrasonic, Spot::RearLeft),
    ("rear-right-ultrasonic", Ultrasonic, Spot::RearRight),
];

/// Suggested placement of the first `count` sensors, at most twelve. A larger
/// count keeps the sensors of a smaller one.
pub fn default_sensors(count: usize, params: &Params) -> Vec<Sensor> {
    let usual = USUAL.into_iter().take(count);
    usual
        .map(|(id, kind, spot)| {
            let m = spot.mount(params, kind);
            // Mirroring a spot that looks ahead gives -0, and files keep the sign.
            Sensor::new(id, kind, m.position_m, m.yaw_deg + 0.)
        })
        .collect()
}
