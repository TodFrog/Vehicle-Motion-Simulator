//! The usual places for a sensor on a car.

use super::{Outline, SensorKind};
use crate::kinds::{kinds, parse};
use SensorKind::{Camera, Lidar, Radar, Ultrasonic};
use std::str::FromStr;
use vms_vehicle::Params;

kinds! {
    /// A usual mounting area on the outline of the car. The numbers are rough,
    /// because the outline is a box and not the real body.
    #[derive(Hash)]
    Spot: Side {
        Front = "front", "앞 범퍼 가운데" => Middle,
        FrontLeft = "front-left", "앞 범퍼 왼쪽" => Left,
        FrontRight = "front-right", "앞 범퍼 오른쪽" => Right,
        FrontLeftCorner = "front-left-corner", "앞 왼쪽 모서리" => Left,
        FrontRightCorner = "front-right-corner", "앞 오른쪽 모서리" => Right,
        FrontLeftSide = "front-left-side", "앞 왼쪽 옆면" => Left,
        FrontRightSide = "front-right-side", "앞 오른쪽 옆면" => Right,
        Windshield = "windshield", "앞유리 위" => Middle,
        Roof = "roof", "지붕" => Middle,
        LeftFender = "left-fender", "왼쪽 앞 펜더" => Left,
        RightFender = "right-fender", "오른쪽 앞 펜더" => Right,
        LeftMirror = "left-mirror", "왼쪽 거울" => Left,
        RightMirror = "right-mirror", "오른쪽 거울" => Right,
        LeftPillar = "left-pillar", "왼쪽 문기둥" => Left,
        RightPillar = "right-pillar", "오른쪽 문기둥" => Right,
        RearLeftSide = "rear-left-side", "뒤 왼쪽 옆면" => Left,
        RearRightSide = "rear-right-side", "뒤 오른쪽 옆면" => Right,
        RearLeftCorner = "rear-left-corner", "뒤 왼쪽 모서리" => Left,
        RearRightCorner = "rear-right-corner", "뒤 오른쪽 모서리" => Right,
        RearLeft = "rear-left", "뒤 범퍼 왼쪽" => Left,
        RearRight = "rear-right", "뒤 범퍼 오른쪽" => Right,
        Rear = "rear", "뒤 가운데" => Middle,
    }
}

enum Side {
    Left,
    Middle,
    Right,
}
use Side::{Left, Middle, Right};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mounting {
    /// As `Sensor::position_m`.
    pub position_m: [f64; 3],
    /// Outward, positive left.
    pub yaw_deg: f64,
}

impl Spot {
    /// Cameras at the bumpers sit higher than radars, near the badge in front
    /// and above the licence plate behind.
    pub fn mount(self, params: &Params, kind: SensorKind) -> Mounting {
        let car = Outline::of(params);
        let (front, rear) = (car.front_m, car.rear_m);
        let (width, height) = (car.width_m, car.height_m);
        let wheel = params.wheel_radius_m;
        let camera = match kind {
            Camera => true,
            Radar | Lidar | Ultrasonic => false,
        };
        let nose = if camera { 0.48 * height } else { 0.5 };
        let tail = if camera { 0.6 * height } else { 0.5 };
        // Left side; the right one is its mirror image.
        let (x, y, z, yaw) = match self {
            Self::Front => (front, 0., nose, 0.),
            Self::FrontLeft | Self::FrontRight => (front, 0.3 * width, 0.5, 0.),
            Self::FrontLeftCorner | Self::FrontRightCorner => (front - 0.2, 0.45 * width, 0.5, 60.),
            Self::FrontLeftSide | Self::FrontRightSide => {
                (params.a_m + wheel + 0.1, 0.48 * width, 0.5, 90.)
            }
            Self::Windshield => (0.4 * params.a_m, 0., 0.9 * height, 0.),
            Self::Roof => (0., 0., height + 0.1, 0.),
            Self::LeftFender | Self::RightFender => {
                (params.a_m - wheel - 0.12, 0.5 * width, 0.55 * height, 90.)
            }
            Self::LeftMirror | Self::RightMirror => (
                front - 0.34 * (front - rear),
                0.5 * width + 0.08,
                0.65 * height,
                90.,
            ),
            Self::LeftPillar | Self::RightPillar => {
                (0.5 * (front + rear), 0.47 * width, 0.75 * height, 90.)
            }
            Self::RearLeftSide | Self::RearRightSide => {
                (-params.b_m - wheel - 0.1, 0.48 * width, 0.5, 90.)
            }
            Self::RearLeftCorner | Self::RearRightCorner => (rear + 0.2, 0.45 * width, 0.5, 120.),
            Self::RearLeft | Self::RearRight => (rear, 0.3 * width, 0.5, 180.),
            Self::Rear => (rear, 0., tail, 180.),
        };
        let right = matches!(self.row(), Right);
        Mounting {
            position_m: [x, if right { -y } else { y }, z],
            yaw_deg: if right && yaw < 180. { -yaw } else { yaw },
        }
    }
}

impl FromStr for Spot {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        parse("spot", s, &Self::ALL, Self::id)
    }
}
