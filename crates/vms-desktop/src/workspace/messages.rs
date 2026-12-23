//! What the user reads when an input is refused. The libraries name the field in English, these texts
//! say where to change it. The original stays visible beside them.
use vms_runner::{self as runner, full::Case};

pub fn issue(c: &Case, e: &runner::Error) -> String {
    if !(1..=1000).contains(&c.step_us) {
        return "계산 간격은 1~1,000 µs로 지정하세요.".into();
    }
    if !c.duration_us.is_multiple_of(c.step_us) || !(1..=40_000).contains(&c.ticks()) {
        return format!(
            "시험 시간은 간격의 정수 배로, 최대 {:.3}초까지 가능합니다.",
            c.step_us as f64 * 0.04
        );
    }
    if !(0.0..=250.0).contains(&c.input.speed_kmh) {
        return "진입 속도는 0~250 km/h로 지정하세요.".into();
    }
    let msg = e.message.to_lowercase();
    if msg.contains("rk4") || msg.contains("reference") {
        return "정밀 비교의 안정 범위를 벗어납니다. 속도를 낮추거나 빠른 계산을 선택하세요."
            .into();
    }
    if msg.contains("grip") {
        return "마찰이 너무 작습니다. 접지력 또는 좌우 마찰 배율을 확인하세요.".into();
    }
    if msg.contains("step") || msg.contains("stabil") {
        return "이 조건은 계산 간격을 더 잘게 하거나 속도를 낮춰야 합니다.".into();
    }
    if msg.contains("brake") {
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
    } else if raw.contains("ends before") {
        "시험 시간이 운전 기록보다 깁니다. 핸들과 페달에서 기록 길이에 맞출 수 있습니다."
    } else if raw.contains("vehicle/design") {
        "운전 기록을 쓰려면 차량 그림을 눌러 동력원이 있는 차종을 선택하세요."
    } else if raw.starts_with("driver") {
        "운전 기록의 시간, 조향과 제동 범위를 확인하세요."
    } else if raw.contains("memory") || raw.contains("bytes") {
        "기록이 너무 큽니다. 센서 수나 시험 시간을 줄여 주세요."
    } else {
        "주행 환경에서 센서와 주변 차량 설정을 확인하세요."
    }
}

/// Korean advice for an error of `World::validate`.
pub fn world_issue(error: &str) -> String {
    let mut path = error.split(['/', ' ']);
    let (part, index) = (path.next().unwrap_or(""), path.next().unwrap_or(""));
    let number = index.parse::<usize>().map_or(0, |i| i + 1);
    let grid = error.contains("must be a multiple");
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
        "acc" if error.contains("is shorter") => {
            "ACC의 신호 유효 시간이 센서 주기와 지연의 합보다 짧습니다.".into()
        }
        _ => "주행 환경에 쓸 수 없는 값이 있습니다.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{testkit::driver, work::Setup, workspace::scenario_edits::base};
    use vms_lab::{
        experiment::{Ecu, Lab},
        map::{Map, Route},
        world::Example,
    };
    use vms_vehicle::Method;

    /// The advice depends on words in the messages of the libraries. These are the real ones.
    #[test]
    fn a_refused_test_names_what_to_change() {
        type Change = fn(&mut Case);
        let changes: [(Change, &str); 9] = [
            (|c| c.step_us = 0, "계산 간격은"),
            (|c| c.duration_us += 1, "시험 시간은"),
            (|c| c.input.speed_kmh = 251., "진입 속도는"),
            (|c| c.input.controls.brake_nm = -1., "제동 세기"),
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

    fn route() -> Route {
        Route {
            road_id: "road".into(),
            reverse: false,
        }
    }

    #[test]
    fn a_refused_experiment_names_its_page() {
        type Change = fn(&mut Lab);
        let changes: [(Change, &str); 5] = [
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
    }
}
