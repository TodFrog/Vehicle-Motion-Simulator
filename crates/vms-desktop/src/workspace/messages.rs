//! What the user reads when an input is refused and what a finished experiment warns about. The
//! libraries name a refused field in English, these texts say where to change it, and the original
//! stays visible beside them. Warnings are English in the files of a run and Korean on the screen.
//!
//! The advice follows the field at the start of a message. Where only words tell two errors apart,
//! a test below makes the library refuse such an input. A new check of a library that needs its own
//! advice is a branch here and a row there, otherwise the last branch answers.
use vms_lab::experiment::{MAX_TARGETS_SHOWN, Warning};
use vms_runner::{
    self as runner,
    full::{Case, MAX_TICKS},
};

/// How long a test can be, for any calculation step.
pub fn most_steps() -> String {
    let (thousands, rest) = (MAX_TICKS / 1000, MAX_TICKS % 1000);
    format!("한 시험은 최대 {thousands},{rest:03}단계입니다.")
}

pub fn issue(c: &Case, e: &runner::Error) -> String {
    if !(1..=1000).contains(&c.step_us) {
        return "계산 간격은 1~1,000 µs로 지정하세요.".into();
    }
    if !c.duration_us.is_multiple_of(c.step_us) || !(1..=MAX_TICKS).contains(&c.ticks()) {
        return format!(
            "시험 시간은 간격의 정수 배로, 최대 {:.3}초까지 가능합니다.",
            f64::from(c.step_us) * f64::from(MAX_TICKS) * 1e-6
        );
    }
    if !(0.0..=250.0).contains(&c.input.speed_kmh) {
        return "진입 속도는 0~250 km/h로 지정하세요.".into();
    }
    let field = e.message.split(' ').next().unwrap_or("");
    if e.message.contains("rk4") {
        return "정밀 비교의 안정 범위를 벗어납니다. 속도를 낮추거나 빠른 계산을 선택하세요."
            .into();
    }
    if field.starts_with("program/grip") {
        return "마찰이 너무 작습니다. 접지력 또는 좌우 마찰 배율을 확인하세요.".into();
    }
    if e.message.contains("step") {
        return "이 조건은 계산 간격을 더 잘게 하거나 속도를 낮춰야 합니다.".into();
    }
    if field.contains("brake") {
        return "제동 세기 또는 제동 파형과 시간을 확인하세요.".into();
    }
    match e.path.as_deref().unwrap_or("").split('/').nth(1) {
        Some("controls") => "조향 또는 가감속 값이 사용 범위를 벗어납니다.",
        Some("road") => "노면의 높이, 길이와 계산 간격을 확인하세요.",
        Some("vehicle") => "차량 제원이 사용 범위를 벗어납니다. 세부 설정에서 확인하세요.",
        _ => "현재 입력을 계산하기 어렵습니다. 세부 설정에서 범위를 확인하세요.",
    }
    .into()
}

pub fn lab_issue(raw: &str) -> &'static str {
    if raw.starts_with("follow_route and") {
        "운전 기록과 도로 따라가기 중 한 가지 조향만 사용하세요."
    } else if raw.starts_with("follow_route") || raw.starts_with("map/") {
        "지도와 장애물에서 도로, 출발점과 진행 방향을 확인하세요."
    } else if raw.starts_with("ecu/") {
        "차량 컴퓨터에서 주기와 지연을 계산 간격의 배수로 맞추세요. 마감 시간은 주기 이하여야 합니다."
    } else if raw.starts_with("driver and") {
        "ACC와 운전 기록 중 하나만 켜세요. 두 입력 모두 가속과 제동을 제어합니다."
    } else if raw.starts_with("driver/samples ends before") {
        "시험 시간이 운전 기록보다 깁니다. 핸들과 페달에서 기록 길이에 맞출 수 있습니다."
    } else if raw.starts_with("driver requires a vehicle/design") {
        "운전 기록을 쓰려면 차량 그림을 눌러 동력원이 있는 차종을 선택하세요."
    } else if raw.starts_with("driver") {
        "운전 기록의 시간, 조향과 제동 범위를 확인하세요."
    } else if raw.starts_with("world buffer") {
        "기록이 너무 큽니다. 센서 수나 시험 시간을 줄여 주세요."
    } else {
        "주행 환경에서 센서와 주변 차량 설정을 확인하세요."
    }
}

