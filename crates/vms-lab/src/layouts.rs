//! Named sensor layouts and edits of single sensors, for every interface.
//!
//! A layout becomes ordinary entries of `World::sensors`, so files keep their
//! format. Every function either succeeds or leaves the world as it was. The
//! reference layouts follow the sensor kinds and mounting areas of public
//! owner's manuals; `docs/sensor-layouts.md` separates that from assumptions.

use crate::world::{Acc, MAX_SENSORS, Outline, Sensor, SensorKind, World, default_sensors};
use SensorKind::{Camera, Lidar, Radar, Ultrasonic};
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

/// A usual mounting area on the outline of the car. The numbers are rough,
/// because the outline is a box and not the real body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    Front,
    FrontLeft,
    FrontRight,
    FrontLeftCorner,
    FrontRightCorner,
    FrontLeftSide,
    FrontRightSide,
    Windshield,
    Roof,
    LeftFender,
    RightFender,
    LeftMirror,
    RightMirror,
    LeftPillar,
    RightPillar,
    RearLeftSide,
    RearRightSide,
    RearLeftCorner,
    RearRightCorner,
    RearLeft,
    RearRight,
    Rear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mounting {
    /// As `Sensor::position_m`.
    pub position_m: [f64; 3],
    /// Outward, positive left.
    pub yaw_deg: f64,
}

impl Spot {
    pub const ALL: [Self; 22] = [
        Self::Front,
        Self::FrontLeft,
        Self::FrontRight,
        Self::FrontLeftCorner,
        Self::FrontRightCorner,
        Self::FrontLeftSide,
        Self::FrontRightSide,
        Self::Windshield,
        Self::Roof,
        Self::LeftFender,
        Self::RightFender,
        Self::LeftMirror,
        Self::RightMirror,
        Self::LeftPillar,
        Self::RightPillar,
        Self::RearLeftSide,
        Self::RearRightSide,
        Self::RearLeftCorner,
        Self::RearRightCorner,
        Self::RearLeft,
        Self::RearRight,
        Self::Rear,
    ];

    const fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::Front => ("front", "앞 범퍼 가운데"),
            Self::FrontLeft => ("front-left", "앞 범퍼 왼쪽"),
            Self::FrontRight => ("front-right", "앞 범퍼 오른쪽"),
            Self::FrontLeftCorner => ("front-left-corner", "앞 왼쪽 모서리"),
            Self::FrontRightCorner => ("front-right-corner", "앞 오른쪽 모서리"),
            Self::FrontLeftSide => ("front-left-side", "앞 왼쪽 옆면"),
            Self::FrontRightSide => ("front-right-side", "앞 오른쪽 옆면"),
            Self::Windshield => ("windshield", "앞유리 위"),
            Self::Roof => ("roof", "지붕"),
            Self::LeftFender => ("left-fender", "왼쪽 앞 펜더"),
            Self::RightFender => ("right-fender", "오른쪽 앞 펜더"),
            Self::LeftMirror => ("left-mirror", "왼쪽 거울"),
            Self::RightMirror => ("right-mirror", "오른쪽 거울"),
            Self::LeftPillar => ("left-pillar", "왼쪽 문기둥"),
            Self::RightPillar => ("right-pillar", "오른쪽 문기둥"),
            Self::RearLeftSide => ("rear-left-side", "뒤 왼쪽 옆면"),
            Self::RearRightSide => ("rear-right-side", "뒤 오른쪽 옆면"),
            Self::RearLeftCorner => ("rear-left-corner", "뒤 왼쪽 모서리"),
            Self::RearRightCorner => ("rear-right-corner", "뒤 오른쪽 모서리"),
            Self::RearLeft => ("rear-left", "뒤 범퍼 왼쪽"),
            Self::RearRight => ("rear-right", "뒤 범퍼 오른쪽"),
            Self::Rear => ("rear", "뒤 가운데"),
        }
    }
    pub const fn id(self) -> &'static str {
        self.text().0
    }
    pub const fn name(self) -> &'static str {
        self.text().1
    }

    /// Cameras at the bumpers sit higher than radars, near the badge in front
    /// and above the licence plate behind.
    pub fn mount(self, params: &Params, kind: SensorKind) -> Mounting {
        let car = Outline::of(params);
        let (front, rear) = (car.front_m, car.rear_m);
        let (width, height) = (car.width_m, car.height_m);
        let wheel = params.wheel_radius_m;
        let camera = kind == Camera;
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
        let right = self.id().contains("right");
        Mounting {
            position_m: [x, if right { -y } else { y }, z],
            yaw_deg: if right && yaw < 180. { -yaw } else { yaw },
        }
    }
}

impl FromStr for Spot {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        find(&Self::ALL, s, Self::id).ok_or_else(|| unknown("spot", s, &Self::ALL, Self::id))
    }
}

