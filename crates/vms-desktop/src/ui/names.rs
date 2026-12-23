//! Names of vehicles, methods, sensors and other things that more than one place shows. A new kind
//! gets its names here and nowhere else.
//!
//! "Open question" marks two names for one thing. Both texts stay as they are until the user has
//! chosen one. Pages, result tabs and signals carry their names in their own tables. One more pair
//! is in running text only: "차량 컴퓨터" in the settings is "ECU" in the results.
use vms_compute::Backend;
use vms_lab::{map::ObstacleKind, world::SensorKind};
use vms_vehicle::{
    Method, Track, VehicleKind,
    catalog::{Driven, Linkage, Power, Ride},
};

/// Values with their names, for a row of buttons.
pub fn named<T: Copy, const N: usize>(
    values: [T; N],
    name: fn(T) -> &'static str,
) -> [(T, &'static str); N] {
    values.map(|v| (v, name(v)))
}

/// Open question: the hint of the vehicle card says "아이오닉 5".
pub const IONIQ5: &str = "Hyundai IONIQ 5";

pub fn body(kind: VehicleKind) -> &'static str {
    match kind {
        VehicleKind::Sedan => "세단",
        VehicleKind::Suv => "SUV",
        VehicleKind::Hatchback => "해치백",
        VehicleKind::Sport => "스포츠 쿠페",
        VehicleKind::Minivan => "미니밴",
        VehicleKind::Pickup => "픽업",
    }
}
/// Open question: `body` says "스포츠 쿠페".
pub fn body_in_comparison(kind: VehicleKind) -> &'static str {
    match kind {
        VehicleKind::Sport => "스포츠카",
        _ => body(kind),
    }
}
/// Open question: `body` says "스포츠 쿠페".
pub fn body_in_traffic(kind: VehicleKind) -> &'static str {
    match kind {
        VehicleKind::Sport => "쿠페",
        _ => body(kind),
    }
}
pub fn body_trait(kind: VehicleKind) -> &'static str {
    match kind {
        VehicleKind::Sedan => "일상 주행",
        VehicleKind::Suv => "높은 차체",
        VehicleKind::Hatchback => "짧은 차체",
        VehicleKind::Sport => "낮은 무게중심",
        VehicleKind::Minivan => "넓은 실내",
        VehicleKind::Pickup => "긴 축거",
    }
}

/// A vehicle of a file that belongs to no class.
pub const NO_BODY: &str = "파일 차량";
/// Open question: the same vehicle as `NO_BODY`.
pub const NO_BODY_IN_COMPARISON: &str = "기본 차량";

pub fn linkage(kind: Linkage) -> &'static str {
    match kind {
        Linkage::MacPherson => "맥퍼슨 스트럿",
        Linkage::DoubleWishbone => "더블 위시본",
        Linkage::MultiLink => "멀티링크",
        Linkage::TorsionBeam => "토션빔",
        Linkage::LeafAxle => "판스프링 일체축",
    }
}

/// The CLI says "단단하게" for the firm one.
pub fn ride(ride: Ride) -> &'static str {
    match ride {
        Ride::Soft => "부드럽게",
        Ride::Balanced => "균형",
        Ride::Firm => "탄탄하게",
    }
}

pub fn power(power: Power) -> &'static str {
    match power {
        Power::Electric => "전기",
        Power::Hybrid => "하이브리드",
        Power::Gasoline => "가솔린",
        Power::Diesel => "디젤",
    }
}
/// What the accelerator pedal acts on.
pub fn engine(power: Power) -> &'static str {
    match power {
        Power::Gasoline => "가솔린 엔진",
        Power::Diesel => "디젤 엔진",
        Power::Electric => "전기 모터",
        Power::Hybrid => "하이브리드",
    }
}

pub fn driven(axle: Driven) -> &'static str {
    match axle {
        Driven::Front => "전륜구동",
        Driven::Rear => "후륜구동",
        Driven::All => "사륜구동",
    }
}
pub fn driven_short(axle: Driven) -> &'static str {
    match axle {
        Driven::Front => "전륜",
        Driven::Rear => "후륜",
        Driven::All => "사륜",
    }
}

pub fn method(method: Method) -> &'static str {
    match method {
        Method::Ros2w => "빠른 계산",
        Method::Rk4 => "정밀 비교",
    }
}
/// Open question: `method` says "정밀 비교".
pub fn method_in_comparison(kind: Method) -> &'static str {
    match kind {
        Method::Rk4 => "정밀 비교(RK4)",
        Method::Ros2w => method(kind),
    }
}
/// The solver behind `method`.
pub fn algorithm(method: Method) -> &'static str {
    match method {
        Method::Ros2w => "ROS2-W",
        Method::Rk4 => "RK4",
    }
}

pub fn backend(backend: Backend) -> &'static str {
    match backend {
        Backend::Cpu => "CPU  f64",
        Backend::Gpu => "GPU  f32",
        Backend::Auto => "자동",
    }
}
/// Work that a job reports while it runs.
pub fn phase(id: &str) -> &str {
    match id {
        "grid" => "입력 조합 검사",
        "pilot_gpu" => "GPU 예비 측정",
        "pilot_cpu" => "CPU 예비 측정",
        "cpu" => "CPU 병렬 계산",
        "gpu" => "GPU 병렬 계산",
        "adapter" => "GPU 준비",
        "recheck" => "CPU 재검산",
        "save" => "실행 및 기록",
        "preview" => "미리 계산",
        "load" => "기록 불러오기",
        _ => id,
    }
}

pub const TRACKS: [Track; 3] = [Track::Both, Track::Left, Track::Right];
pub fn track(track: Track) -> &'static str {
    match track {
        Track::Both => "양쪽",
        Track::Left => "왼쪽",
        Track::Right => "오른쪽",
    }
}
pub const BUMP: &str = "방지턱";
pub const DIP: &str = "구덩이";
/// Open question: `DIP` in the settings.
pub const DIP_IN_PICTURE: &str = "오목한 노면";

/// In the order of all wheel data.
pub const WHEELS: [&str; 4] = ["왼쪽 앞", "오른쪽 앞", "왼쪽 뒤", "오른쪽 뒤"];
/// Open question: `WHEELS` everywhere else.
pub const WHEELS_IN_TABLE: [&str; 4] = ["앞 왼쪽", "앞 오른쪽", "뒤 왼쪽", "뒤 오른쪽"];

pub const SENSORS: [SensorKind; 4] = [
    SensorKind::Radar,
    SensorKind::Camera,
    SensorKind::Lidar,
    SensorKind::Ultrasonic,
];
pub fn sensor(kind: SensorKind) -> &'static str {
    match kind {
        SensorKind::Radar => "레이더",
        SensorKind::Camera => "카메라",
        SensorKind::Lidar => "라이다",
        SensorKind::Ultrasonic => "초음파",
    }
}

pub fn obstacle(kind: ObstacleKind) -> &'static str {
    match kind {
        ObstacleKind::Box => "상자",
        ObstacleKind::Car => "정차 차량",
        ObstacleKind::Barrier => "방호벽",
        ObstacleKind::Cone => "안전 콘",
        ObstacleKind::Pedestrian => "보행자",
    }
}

/// The licence of the map data asks for this credit wherever such a map is drawn.
pub const OSM: &str = "© OpenStreetMap contributors (ODbL)";
/// Open question: `OSM` names the licence as well.
pub const OSM_IN_PICTURE: &str = "© OpenStreetMap contributors";