/// A time is no multiple of the calculation step.
fn off_grid(error: &str) -> bool {
    error.contains("must be a multiple")
}
/// The ACC forgets a measurement before the next one of its sensor can arrive.
fn too_short(error: &str) -> bool {
    error.contains("is shorter")
}
/// Whether other times of the sensors and the ACC settle an error of `World::validate`.
pub fn is_about_times(error: &str) -> bool {
    off_grid(error) || too_short(error)
}

/// Korean advice for an error of `World::validate`.
pub fn world_issue(error: &str) -> String {
    let mut path = error.split(['/', ' ']);
    let (part, index) = (path.next().unwrap_or(""), path.next().unwrap_or(""));
    let number = index.parse::<usize>().map_or(0, |i| i + 1);
    let grid = off_grid(error);
    match part {
        "sensors" if grid => {
            format!("{number}번 센서의 주기나 지연이 계산 간격의 배수가 아닙니다.")
        }
        "sensors" if number > 0 => format!("{number}번 센서에 쓸 수 없는 값이 있습니다."),
        "traffic" if error.contains("too quick") => format!(
            "{number}번 차량의 차로 변경이 너무 급합니다. 변경 시간이나 차량 속도를 늘리세요."
        ),
        "traffic" if number > 0 => format!("{number}번 차량에 쓸 수 없는 값이 있습니다."),
        "acc" if grid => "ACC의 시간 값이 계산 간격의 배수가 아닙니다.".into(),
        "acc" if error.contains("is not in sensors") => {
            "ACC가 쓰던 센서가 없습니다. 아래에서 다른 센서를 고르세요.".into()
        }
        "acc" if error.contains("point forward") => {
            "ACC에 쓰는 센서는 앞에서 45도 안쪽을 향해야 합니다.".into()
        }
        "acc" if too_short(error) => {
            "ACC의 신호 유효 시간이 센서 주기와 지연의 합보다 짧습니다.".into()
        }
        _ => "주행 환경에 쓸 수 없는 값이 있습니다.".into(),
    }
}

pub const REFINEMENT_LIMIT: &str =
    "접촉 계산이 분할 한계에 도달했습니다. 시간 간격을 줄여 하중을 다시 확인하세요.";

