//! Named sensor layouts and edits of single sensors, for every interface.
//!
//! A layout becomes ordinary entries of `World::sensors`, so files keep their
//! format. The reference layouts follow the sensor kinds and mounting areas of
//! public owner's manuals; `docs/sensor-layouts.md` separates that from
//! assumptions.

mod acc;
mod edit;

pub use crate::world::{Mounting, Spot};
pub use acc::{best_for_acc, follow, suits_acc};
pub use edit::{Change, add, apply, edit, fresh, mirrored, place, remove, with_kind};

use crate::kinds::{find, unknown};
use crate::world::{MAX_SENSORS, Outline, Sensor, SensorKind, default_sensors};
use SensorKind::{Camera, Radar, Ultrasonic};
use serde::Serialize;
use std::str::FromStr;
use vms_vehicle::Params;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// [`default_sensors`], unchanged for old experiments.
    General,
    /// The earlier model with three cameras at the windshield. The current
    /// manual of the 2024 and later model states two.
    TeslaModel3,
    /// Seven exterior cameras of the current manual.
    TeslaModel3Current,
    /// The same with the optional camera at the front bumper.
    TeslaModel3CurrentBumper,
    /// Sensors for driving on a road.
    HyundaiIoniq5Drive,
    /// The same with four wide cameras.
    HyundaiIoniq5Around,
    /// Only the ultrasonic sensors.
    HyundaiIoniq5Parking,
}

/// Where a layout comes from, in Korean for display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Info {
    /// Model, years and market of the document.
    pub vehicle: &'static str,
    pub document: &'static str,
    /// Empty for a layout of this project.
    pub url: &'static str,
    /// Stated or drawn in the document.
    pub confirmed: &'static str,
    /// Chosen by this project.
    pub assumed: &'static str,
    /// Known differences from the vehicle.
    pub left_out: &'static str,
}

const ASSUMED: &str =
    "설치 위치의 수치, 방향, 시야각, 거리, 주기, 지연, 잡음은 이 프로젝트가 정한 가정값입니다.";
const MODEL_3: &str = "테슬라 Model 3 현행, 미국 사양";
const MODEL_3_DOCUMENT: &str = "테슬라 공식 웹 매뉴얼, Model 3 Owner's Manual (미국 영어)";
const MODEL_3_URL: &str = "https://www.tesla.com/ownersmanual/model3/en_us/GUID-682FF4A7-D083-4C95-925A-5EE3752F4865.html";
const IONIQ_5: &str = "현대 IONIQ 5, 2025년형 미국 사양";
const IONIQ_5_DOCUMENT: &str = "현대자동차 공식 웹 매뉴얼, Driver assistance system sensors";
const IONIQ_5_URL: &str =
    "https://ownersmanual.hyundai.com/full_webhelp/NE1a/2025/en_US/id3f7396667ec.html";