fn find<T: Copy>(all: &[T], text: &str, id: fn(T) -> &'static str) -> Option<T> {
    all.iter().copied().find(|&x| id(x) == text)
}
fn unknown<T: Copy>(what: &str, text: &str, all: &[T], id: fn(T) -> &'static str) -> String {
    let known: Vec<_> = all.iter().map(|&x| id(x)).collect();
    format!("unknown {what} {text:?}, use one of: {}", known.join(", "))
}

/// Values to replace; `None` keeps the current one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    /// Resets everything except position and direction to the new kind.
    pub kind: Option<SensorKind>,
    pub x_m: Option<f64>,
    pub y_m: Option<f64>,
    pub z_m: Option<f64>,
    pub yaw_deg: Option<f64>,
    pub pitch_deg: Option<f64>,
    pub horizontal_fov_deg: Option<f64>,
    pub vertical_fov_deg: Option<f64>,
    pub range_m: Option<f64>,
    /// Multiples of the solver step; others are refused, not rounded.
    pub period_us: Option<u32>,
    pub delay_us: Option<u32>,
}

/// Replace all sensors. An active ACC keeps its settings and moves to the
/// best forward sensor, or the layout is refused.
pub fn apply(
    world: &mut World,
    params: &Params,
    step_us: u32,
    layout: Layout,
) -> Result<(), String> {
    check_step(step_us)?;
    let mut sensors = layout.sensors(params);
    for s in &mut sensors {
        align(s, step_us);
    }
    let mut acc = world.acc.clone();
    if let Some(acc) = &mut acc
        && !follow(acc, &sensors, step_us)
    {
        return Err(format!(
            "layout {} has no forward sensor for the ACC. Switch the ACC off first",
            layout.id()
        ));
    }
    commit(world, sensors, acc, step_us)
}

/// Append one sensor with the usual settings of its kind. Returns its id.
pub fn add(
    world: &mut World,
    params: &Params,
    step_us: u32,
    kind: SensorKind,
    spot: Spot,
) -> Result<String, String> {
    check_step(step_us)?;
    if world.sensors.len() >= MAX_SENSORS {
        return Err(format!("sensors: at most {MAX_SENSORS}"));
    }
    let sensor = fresh(&world.sensors, params, step_us, kind, spot);
    let id = sensor.id.clone();
    let mut sensors = world.sensors.clone();
    sensors.push(sensor);
    commit(world, sensors, world.acc.clone(), step_us)?;
    Ok(id)
}

/// Move a sensor to a spot and turn it outward. Everything else stays.
pub fn place(
    world: &mut World,
    params: &Params,
    step_us: u32,
    id: &str,
    spot: Spot,
) -> Result<(), String> {
    let i = index(world, id)?;
    let mut sensors = world.sensors.clone();
    let m = spot.mount(params, sensors[i].kind);
    (sensors[i].position_m, sensors[i].yaw_deg) = (m.position_m, m.yaw_deg);
    commit(world, sensors, world.acc.clone(), step_us)
}

pub fn edit(world: &mut World, step_us: u32, id: &str, change: &Change) -> Result<(), String> {
    check_step(step_us)?;
    let i = index(world, id)?;
    let followed = world.acc.as_ref().is_some_and(|acc| acc.sensor == id);
    if followed && change.kind == Some(Ultrasonic) {
        return Err(format!(
            "sensor {id:?} is used by the ACC, and an ultrasonic sensor sees only a few metres"
        ));
    }
    let mut sensors = world.sensors.clone();
    let s = &mut sensors[i];
    if let Some(kind) = change.kind
        && kind != s.kind
    {
        *s = with_kind(s, kind, step_us);
    }
    let [x, y, z] = &mut s.position_m;
    for (value, new) in [
        (x, change.x_m),
        (y, change.y_m),
        (z, change.z_m),
        (&mut s.yaw_deg, change.yaw_deg),
        (&mut s.pitch_deg, change.pitch_deg),
        (&mut s.horizontal_fov_deg, change.horizontal_fov_deg),
        (&mut s.vertical_fov_deg, change.vertical_fov_deg),
        (&mut s.range_m, change.range_m),
    ] {
        *value = new.unwrap_or(*value);
    }
    s.period_us = change.period_us.unwrap_or(s.period_us);
    s.delay_us = change.delay_us.unwrap_or(s.delay_us);
    let mut acc = world.acc.clone();
    if let Some(acc) = &mut acc
        && followed
    {
        extend_timeout(acc, &sensors[i], step_us);
    }
    commit(world, sensors, acc, step_us)
}

/// Take one sensor away. The one the ACC follows is refused.
pub fn remove(world: &mut World, id: &str) -> Result<Sensor, String> {
    let i = index(world, id)?;
    if world.acc.as_ref().is_some_and(|acc| acc.sensor == id) {
        return Err(format!(
            "sensor {id:?} is used by the ACC. Switch the ACC off or give it another sensor first"
        ));
    }
    Ok(world.sensors.remove(i))
}

