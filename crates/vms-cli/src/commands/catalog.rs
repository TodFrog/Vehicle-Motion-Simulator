//! Everything that `vms create` accepts.
use crate::reply;
use clap::Args;
use serde_json::{Value, json};
use std::path::Path;
use vms_runner::{Result, full};
use vms_vehicle::{
    Method,
    catalog::{self, Design, Driven, Linkage, Power, Ride, Variant, VehicleKind},
};

/// List vehicles, equipment and driving scenarios with recommended values.
#[derive(Args)]
pub(crate) struct Catalog;

impl Catalog {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        Ok(catalog())
    }
}

fn vehicle_text(kind: VehicleKind) -> [&'static str; 2] {
    match kind {
        VehicleKind::Sedan => ["세단", "무게중심이 낮은 중형 승용차"],
        VehicleKind::Suv => ["SUV", "무게중심과 최저지상고가 높은 승용차"],
        VehicleKind::Hatchback => ["해치백", "짧고 가벼운 소형 승용차"],
        VehicleKind::Sport => ["스포츠카", "낮고 단단하며 출력이 큰 승용차"],
        VehicleKind::Coupe => ["스포츠 쿠페", "길고 낮은 앞 엔진 뒷바퀴 구동 2+2 승용차"],
        VehicleKind::Minivan => ["미니밴", "길고 무거운 다인승 승용차"],
        VehicleKind::Pickup => ["픽업", "축간거리가 길고 무거운 적재함 차량"],
    }
}
fn reference_text(car: Variant) -> [&'static str; 2] {
    match car {
        Variant::Ioniq5 => [
            "Hyundai IONIQ 5",
            "Long Range 2WD, 19-inch wheels, 84 kWh, Korean specifications. Estimated dynamics and an original simplified body.",
        ],
    }
}
fn linkage_text(linkage: Linkage) -> [&'static str; 2] {
    match linkage {
        Linkage::MacPherson => ["맥퍼슨 스트럿", "댐퍼가 바퀴를 함께 지지하는 단순한 구조"],
        Linkage::DoubleWishbone => ["더블 위시본", "위아래 두 팔로 바퀴를 지지하는 구조"],
        Linkage::MultiLink => ["멀티링크", "여러 링크로 바퀴를 지지하는 구조"],
        Linkage::TorsionBeam => ["토션 빔", "비틀리는 보가 좌우를 잇는 구조, 후륜 전용"],
        Linkage::LeafAxle => ["판스프링 일체 차축", "무거운 짐에 쓰는 구조, 후륜 전용"],
    }
}
fn ride_text(ride: Ride) -> [&'static str; 2] {
    match ride {
        Ride::Soft => ["부드럽게", "스프링과 감쇠가 약하고 차체가 더 기울어짐"],
        Ride::Balanced => ["균형", "차종의 기본 설정"],
        Ride::Firm => ["단단하게", "스프링과 감쇠가 강하고 차체가 덜 기울어짐"],
    }
}
fn power_text(power: Power) -> [&'static str; 2] {
    let description = match power {
        Power::Gasoline => "질량과 구동력의 기준",
        Power::Diesel => "가솔린보다 토크가 크고 출력이 작음",
        Power::Electric => "무겁고 무게중심이 낮으며 구동력이 큼",
        Power::Hybrid => "엔진과 모터의 구동력을 합침",
    };
    [power.name(), description]
}
fn driven_text(driven: Driven) -> [&'static str; 2] {
    let description = match driven {
        Driven::Front => "앞바퀴에 구동력 전달",
        Driven::Rear => "뒷바퀴에 구동력 전달",
        Driven::All => "앞뒤 바퀴에 구동력을 나누어 전달",
    };
    [driven.name(), description]
}

fn entry(id: &str, [title, description]: [&str; 2]) -> Value {
    json!({"id":id,"title":title,"description":description})
}
fn entries<T: Copy>(
    all: &[T],
    id: fn(T) -> &'static str,
    text: fn(T) -> [&'static str; 2],
) -> Vec<Value> {
    all.iter().map(|&x| entry(id(x), text(x))).collect()
}

/// Everything `vms create` accepts, with the values it uses when omitted.
fn catalog() -> Value {
    let vehicles: Vec<_> = VehicleKind::ALL
        .iter()
        .map(|&kind| {
            let (standard, size) = (Design::standard(kind), kind.size());
            let mut row = entry(kind.id(), vehicle_text(kind));
            row["aero"] = json!(kind.aero());
            row["recommended"] = json!({
                "front_suspension":standard.linkage[0].id(),
                "rear_suspension":standard.linkage[1].id(),
                "ride":standard.ride.id(),"power":standard.power.id(),"drive":standard.driven.id()});
            row["size"] = json!({"length_m":size.length_m,"width_m":size.width_m,
                "height_m":size.height_m,"wheelbase_m":size.wheelbase_m});
            row
        })
        .collect();
    let references = Variant::ALL.map(|car| {
        let [name, description] = reference_text(car);
        let case = full::Case {
            params: Design::reference(car).params(),
            ..Default::default()
        };
        let aero = if case.params.aero.is_some() {
            "on"
        } else {
            "off"
        };
        json!({"id":car.short(),"name":name,"variant":car.id(),"model":case.model(),
            "description":description,"aero_default":aero})
    });
    let suspensions: Vec<_> = Linkage::ALL
        .iter()
        .map(|&linkage| {
            let mut row = entry(linkage.id(), linkage_text(linkage));
            row["axles"] = if linkage.steerable() {
                json!(["front", "rear"])
            } else {
                json!(["rear"])
            };
            row
        })
        .collect();
    let scenarios: Vec<_> = full::scenarios::ALL
        .iter()
        .map(|s| {
            json!({"id":s.id,"title":s.title,"group":s.group,"description":s.description,
            "watch":s.watch,"recommended":{"speed_kmh":s.speed_kmh,
                "duration_s":f64::from(s.duration_us)/1e6}})
        })
        .collect();
    reply::body(
        "catalog",
        json!({"catalog":catalog::VERSION,"model":full::DRIVING,
        "data_origin":"synthetic",
        "references":references,
        "aero":{"model":full::AERO,"default":"off","choices":["off","on"],
            "values":"vehicles[].aero","requires":"--aero on",
            "overrides":{"--cd":{"field":"cd","minimum":0.0,"maximum":2.0},
                "--front-area-m2":{"field":"front_area_m2","minimum":0.1,"maximum":10.0},
                "--density-kg-m3":{"field":"density_kg_m3","minimum":0.1,"maximum":2.0}}},
        "vehicles":vehicles,
        "suspensions":suspensions,
        "rides":entries(&Ride::ALL, Ride::id, ride_text),
        "powers":entries(&Power::ALL, Power::id, power_text),
        "drives":entries(&Driven::ALL, Driven::id, driven_text),
        "scenarios":scenarios,
        "create":{
            "options":{"--scenario":"scenarios","--vehicle":"vehicles","--ride":"rides",
                "--front-suspension":"suspensions","--rear-suspension":"suspensions",
                "--power":"powers","--drive":"drives","--aero":"aero.choices"},
            "defaults":{"vehicle":"sedan","aero":"off","step_us":1000,"method":"ros2w","seed":42,
                "equipment":"vehicles[].recommended",
                "speed_kmh":"scenarios[].recommended.speed_kmh",
                "duration_s":"scenarios[].recommended.duration_s"},
            "methods":Method::ALL.map(Method::id)},
        "usage":["vms create --scenario ID --vehicle ID --out CASE.json --json",
            "vms plan CASE.json --json","vms run CASE.json --json"]}),
    )
}
