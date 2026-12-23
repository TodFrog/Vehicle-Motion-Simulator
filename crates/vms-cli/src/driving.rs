//! Catalog listing and case creation from the choices shared with the desktop.
use super::*;
use clap::builder::{PossibleValuesParser, TypedValueParser};
use vms_vehicle::catalog::{self, Design, Driven, Linkage, Power, Ride, VehicleKind};

/// Clap parser that accepts exactly the stable identifiers of the catalog.
fn choice<T: Copy + Send + Sync + 'static>(
    all: &'static [T],
    id: fn(T) -> &'static str,
) -> impl TypedValueParser<Value = T> {
    PossibleValuesParser::new(all.iter().map(move |&x| id(x))).map(move |s| {
        *all.iter()
            .find(|&&x| id(x) == s)
            .expect("listed identifier")
    })
}

#[derive(Args)]
pub(super) struct Create {
    /// Scenario id from `vms catalog`. It also becomes the case_id.
    #[arg(long)]
    scenario: String,
    /// Vehicle class or a reference variant, e.g. ioniq5.
    #[arg(long, default_value = "sedan", value_parser = ["sedan","suv","hatchback","sport","minivan","pickup","ioniq5"])]
    vehicle: String,
    #[arg(long, value_parser = choice(&Ride::ALL, Ride::id))]
    ride: Option<Ride>,
    /// torsion_beam and leaf_axle are rear only.
    #[arg(long, value_parser = choice(&Linkage::ALL, Linkage::id))]
    front_suspension: Option<Linkage>,
    #[arg(long, value_parser = choice(&Linkage::ALL, Linkage::id))]
    rear_suspension: Option<Linkage>,
    #[arg(long, value_parser = choice(&Power::ALL, Power::id))]
    power: Option<Power>,
    /// Driven axles.
    #[arg(long, value_parser = choice(&Driven::ALL, Driven::id))]
    drive: Option<Driven>,
    /// Longitudinal drag. Defaults on for ioniq5 and off for generic vehicles.
    #[arg(long, value_parser = ["off", "on"])]
    aero: Option<String>,
    /// Drag coefficient, 0..2. Requires --aero on.
    #[arg(long)]
    cd: Option<f64>,
    /// Projected frontal area, 0.1..10 square metres. Requires --aero on.
    #[arg(long)]
    front_area_m2: Option<f64>,
    /// Air density, 0.1..2 kg/m^3. Requires --aero on.
    #[arg(long)]
    density_kg_m3: Option<f64>,
    /// Initial speed. Defaults to the recommendation of the scenario.
    #[arg(long)]
    speed_kmh: Option<f64>,
    /// Simulated time. Defaults to the recommendation of the scenario.
    #[arg(long)]
    duration_s: Option<f64>,
    /// Integration and output step.
    #[arg(long, default_value_t = 1000)]
    step_us: u32,
    /// ros2w also runs in sweeps. rk4 is the slower CPU reference.
    #[arg(long, default_value = "ros2w", value_parser = ["ros2w", "rk4"])]
    method: String,
    #[arg(long, default_value_t = 42)]
    seed: u64,
    /// New case file. Without it, or with -, stdout carries the case itself.
    #[arg(long)]
    out: Option<PathBuf>,
}

fn duration_us(seconds: f64) -> Result<u32> {
    let us = (seconds * 1e6).round();
    // One nanosecond absorbs decimal rounding, not a real fraction of a step.
    if (1.0..=f64::from(u32::MAX)).contains(&us) && (seconds * 1e6 - us).abs() < 1e-3 {
        Ok(us as u32)
    } else {
        Err(Error::new(
            2,
            "INVALID_INPUT",
            "validate",
            "expected a positive time in whole microseconds",
        )
        .at("--duration-s"))
    }
}

