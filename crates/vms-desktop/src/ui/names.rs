//! Names of methods, tracks and other things that more than one place shows. A new kind gets its
//! names here and nowhere else. Vehicles have theirs in their files in `vehicle/`, sensors and
//! obstacles in the tables of `vms_lab`, power and driven axles in the catalog of `vms_vehicle`.
//!
//! "Open question" marks two names for one thing. Both texts stay as they are until the user has
//! chosen one. Pages, result tabs and signals carry their names in their own tables. One more pair
//! is in running text only: "차량 컴퓨터" in the settings is "ECU" in the results.
use crate::vehicle::Vehicle;
use vms_compute::{Backend, Budget};
use vms_vehicle::{
    Method, Track, VehicleKind,
    catalog::{Driven, Linkage, Power, Ride, Variant},
};

/// Values with their names, for a row of buttons.
pub fn named<T: Copy, const N: usize>(
    values: [T; N],
    name: fn(T) -> &'static str,
) -> [(T, &'static str); N] {
    values.map(|v| (v, name(v)))
}

/// Open question: the file of this vehicle says "Hyundai IONIQ 5".
pub fn reference_in_hint(variant: Variant) -> &'static str {
    match variant {
        Variant::Ioniq5 => "아이오닉 5",
    }
}

pub fn body(kind: VehicleKind) -> &'static str {
    Vehicle::of(kind).name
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
    Vehicle::of(kind).note
}

/// A vehicle of a file that belongs to no class.
pub const NO_BODY: &str = "파일 차량";
/// Open question: the same vehicle as `NO_BODY`.
pub const NO_BODY_IN_COMPARISON: &str = "기본 차량";

/// Open question: the CLI says "토션 빔" and "판스프링 일체 차축".
pub fn linkage(kind: Linkage) -> &'static str {
    match kind {
        Linkage::MacPherson => "맥퍼슨 스트럿",
        Linkage::DoubleWishbone => "더블 위시본",
        Linkage::MultiLink => "멀티링크",
        Linkage::TorsionBeam => "토션빔",
        Linkage::LeafAxle => "판스프링 일체축",
    }
}

/// Open question: the CLI says "단단하게" for the firm one.
pub fn ride(ride: Ride) -> &'static str {
    match ride {
        Ride::Soft => "부드럽게",
        Ride::Balanced => "균형",
        Ride::Firm => "탄탄하게",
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
/// On the buttons of the batch page. They have no room for the number format.
pub fn backend_button(backend: Backend) -> &'static str {
    match backend {
        Backend::Cpu => "CPU",
        Backend::Gpu => "GPU",
        Backend::Auto => "자동",
    }
}
pub fn budget(budget: Budget) -> &'static str {
    match budget {
        Budget::Background => "다른 작업",
        Budget::Balanced => "균형",
        Budget::Throughput => "계산 속도",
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

/// The licence of the map data asks for this credit wherever such a map is drawn.
pub const OSM: &str = "© OpenStreetMap contributors (ODbL)";
/// Open question: `OSM` names the licence as well.
pub const OSM_IN_PICTURE: &str = "© OpenStreetMap contributors";