/// A sensor for a spot that is not in the list yet, with an unused id.
pub fn fresh(
    sensors: &[Sensor],
    params: &Params,
    step_us: u32,
    kind: SensorKind,
    spot: Spot,
) -> Sensor {
    let m = spot.mount(params, kind);
    let id = free_id(sensors, &format!("{}-{}", spot.id(), kind_id(kind)));
    let mut s = Sensor::new(&id, kind, m.position_m, m.yaw_deg);
    align(&mut s, step_us);
    s
}

/// The same sensor on the other side of the car, with an unused id. `None`
/// in the middle, where both would coincide.
pub fn mirrored(sensors: &[Sensor], sensor: &Sensor) -> Option<Sensor> {
    if sensor.position_m[1].abs() < 0.02 {
        return None;
    }
    let mut s = sensor.clone();
    s.position_m[1] = -s.position_m[1];
    if s.yaw_deg.abs() < 180. {
        s.yaw_deg = -s.yaw_deg;
    }
    let id = if s.id.contains("left") {
        s.id.replacen("left", "right", 1)
    } else {
        s.id.replacen("right", "left", 1)
    };
    s.id = free_id(sensors, &id);
    Some(s)
}

/// Another kind at the same place and in the same direction.
pub fn with_kind(sensor: &Sensor, kind: SensorKind, step_us: u32) -> Sensor {
    let mut s = Sensor::new(&sensor.id, kind, sensor.position_m, sensor.yaw_deg);
    s.pitch_deg = sensor.pitch_deg;
    align(&mut s, step_us);
    s
}

/// Forward enough for the ACC, and not limited to a few metres.
pub fn suits_acc(s: &Sensor) -> bool {
    s.yaw_deg.abs() <= 45. && s.kind != Ultrasonic
}

/// Keep the sensor of the ACC when it suits, or choose the best one.
/// Returns false, without a change, when there is none.
pub fn follow(acc: &mut Acc, sensors: &[Sensor], step_us: u32) -> bool {
    let kept = sensors.iter().find(|s| s.id == acc.sensor && suits_acc(s));
    let best = || {
        let order = |s: &&Sensor| match s.kind {
            Radar => 0,
            Lidar => 1,
            Camera => 2,
            Ultrasonic => 3,
        };
        sensors.iter().filter(|s| suits_acc(s)).min_by_key(order)
    };
    let Some(sensor) = kept.or_else(best) else {
        return false;
    };
    acc.sensor.clone_from(&sensor.id);
    extend_timeout(acc, sensor, step_us);
    true
}

fn extend_timeout(acc: &mut Acc, sensor: &Sensor, step_us: u32) {
    let least = sensor.period_us.saturating_add(sensor.delay_us);
    if acc.timeout_us < least {
        acc.timeout_us = least.checked_next_multiple_of(step_us).unwrap_or(least);
    }
}

const fn kind_id(kind: SensorKind) -> &'static str {
    match kind {
        Radar => "radar",
        Camera => "camera",
        Lidar => "lidar",
        Ultrasonic => "ultrasonic",
    }
}

fn free_id(sensors: &[Sensor], wanted: &str) -> String {
    let used = |id: &str| sensors.iter().any(|s| s.id == id);
    if !used(wanted) {
        return wanted.into();
    }
    // Room for the number within the 48 characters of an id.
    let base = wanted.get(..44).unwrap_or(wanted);
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !used(id))
        .unwrap_or_default()
}

/// Suggested times move to the solver grid; times of a user never do.
fn align(s: &mut Sensor, step_us: u32) {
    let step = step_us.max(1);
    let most = 1_000_000 / step;
    let near = |us: u32, low: u32| ((us + step / 2) / step).clamp(low.min(most), most) * step;
    s.period_us = near(s.period_us, 1);
    s.delay_us = near(s.delay_us, 0);
}

fn check_step(step_us: u32) -> Result<(), String> {
    if (1..=1_000_000).contains(&step_us) {
        Ok(())
    } else {
        Err("step_us must be in [1, 1000000]".into())
    }
}

fn index(world: &World, id: &str) -> Result<usize, String> {
    let found = world.sensors.iter().position(|s| s.id == id);
    found.ok_or_else(|| {
        let known: Vec<_> = world.sensors.iter().map(|s| s.id.as_str()).collect();
        format!("no sensor {id:?}, there are: {}", known.join(", "))
    })
}

/// Checks without the traffic, which can hold long recordings.
fn commit(
    world: &mut World,
    sensors: Vec<Sensor>,
    acc: Option<Acc>,
    step_us: u32,
) -> Result<(), String> {
    let next = World {
        sensors,
        acc,
        ..World::default()
    };
    next.validate(step_us)?;
    (world.sensors, world.acc) = (next.sensors, next.acc);
    Ok(())
}