impl Create {
    fn case(&self) -> Result<full::Case> {
        let scenario = full::scenarios::find(&self.scenario).ok_or_else(|| {
            let ids: Vec<_> = full::scenarios::ALL.iter().map(|s| s.id).collect();
            Error::new(
                2,
                "UNKNOWN_SCENARIO",
                "validate",
                format!("expected one of: {}", ids.join(", ")),
            )
            .at("--scenario")
        })?;
        let mut design = if self.vehicle == "ioniq5" {
            Design::ioniq5()
        } else {
            Design::standard(
                VehicleKind::ALL
                    .into_iter()
                    .find(|v| v.id() == self.vehicle)
                    .expect("checked vehicle class"),
            )
        };
        design.ride = self.ride.unwrap_or(design.ride);
        design.power = self.power.unwrap_or(design.power);
        design.driven = self.drive.unwrap_or(design.driven);
        design.linkage = [
            self.front_suspension.unwrap_or(design.linkage[0]),
            self.rear_suspension.unwrap_or(design.linkage[1]),
        ];
        design.check().map_err(|e| {
            let path = if design.variant.is_some() && design.power != Power::Electric {
                "/vehicle/design/power"
            } else if design.variant.is_some() && design.driven != Driven::Rear {
                "/vehicle/design/driven"
            } else {
                "/vehicle/design/linkage/0"
            };
            Error::new(2, "INVALID_INPUT", "validate", e).at(path)
        })?;

        let mut base = full::Case {
            case_id: scenario.id.into(),
            params: design.params(),
            step_us: self.step_us,
            duration_us: self
                .duration_s
                .map_or(Ok(scenario.duration_us), duration_us)?,
            seed: self.seed,
            method: self.method.clone(),
            ..Default::default()
        };
        if self.aero.as_deref() == Some("off") {
            base.params.aero = None;
        }
        if self.aero.as_deref() == Some("on") {
            let default = design.aero();
            base.params.aero = Some(vms_vehicle::Aero {
                cd: self.cd.unwrap_or(default.cd),
                front_area_m2: self.front_area_m2.unwrap_or(default.front_area_m2),
                density_kg_m3: self.density_kg_m3.unwrap_or(default.density_kg_m3),
            });
        } else if let Some((flag, _)) = [
            ("--cd", self.cd),
            ("--front-area-m2", self.front_area_m2),
            ("--density-kg-m3", self.density_kg_m3),
        ]
        .into_iter()
        .find(|(_, value)| value.is_some())
        {
            return Err(Error::new(
                2,
                "INVALID_INPUT",
                "validate",
                format!("{flag} requires --aero on"),
            )
            .at(flag));
        }
        base.input.speed_kmh = self.speed_kmh.unwrap_or(scenario.speed_kmh);
        let mut case = full::scenarios::apply(scenario, &base)?;
        case.case_id = scenario.id.into();
        case.validate()?;

        let kept = case.params == base.params
            && case.input.speed_kmh == base.input.speed_kmh
            && (case.step_us, case.duration_us, case.seed)
                == (base.step_us, base.duration_us, base.seed)
            && case.method == base.method;
        if !kept {
            return Err(Error::new(
                6,
                "INTERNAL_ERROR",
                "create",
                "the scenario replaced a chosen vehicle or test condition",
            ));
        }
        Ok(case)
    }

    pub(super) fn execute(self) -> Result<Value> {
        let case = self.case()?;
        let body = case.to_json();
        let mut bytes = serde_json::to_vec_pretty(&body)
            .map_err(|e| Error::new(6, "INTERNAL_ERROR", "create", e))?;
        bytes.push(b'\n');
        // What a later command reads must be the case that was checked here.
        let read = full::parse(&bytes)?;
        if read.hash() != case.hash() {
            return Err(Error::new(
                6,
                "INTERNAL_ERROR",
                "create",
                "the case changed when it was read back",
            ));
        }
        let Some(out) = self.out.filter(|p| p != Path::new("-")) else {
            return Ok(body);
        };
        vms::write_new(&out, &bytes)?;
        let mut receipt = json!({"schema_version":"1.0","kind":"create","status":"created",
            "file":out.display().to_string(),"case_id":case.case_id,"model":case.model(),
            "plan_hash":case.hash(),
            "summary":{"scenario":self.scenario,"design":case.params.design,
                "speed_kmh":case.input.speed_kmh,"duration_s":f64::from(case.duration_us)/1e6,
                "step_us":case.step_us,"samples":u64::from(case.ticks())+1,
                "method":case.method,"seed":case.seed}});
        if let Some(aero) = case.params.aero {
            receipt["summary"]["aero"] = json!(aero);
        }
        Ok(receipt)
    }
}

fn vehicle_text(kind: VehicleKind) -> [&'static str; 2] {
    match kind {
        VehicleKind::Sedan => ["세단", "무게중심이 낮은 중형 승용차"],
        VehicleKind::Suv => ["SUV", "무게중심과 최저지상고가 높은 승용차"],
        VehicleKind::Hatchback => ["해치백", "짧고 가벼운 소형 승용차"],
        VehicleKind::Sport => ["스포츠카", "낮고 단단하며 출력이 큰 승용차"],
        VehicleKind::Minivan => ["미니밴", "길고 무거운 다인승 승용차"],
        VehicleKind::Pickup => ["픽업", "축간거리가 길고 무거운 적재함 차량"],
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
    match power {
        Power::Gasoline => ["가솔린", "질량과 구동력의 기준"],
        Power::Diesel => ["디젤", "가솔린보다 토크가 크고 출력이 작음"],
        Power::Electric => ["전기", "무겁고 무게중심이 낮으며 구동력이 큼"],
        Power::Hybrid => ["하이브리드", "엔진과 모터의 구동력을 합침"],
    }
}
fn driven_text(driven: Driven) -> [&'static str; 2] {
    match driven {
        Driven::Front => ["전륜구동", "앞바퀴에 구동력 전달"],
        Driven::Rear => ["후륜구동", "뒷바퀴에 구동력 전달"],
        Driven::All => ["사륜구동", "앞뒤 바퀴에 구동력을 나누어 전달"],
    }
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
pub(super) fn catalog() -> Value {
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
    json!({"schema_version":"1.0","kind":"catalog","catalog":catalog::VERSION,"model":full::DRIVING,
        "data_origin":"synthetic",
        "references":[{"id":"ioniq5","name":"Hyundai IONIQ 5","variant":"ioniq5-kr-lr-rwd-19-v1","model":full::REFERENCE,
            "description":"Long Range 2WD, 19-inch wheels, 84 kWh, Korean specifications. Estimated dynamics and an original simplified body.","aero_default":"on"}],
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
            "methods":["ros2w","rk4"]},
        "usage":["vms create --scenario ID --vehicle ID --out CASE.json --json",
            "vms plan CASE.json --json","vms run CASE.json --json"]})
}
