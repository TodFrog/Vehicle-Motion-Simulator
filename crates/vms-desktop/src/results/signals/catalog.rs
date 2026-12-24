//! The signals of a run that a graph can show, in the order of the list. A new signal is one more
//! entry in `signals!`. The settings file stores the identifiers, so they must not change.
use vms_runner::full::{Case, Sample};
use vms_vehicle::idx;

pub struct Row {
    pub id: Signal,
    /// Open question where the comparison uses another name, see `METRICS` in `compare/data.rs`.
    pub name: &'static str,
    pub unit: &'static str,
    pub at: fn(&Sample) -> f64,
    pub help: &'static str,
}

macro_rules! signals {
    ($($id:ident: $name:literal, $unit:literal, $at:expr, $help:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Signal {
            $($id,)*
        }
        pub(super) const SIGNALS: &[Row] = &[$(Row {
            id: Signal::$id,
            name: $name,
            unit: $unit,
            at: $at,
            help: $help,
        },)*];
    };
}

const PITCH: &str = "차체 앞이 내려가고 뒤가 올라가는 방향이 양수입니다.";
const ROLL: &str = "차체 왼쪽이 올라가고 오른쪽이 내려가는 방향이 양수입니다.";
const YAW: &str = "차량 앞부분이 왼쪽으로 도는 방향이 양수입니다.";
const LOAD: &str = "노면이 바퀴를 위로 미는 힘입니다. 0이면 수직하중이 없습니다.";
const STEER: &str = "바퀴가 차체에 대해 실제로 향하는 각도입니다. 왼쪽이 양수입니다.";
const TORQUE: &str = "구동 토크와 제동 토크를 합한 값입니다. 가속 페달을 놓으면 달라집니다.";
const SLIP: &str =
    "바퀴 둘레와 노면의 상대적인 속도 차이입니다. 구동할 때 양수, 제동할 때 음수입니다.";
const SLIP_ANGLE: &str = "바퀴가 향하는 방향과 바퀴가 움직이는 방향 사이의 각도입니다. 왼쪽 횡력을 내는 쪽이 양수입니다.";

// Identifier: name, unit, value in a sample, explanation.
signals! {
    Vertical: "차체 수직가속도", "m/s²", |s| s.obs.body_az_mps2,
        "차체가 위아래로 가속하는 정도입니다. 요철을 넘는 동안의 충격을 봅니다.";
    Pitch: "피치각 (앞뒤 기울기)", "°", |s| s.state[idx::PITCH].to_degrees(),
        PITCH;
    Roll: "롤각 (좌우 기울기)", "°", |s| s.state[idx::ROLL].to_degrees(),
        ROLL;
    Heave: "히브 (상하 변위)", "mm", |s| s.state[idx::Z] * 1000.,
        "평지에서 정지한 높이와 비교한 차체 무게중심의 상하 이동입니다.";
    Longitudinal: "종가속도 (앞뒤)", "m/s²", |s| s.obs.body_ax_mps2,
        "차량 앞쪽이 양수이고 제동 중에는 보통 음수입니다.";
    Lateral: "횡가속도 (좌우)", "m/s²", |s| s.obs.body_ay_mps2,
        "차량 왼쪽으로 가속할 때 양수입니다.";
    YawRate: "요 각속도 (회전)", "°/s", |s| s.state[idx::R].to_degrees(),
        YAW;
    Speed: "주행 속도", "km/h", |s| s.state[idx::VX].hypot(s.state[idx::VY]) * 3.6,
        "평면 속도의 크기입니다. 후진해도 양수로 표시합니다.";
    LeftLoad: "왼쪽 앞바퀴 하중", "N", |s| s.obs.tire_fz_n[0],
        LOAD;
    RightLoad: "오른쪽 앞바퀴 하중", "N", |s| s.obs.tire_fz_n[1],
        LOAD;
    RearLeftLoad: "왼쪽 뒷바퀴 하중", "N", |s| s.obs.tire_fz_n[2],
        LOAD;
    RearRightLoad: "오른쪽 뒷바퀴 하중", "N", |s| s.obs.tire_fz_n[3],
        LOAD;
    MinimumLoad: "네 바퀴 최소 하중", "N", |s| s.obs.tire_fz_n.into_iter().fold(f64::INFINITY, f64::min),
        "매 순간 네 바퀴 중 가장 작은 수직하중입니다. 0이면 한 바퀴 이상이 노면을 누르지 못합니다.";
    FrontLoadDifference: "앞바퀴 좌우 하중차", "N", |s| s.obs.tire_fz_n[0] - s.obs.tire_fz_n[1],
        "왼쪽 앞바퀴 하중에서 오른쪽 앞바퀴 하중을 뺀 값입니다. 왼쪽에 더 많이 실리면 양수입니다.";
    FrontRoad: "왼쪽 앞 노면", "mm", |s| s.obs.road_m[0] * 1000.,
        "현재 앞 왼쪽 바퀴 아래의 노면 높이입니다.";
    Compression: "왼쪽 앞 현가 압축", "mm", |s| s.obs.compression_m[0] * 1000.,
        "정적 평형에서 현가장치가 더 눌리면 양수입니다.";
    FrontSteer: "왼쪽 앞 조향각", "°", |s| s.obs.steer_rad[0].to_degrees(),
        STEER;
    RearSteer: "왼쪽 뒤 조향각", "°", |s| s.obs.steer_rad[2].to_degrees(),
        STEER;
    FrontTorque: "왼쪽 앞 순토크", "N·m", |s| s.obs.wheel_torque_nm[0],
        TORQUE;
    RearTorque: "왼쪽 뒤 순토크", "N·m", |s| s.obs.wheel_torque_nm[2],
        TORQUE;
    LongitudinalSlip: "왼쪽 앞 슬립률", "%", |s| s.obs.slip_ratio[0] * 100.,
        SLIP;
    RightSlip: "오른쪽 앞 슬립률", "%", |s| s.obs.slip_ratio[1] * 100.,
        SLIP;
    RearLeftSlip: "왼쪽 뒤 슬립률", "%", |s| s.obs.slip_ratio[2] * 100.,
        SLIP;
    RearRightSlip: "오른쪽 뒤 슬립률", "%", |s| s.obs.slip_ratio[3] * 100.,
        SLIP;
    SlipAngle: "왼쪽 앞 슬립각", "°", |s| s.obs.slip_angle_rad[0].to_degrees(),
        SLIP_ANGLE;
    RearSlipAngle: "왼쪽 뒤 슬립각", "°", |s| s.obs.slip_angle_rad[2].to_degrees(),
        SLIP_ANGLE;
    BodyY: "옆 위치 (전역 Y)", "m", |s| s.state[idx::Y],
        "출발 지점의 왼쪽으로 얼마나 이동했는지 보여줍니다.";
    LeftLateralForce: "왼쪽 앞 횡력", "N", |s| s.obs.tire_fy_n[0],
        "바퀴를 기준으로 왼쪽으로 작용하는 타이어 힘이 양수입니다.";
    LeftLongitudinalForce: "왼쪽 앞 종력", "N", |s| s.obs.tire_fx_n[0],
        "바퀴를 기준으로 앞쪽으로 작용하는 타이어 힘이 양수입니다.";
    RollRate: "롤 각속도", "°/s", |s| s.state[idx::P].to_degrees(),
        ROLL;
    PitchRate: "피치 각속도", "°/s", |s| s.state[idx::Q].to_degrees(),
        PITCH;
    Heading: "요각 (주행 방향)", "°", |s| s.state[idx::YAW].to_degrees(),
        YAW;
}

impl Signal {
    pub const fn row(self) -> &'static Row {
        &SIGNALS[self as usize]
    }
    /// Match the catalog's "what to watch" to the completed run. An explicit
    /// choice always wins and a custom case falls back to its actual inputs.
    pub(super) fn for_scenario(case: &Case) -> Option<[Self; 2]> {
        use Signal::*;
        let rear = if case.input.controls.program.is_some_and(|p| p.pedal > 0.) {
            case.params
                .design
                .is_some_and(|d| d.driven == vms_vehicle::catalog::Driven::Rear)
        } else {
            case.input.controls.rear_drive_nm.abs() > case.input.controls.front_drive_nm.abs()
        };
        Some(match case.case_id.as_str() {
            "bump-both" => [Vertical, Pitch],
            "bump-left" | "bump-right" => [Roll, FrontLoadDifference],
            "pothole-left" | "washboard" => [LeftLoad, Vertical],
            "step-up" | "bump-series" | "wave-long" => [Heave, Vertical],
            "speed-hump" => [Pitch, Compression],
            "wave-roll" => [Roll, RollRate],
            "wave-pitch" => [Pitch, Heave],
            "road-sweep" | "bridge-joints" | "rough-paved" => [Vertical, FrontRoad],
            "rough-broken" => [RollRate, MinimumLoad],
            "bump-oblique" => [Roll, Pitch],
            "brake-straight" | "launch" => [Pitch, Speed],
            "cruise-flat" => [Longitudinal, Speed],
            "accel-full" => [if rear { RearTorque } else { FrontTorque }, Longitudinal],
            "pedal-tip" | "brake-release" => [Longitudinal, Pitch],
            "brake-hard" | "slippery-brake" | "brake-to-ice" => [LongitudinalSlip, Longitudinal],
            "accel-brake" => [LeftLoad, Speed],
            "lane-single" | "lane-in-phase" | "turn-corner" => [BodyY, Heading],
            "lane-double" => [BodyY, Roll],
            "sine-dwell" | "steer-sweep" | "steer-step" | "steer-pulse" => [FrontSteer, YawRate],
            "slalom" => [YawRate, Roll],
            "steer-four-wheel" | "steer-rear" | "circle-steady" | "turn-counter-phase" => {
                [Lateral, YawRate]
            }
            "circle-tighten" | "slippery-lane" => [SlipAngle, YawRate],
            "brake-in-turn" => [Longitudinal, YawRate],
            "turn-in-braking" | "turn-over-pothole" => [LeftLateralForce, YawRate],
            "power-in-turn" => [SlipAngle, RearSlipAngle],
            "lift-in-turn" => [YawRate, RearLeftLoad],
            "brake-over-bump" => [LeftLoad, LongitudinalSlip],
            "slippery-launch" => [if rear { RearLeftSlip } else { LongitudinalSlip }, Speed],
            "split-brake" => [Heading, YawRate],
            "split-launch" if rear => [RearLeftSlip, RearRightSlip],
            "split-launch" => [LongitudinalSlip, RightSlip],
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(signal: Signal, s: &Sample) -> f64 {
        (signal.row().at)(s)
    }

    #[test]
    fn recommendations_cover_the_library_and_follow_the_driven_axle() {
        use vms_vehicle::catalog::Driven;
        let mut case = crate::workspace::scenario_edits::base();
        for test in crate::app::PRESETS {
            case.case_id = test.id.into();
            let [a, b] = Signal::for_scenario(&case).expect(test.id);
            assert_ne!(a, b, "{}", test.id);
            assert!(a.row().id == a && b.row().id == b);
        }
        let mut start = vms_runner::full::scenarios::apply(
            vms_runner::full::scenarios::find("split-launch").unwrap(),
            &case,
        )
        .unwrap();
        for (axle, pair) in [
            (Driven::Front, [Signal::LongitudinalSlip, Signal::RightSlip]),
            (Driven::Rear, [Signal::RearLeftSlip, Signal::RearRightSlip]),
        ] {
            start.params.design.as_mut().unwrap().driven = axle;
            assert_eq!(Signal::for_scenario(&start), Some(pair));
        }
        start.case_id = "custom".into();
        assert_eq!(Signal::for_scenario(&start), None);
    }
    #[test]
    fn published_channels_keep_the_wheel_and_sign_conventions() {
        let c = crate::app::preset(3);
        let run = vms_runner::full::preview(&c).unwrap();
        let s = &run[950];
        assert!(at(Signal::FrontSteer, s) > 0. && at(Signal::RearSteer, s) < 0.);
        assert_eq!(at(Signal::FrontSteer, s), s.obs.steer_rad[0].to_degrees());
        assert_eq!(at(Signal::RearTorque, s), s.obs.wheel_torque_nm[2]);
        assert_eq!(at(Signal::LongitudinalSlip, s), s.obs.slip_ratio[0] * 100.);
        assert_eq!(at(Signal::BodyY, s), s.state[idx::Y]);
        let mut distinct = *s;
        distinct.obs.slip_ratio = [-0.1, 0.25, 0.5, -0.75];
        distinct.obs.tire_fz_n = [1250., 1500., 2150., 360.];
        distinct.obs.slip_angle_rad[2] = -0.042;
        assert_eq!(at(Signal::RightSlip, &distinct), 25.);
        assert_eq!(at(Signal::RearLeftSlip, &distinct), 50.);
        assert_eq!(at(Signal::RearRightSlip, &distinct), -75.);
        assert_eq!(
            at(Signal::RearSlipAngle, &distinct),
            (-0.042_f64).to_degrees()
        );
        assert_eq!(at(Signal::RearLeftLoad, &distinct), 2150.);
        assert_eq!(at(Signal::RearRightLoad, &distinct), 360.);
        assert_eq!(at(Signal::MinimumLoad, &distinct), 360.);
        assert_eq!(at(Signal::FrontLoadDifference, &distinct), -250.);
        let mut labels = std::collections::HashSet::new();
        for signal in SIGNALS {
            assert!(labels.insert(signal.name));
            assert!(!signal.help.is_empty() && !signal.unit.is_empty());
            assert!((signal.at)(s).is_finite());
        }
    }

    #[test]
    fn the_settings_file_keeps_its_signal_names() {
        let ids: Vec<_> = SIGNALS.iter().map(|row| row.id).collect();
        let names = [
            "vertical",
            "pitch",
            "roll",
            "heave",
            "longitudinal",
            "lateral",
            "yaw_rate",
            "speed",
            "left_load",
            "right_load",
            "rear_left_load",
            "rear_right_load",
            "minimum_load",
            "front_load_difference",
            "front_road",
            "compression",
            "front_steer",
            "rear_steer",
            "front_torque",
            "rear_torque",
            "longitudinal_slip",
            "right_slip",
            "rear_left_slip",
            "rear_right_slip",
            "slip_angle",
            "rear_slip_angle",
            "body_y",
            "left_lateral_force",
            "left_longitudinal_force",
            "roll_rate",
            "pitch_rate",
            "heading",
        ];
        assert_eq!(serde_json::to_value(ids).unwrap(), serde_json::json!(names));
    }
}