pub fn warning(warning: Warning) -> String {
    match warning {
        Warning::DeadlineMissed(count) => {
            return format!("ECU 계산 중 {count}회가 설정한 마감 시간을 넘었습니다.");
        }
        Warning::TargetsCut => {
            return format!(
                "대상이 많아 차량, 장애물 순으로 앞의 {MAX_TARGETS_SHOWN}개만 시간별로 기록합니다. 감지와 전체 통계에는 모두 들어 있습니다."
            );
        }
        Warning::TrafficCut => {
            return format!(
                "차량이 많아 앞의 {MAX_TARGETS_SHOWN}대만 시간별로 기록합니다. 감지와 전체 통계에는 모두 들어 있습니다."
            );
        }
        Warning::NoCommand => "시험이 끝날 때까지 도착한 제어 명령이 없습니다.",
        Warning::NoSensorReport => "시험이 끝날 때까지 도착한 센서 결과가 없습니다.",
        Warning::LeftRoad => "차량 무게중심이 선택한 도로 폭을 벗어났습니다.",
        Warning::PassedRoadEnd => "도로 끝을 지났습니다. 이후 조향을 풀고 가감속은 유지합니다.",
        Warning::MissedRoadEnd => "선택한 도로 폭 밖에서 도로 끝의 연장선을 지났습니다.",
        Warning::HitObstacle => "차체가 장애물과 겹쳤습니다. 충돌 반력은 계산하지 않습니다.",
        Warning::HitVehicle => "차체가 다른 차량과 겹쳤습니다. 충돌 반력은 계산하지 않습니다.",
        Warning::RefinementLimit => REFINEMENT_LIMIT,
        Warning::SteeringLimited => {
            "조향각 또는 속도 한계 때문에 도로를 따라가는 조향을 줄였습니다. 굽은 길에서 자동으로 감속하지 않습니다."
        }
        Warning::RouteBehind => {
            "따라갈 지점이 뒤축보다 뒤에 놓였습니다. 급하게 굽은 길이나 도로를 벗어난 뒤에는 경로를 놓칠 수 있습니다."
        }
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testkit::driver, work::Setup, workspace::scenario_edits::base};
    use vms_lab::{
        experiment::{Driver, Ecu, Lab},
        map::{Map, Route},
        world::{Example, MAX_SENSORS, MAX_TRAFFIC, Traffic, World, default_sensors},
    };
    use vms_runner::full::scenarios;
    use vms_vehicle::{
        Method,
        wave::{GripChange, Program, Wave},
    };

    /// The advice depends on words in the messages of the libraries. These are the real ones.
    #[test]
    fn a_refused_test_names_what_to_change() {
        type Change = fn(&mut Case);
        let changes: [(Change, &str); 18] = [
            (|c| c.step_us = 0, "계산 간격은"),
            (|c| c.duration_us += 1, "시험 시간은"),
            (|c| c.input.speed_kmh = 251., "진입 속도는"),
            (|c| c.input.controls.brake_nm = -1., "제동 세기"),
            (|c| program(c).rear_brake_ratio = 2., "제동 세기"),
            (
                |c| {
                    program(c).brake_wave = Some(Wave::Sine {
                        start_s: 0.,
                        frequency_hz: 1.,
                        cycles: 1.,
                    })
                },
                "제동 세기",
            ),
            (|c| program(c).grip = [0.01, 1.], "마찰이 너무"),
            (
                |c| {
                    c.params.mu = 0.2;
                    program(c).grip = [0.2, 1.];
                },
                "마찰이 너무",
            ),
            (
                |c| {
                    program(c).grip_after = Some(GripChange {
                        start_s: 1.,
                        rise_s: 0.,
                        grip: [1.; 2],
                    })
                },
                "마찰이 너무",
            ),
            // The step is too long for the bump, the brake, the wheel and the road.
            (
                |c| {
                    c.input.speed_kmh = 200.;
                    c.input.road.height_m = 0.01;
                    c.input.road.length_m = 0.2;
                },
                "이 조건은 계산 간격을",
            ),
            (
                |c| c.input.controls.brake_nm = 20_000.,
                "이 조건은 계산 간격을",
            ),
            (|c| c.params.unsprung_mass_kg = 5., "이 조건은 계산 간격을"),
            (
                |c| {
                    let rough = scenarios::find("rough-broken").unwrap();
                    *c = scenarios::apply(rough, c).unwrap();
                    c.input.speed_kmh = 250.;
                },
                "이 조건은 계산 간격을",
            ),
            (|c| c.input.controls.front_steer_deg = 90., "조향 또는"),
            (|c| c.input.road.length_m = -1., "노면의 높이"),
            (|c| c.params.sprung_mass_kg = -1., "차량 제원이"),
            (|c| c.params.mu = 1e-6, "차량 제원이"),
            (
                |c| {
                    c.method = Method::Rk4;
                    c.input.speed_kmh = 250.;
                    c.params.mu = 0.05;
                },
                "정밀 비교의",
            ),
        ];
        for (change, advice) in changes {
            let mut case = base();
            change(&mut case);
            let error = case.validate().expect_err(advice);
            let text = issue(&case, &error);
            assert!(text.starts_with(advice), "{text}\n{error}");
        }
    }

    fn program(case: &mut Case) -> &mut Program {
        case.input.controls.program.get_or_insert_default()
    }

    #[test]
    fn warnings_are_shown_in_korean() {
        for of_a_run in [
            Warning::DeadlineMissed(3),
            Warning::NoCommand,
            Warning::TargetsCut,
            Warning::TrafficCut,
            Warning::NoSensorReport,
            Warning::LeftRoad,
            Warning::PassedRoadEnd,
            Warning::HitObstacle,
            Warning::HitVehicle,
            Warning::RefinementLimit,
            Warning::SteeringLimited,
            Warning::RouteBehind,
            Warning::MissedRoadEnd,
        ] {
            let text = warning(of_a_run);
            let foreign = |c: char| c.is_ascii_alphabetic();
            assert!(!text.replace("ECU", "").contains(foreign), "{text}");
            assert!(
                text.ends_with("니다.") || text.ends_with("하세요."),
                "{text}"
            );
        }
    }

    fn route() -> Route {
        Route {
            road_id: "road".into(),
            reverse: false,
        }
    }

    #[test]
    fn a_refused_experiment_names_its_page() {
        type Change = fn(&mut Lab);
        let changes: [(Change, &str); 8] = [
            (
                |l| l.world = Example::CutIn.world(&base().params, 10., 0, false),
                "주행 환경에서",
            ),
            (
                |l| {
                    let mut map = Map::sample();
                    map.roads[0].id.clear();
                    l.map = Some(map);
                },
                "지도와 장애물에서",
            ),
            (
                |l| {
                    l.driver = Some(Driver {
                        steer_scale_deg: 90.,
                        ..driver()
                    })
                },
                "운전 기록의 시간",
            ),
            (|l| l.follow_route = Some(route()), "지도와 장애물에서"),
            (
                |l| {
                    l.ecu = Some(Ecu {
                        period_us: 20_001,
                        ..Ecu::default()
                    })
                },
                "차량 컴퓨터에서",
            ),
            (
                |l| {
                    l.driver = Some(driver());
                    l.world = Example::Following.world(&base().params, 50., 1, true);
                },
                "ACC와 운전 기록",
            ),
            (
                |l| {
                    let mut d = driver();
                    d.samples.last_mut().unwrap().time_s = 2.;
                    l.driver = Some(d);
                },
                "시험 시간이 운전 기록보다",
            ),
            (
                |l| {
                    l.map = Some(Map::sample());
                    l.follow_route = Some(route());
                    l.driver = Some(driver());
                },
                "운전 기록과 도로 따라가기",
            ),
        ];
        for (change, advice) in changes {
            let mut setup = Setup::default();
            change(&mut setup.lab);
            let error = setup.lab.validate(&base()).expect_err(advice);
            assert!(
                lab_issue(&error).starts_with(advice),
                "{}\n{error}",
                lab_issue(&error)
            );
        }

        let refused = |lab: Lab, case: Case| {
            let error = lab.validate(&case).unwrap_err();
            lab_issue(&error)
        };
        let mut no_design = base();
        no_design.params.design = None;
        let driven = Lab {
            driver: Some(driver()),
            ..Lab::default()
        };
        assert!(refused(driven, no_design).ends_with("차종을 선택하세요."));

        let mut sensors = default_sensors(MAX_SENSORS, &base().params);
        for sensor in &mut sensors {
            sensor.period_us = 1000;
        }
        let traffic = (0..MAX_TRAFFIC).map(|i| Traffic::leading(&format!("car-{i}"), 20., 60.));
        let crowded = Lab {
            world: World {
                sensors,
                traffic: traffic.collect(),
                ..World::default()
            },
            ..Lab::default()
        };
        let mut long = base();
        long.duration_us = 40_000_000;
        assert!(refused(crowded, long).starts_with("기록이 너무 큽니다"));
    }
}