impl Layout {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::TeslaModel3Current,
        Self::TeslaModel3CurrentBumper,
        Self::TeslaModel3,
        Self::HyundaiIoniq5Drive,
        Self::HyundaiIoniq5Around,
        Self::HyundaiIoniq5Parking,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::TeslaModel3 => "tesla-model-3",
            Self::TeslaModel3Current => "tesla-model-3-current",
            Self::TeslaModel3CurrentBumper => "tesla-model-3-current-bumper",
            Self::HyundaiIoniq5Drive => "hyundai-ioniq-5-drive",
            Self::HyundaiIoniq5Around => "hyundai-ioniq-5-around",
            Self::HyundaiIoniq5Parking => "hyundai-ioniq-5-parking",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::General => "일반 배치",
            Self::TeslaModel3 => "테슬라 모델 3 구형 참고",
            Self::TeslaModel3Current => "테슬라 모델 3 현행 참고",
            Self::TeslaModel3CurrentBumper => "모델 3 현행 참고, 앞 범퍼 추가",
            Self::HyundaiIoniq5Drive => "아이오닉 5 참고, 주행",
            Self::HyundaiIoniq5Around => "아이오닉 5 참고, 주변 보기",
            Self::HyundaiIoniq5Parking => "아이오닉 5 참고, 주차",
        }
    }

    pub const fn info(self) -> Info {
        match self {
            Self::General => Info {
                vehicle: "특정 차종 없음",
                document: "이 프로젝트의 합성 배치",
                url: "",
                confirmed: "",
                assumed: "모든 값이 합성값입니다.",
                left_out: "",
            },
            Self::TeslaModel3 => Info {
                vehicle: "테슬라 Model 3 구형, 앞유리 카메라가 3개인 사양",
                document: "테슬라 Owner's Manual의 Cameras, 2024년 4월판 (미국 도로교통안전국 공개본)",
                url: "https://static.nhtsa.gov/odi/tsbs/2024/MC-10253666-9999.pdf",
                confirmed: "외부 카메라 8개: 앞유리 3개, 좌우 문기둥 2개, 좌우 앞 펜더 2개, 뒤 번호판 위 1개",
                assumed: ASSUMED,
                left_out: "장착 차량에만 있는 레이더와 초음파, 실내 카메라는 넣지 않았습니다. 현행 사양은 앞유리 카메라가 2개이므로 현행 참고 배치를 쓰세요.",
            },
            Self::TeslaModel3Current => Info {
                vehicle: MODEL_3,
                document: MODEL_3_DOCUMENT,
                url: MODEL_3_URL,
                confirmed: "외부 카메라 7개: 앞유리 2개, 좌우 문기둥 2개, 좌우 앞 펜더 2개, 뒤 번호판 위 1개",
                assumed: ASSUMED,
                left_out: "선택 사양인 앞 범퍼 카메라를 뺐습니다. 실내 카메라, 레이더, 초음파도 넣지 않았습니다. 연식과 지역에 따라 다를 수 있습니다.",
            },
            Self::TeslaModel3CurrentBumper => Info {
                vehicle: MODEL_3,
                document: MODEL_3_DOCUMENT,
                url: MODEL_3_URL,
                confirmed: "외부 카메라 7개(앞유리 2개, 좌우 문기둥 2개, 좌우 앞 펜더 2개, 뒤 번호판 위 1개)와 선택 사양인 앞 범퍼 카메라 1개",
                assumed: ASSUMED,
                left_out: "앞 범퍼 카메라는 장착 차량에만 있습니다. 실내 카메라, 레이더, 초음파는 넣지 않았습니다. 연식과 지역에 따라 다를 수 있습니다.",
            },
            Self::HyundaiIoniq5Drive => Info {
                vehicle: IONIQ_5,
                document: IONIQ_5_DOCUMENT,
                url: IONIQ_5_URL,
                confirmed: "앞유리 카메라 1개, 앞 레이더 1개, 앞 모서리 레이더 2개, 뒤 모서리 레이더 2개",
                assumed: ASSUMED,
                left_out: "광각 카메라 4개와 초음파 12개를 뺐습니다. 모서리 레이더는 사양에 따라 없을 수 있습니다.",
            },
            Self::HyundaiIoniq5Around => Info {
                vehicle: IONIQ_5,
                document: IONIQ_5_DOCUMENT,
                url: IONIQ_5_URL,
                confirmed: "주행용 센서 6개와 광각 카메라 4개(앞, 좌우 거울, 뒤)",
                assumed: ASSUMED,
                left_out: "센서 수 한도 때문에 초음파 12개를 뺐습니다. 사양에 따라 없는 센서가 있을 수 있습니다.",
            },
            Self::HyundaiIoniq5Parking => Info {
                vehicle: IONIQ_5,
                document: IONIQ_5_DOCUMENT,
                url: IONIQ_5_URL,
                confirmed: "초음파 12개: 앞 4개, 앞 옆면 2개, 뒤 옆면 2개, 뒤 4개",
                assumed: ASSUMED,
                left_out: "센서 수 한도 때문에 카메라와 레이더를 뺐습니다. 사양에 따라 없는 센서가 있을 수 있습니다.",
            },
        }
    }

    /// At most [`MAX_SENSORS`], scaled to the outline of the simulated car.
    pub fn sensors(self, params: &Params) -> Vec<Sensor> {
        let at = |id: &str, kind, spot: Spot| {
            let m = spot.mount(params, kind);
            Sensor::new(id, kind, m.position_m, m.yaw_deg)
        };
        let view = |mut s: Sensor, yaw: f64, pitch: f64, fov: [f64; 2], range: f64| {
            s.yaw_deg = yaw;
            s.pitch_deg = pitch;
            [s.horizontal_fov_deg, s.vertical_fov_deg] = fov;
            s.range_m = range;
            s
        };
        match self {
            Self::General => default_sensors(MAX_SENSORS, params),
            Self::TeslaModel3 | Self::TeslaModel3Current | Self::TeslaModel3CurrentBumper => {
                let front = |id: &str, y: f64, fov: [f64; 2], range: f64| {
                    let mut s = at(id, Camera, Spot::Windshield);
                    s.position_m[1] = y;
                    view(s, 0., 0., fov, range)
                };
                let side =
                    |id: &str, spot, yaw| view(at(id, Camera, spot), yaw, 0., [90., 60.], 80.);
                let earlier = self == Self::TeslaModel3;
                let mut all = vec![
                    front(
                        "front-camera",
                        if earlier { 0. } else { -0.04 },
                        [60., 36.],
                        120.,
                    ),
                    front(
                        "front-wide-camera",
                        if earlier { 0.06 } else { 0.04 },
                        [120., 60.],
                        60.,
                    ),
                ];
                if earlier {
                    all.push(front("front-narrow-camera", -0.06, [30., 20.], 200.));
                }
                all.extend([
                    side("left-pillar-camera", Spot::LeftPillar, 60.),
                    side("right-pillar-camera", Spot::RightPillar, -60.),
                    side("left-fender-camera", Spot::LeftFender, 145.),
                    side("right-fender-camera", Spot::RightFender, -145.),
                    view(
                        at("rear-camera", Camera, Spot::Rear),
                        180.,
                        5.,
                        [120., 70.],
                        50.,
                    ),
                ]);
                if self == Self::TeslaModel3CurrentBumper {
                    let bumper = at("front-bumper-camera", Camera, Spot::Front);
                    all.push(view(bumper, 0., 5., [150., 80.], 30.));
                }
                all
            }
            Self::HyundaiIoniq5Drive | Self::HyundaiIoniq5Around => {
                let mut all = vec![
                    at("front-radar", Radar, Spot::Front),
                    at("front-camera", Camera, Spot::Windshield),
                ];
                for (id, spot) in [
                    ("front-left-radar", Spot::FrontLeftCorner),
                    ("front-right-radar", Spot::FrontRightCorner),
                    ("rear-left-radar", Spot::RearLeftCorner),
                    ("rear-right-radar", Spot::RearRightCorner),
                ] {
                    let s = at(id, Radar, spot);
                    let yaw = s.yaw_deg;
                    all.push(view(s, yaw, 0., [120., 16.], 80.));
                }
                if self == Self::HyundaiIoniq5Around {
                    for (id, spot) in [
                        ("front-wide-camera", Spot::Front),
                        ("left-mirror-camera", Spot::LeftMirror),
                        ("right-mirror-camera", Spot::RightMirror),
                        ("rear-wide-camera", Spot::Rear),
                    ] {
                        let s = at(id, Camera, spot);
                        let yaw = s.yaw_deg;
                        all.push(view(s, yaw, 35., [170., 110.], 12.));
                    }
                }
                all
            }
            Self::HyundaiIoniq5Parking => {
                let width = Outline::of(params).width_m;
                let bumper = |id: &str, spot: Spot, share: f64, yaw: f64| {
                    let mut s = at(id, Ultrasonic, spot);
                    s.position_m[1] = share * width;
                    s.yaw_deg = yaw;
                    s
                };
                vec![
                    bumper("front-left-outer-ultrasonic", Spot::Front, 0.36, 25.),
                    bumper("front-left-inner-ultrasonic", Spot::Front, 0.14, 0.),
                    bumper("front-right-inner-ultrasonic", Spot::Front, -0.14, 0.),
                    bumper("front-right-outer-ultrasonic", Spot::Front, -0.36, -25.),
                    at(
                        "front-left-side-ultrasonic",
                        Ultrasonic,
                        Spot::FrontLeftSide,
                    ),
                    at(
                        "front-right-side-ultrasonic",
                        Ultrasonic,
                        Spot::FrontRightSide,
                    ),
                    at("rear-left-side-ultrasonic", Ultrasonic, Spot::RearLeftSide),
                    at(
                        "rear-right-side-ultrasonic",
                        Ultrasonic,
                        Spot::RearRightSide,
                    ),
                    bumper("rear-left-outer-ultrasonic", Spot::Rear, 0.36, 155.),
                    bumper("rear-left-inner-ultrasonic", Spot::Rear, 0.14, 180.),
                    bumper("rear-right-inner-ultrasonic", Spot::Rear, -0.14, 180.),
                    bumper("rear-right-outer-ultrasonic", Spot::Rear, -0.36, -155.),
                ]
            }
        }
    }
}

impl FromStr for Layout {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        find(&Self::ALL, s, Self::id).ok_or_else(|| unknown("layout", s, &Self::ALL, Self::id))
    }
}
