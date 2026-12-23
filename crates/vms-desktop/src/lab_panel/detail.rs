//! Numeric settings behind the pictures.
use super::*;
use vms_lab::world::{Brake, LaneChange};
use vms_vehicle::VehicleKind;

const BODIES: [(VehicleKind, &str); 6] = [
    (VehicleKind::Sedan, "세단"),
    (VehicleKind::Suv, "SUV"),
    (VehicleKind::Hatchback, "해치백"),
    (VehicleKind::Sport, "쿠페"),
    (VehicleKind::Minivan, "미니밴"),
    (VehicleKind::Pickup, "픽업"),
];

fn lane(lateral_m: f64) -> String {
    match lateral_m {
        y if y.abs() < 0.05 => "내 차로".into(),
        y if y > 0. => format!("왼쪽 {y:.1} m"),
        y => format!("오른쪽 {:.1} m", -y),
    }
}

/// Short lines about the motion of one vehicle.
pub fn describe(t: &Traffic) -> Vec<String> {
    match &t.motion {
        Motion::Drive {
            gap_m,
            lateral_m,
            speed_kmh,
            brake,
            lane_change,
        } => {
            let place = if *gap_m < 0. {
                "내 차 앞 범퍼보다 뒤"
            } else {
                "앞"
            };
            let mut lines = vec![format!(
                "시작: {:.0} m {place}, {speed_kmh:.0} km/h",
                gap_m.abs()
            )];
            if let Some(b) = brake {
                lines.push(format!(
                    "제동: {:.1}초부터 {:.0} km/h까지",
                    b.start_s, b.final_speed_kmh
                ));
            }
            if let Some(c) = lane_change {
                lines.push(format!(
                    "차로 변경: {:.1}초부터 {:.1}초 동안\n이동: {}에서 {}로",
                    c.start_s,
                    c.duration_s,
                    lane(*lateral_m),
                    lane(c.lateral_m)
                ));
            }
            lines
        }
        Motion::Trajectory { points } => {
            let (first, last) = (points.first(), points.last());
            let [a, b] = [first, last].map(|p| p.map_or(0., |p| p.time_s));
            vec![format!(
                "기록: {}점, {a:.1}초부터 {b:.1}초까지",
                points.len()
            )]
        }
    }
}

impl Panel {
    pub(super) fn vehicle_details(&mut self, ui: &mut Ui, world: &mut World) {
        let count = world.traffic.len();
        self.vehicle = self.vehicle.min(count - 1);
        sub(ui, "주변 차량 세부");
        if count > 1
            && let Some(i) = chips(
                ui,
                "vehicle",
                count,
                Some(self.vehicle),
                |_| BLUE,
                |_| true,
                |i| world.traffic[i].id.clone(),
            )
        {
            self.vehicle = i;
        }
        let t = &mut world.traffic[self.vehicle];
        ui.push_id(("vehicle", self.vehicle), |ui| vehicle(ui, t));
    }
}

fn vehicle(ui: &mut Ui, t: &mut Traffic) {
    note(ui, &format!("이름: {}", t.id), SOFT);
    if let Some(kind) = segments(ui, "body", &BODIES, Some(t.kind), 3)
        && kind != t.kind
    {
        let size = kind.size();
        t.kind = kind;
        t.size_m = [size.length_m, size.width_m, size.height_m];
    }
    for (i, (name, range)) in [("길이", 0.3..=30.), ("너비", 0.2..=5.), ("높이", 0.3..=5.)]
        .into_iter()
        .enumerate()
    {
        field(ui, name, &mut t.size_m[i], range, 0.02, "m", 2);
    }
    if matches!(t.motion, Motion::Trajectory { .. }) {
        for text in describe(t) {
            note(ui, &text, WHITE);
        }
        note(ui, "기록된 경로는 여기서 고치지 않습니다.", DIM);
        return;
    }
    let Motion::Drive {
        gap_m,
        lateral_m,
        speed_kmh,
        brake,
        lane_change,
    } = &mut t.motion
    else {
        return;
    };
    field(ui, "시작 간격", gap_m, -500.0..=1000., 0.5, "m", 1);
    field(ui, "좌우 위치", lateral_m, -50.0..=50., 0.05, "m", 2);
    if field(ui, "속도", speed_kmh, 0.0..=300., 1., "km/h", 1)
        && let Some(b) = brake
    {
        b.final_speed_kmh = b.final_speed_kmh.min(*speed_kmh);
    }
    note(
        ui,
        "간격은 내 차 앞 범퍼에서 이 차 뒤 범퍼까지입니다. 좌우 위치는 왼쪽이 양수입니다.",
        DIM,
    );
    match segments(
        ui,
        "brake",
        &[(false, "일정 속도"), (true, "제동")],
        Some(brake.is_some()),
        2,
    ) {
        Some(true) if brake.is_none() => {
            *brake = Some(Brake {
                start_s: 3.,
                decel_mps2: 5.,
                final_speed_kmh: 0.,
            });
        }
        Some(false) => *brake = None,
        _ => {}
    }
    if let Some(b) = brake {
        field(ui, "제동 시작", &mut b.start_s, 0.0..=1e5, 0.1, "초", 1);
        field(ui, "감속도", &mut b.decel_mps2, 0.01..=12., 0.05, "m/s²", 2);
        field(
            ui,
            "제동 후 속도",
            &mut b.final_speed_kmh,
            0.0..=*speed_kmh,
            1.,
            "km/h",
            1,
        );
    }
    match segments(
        ui,
        "lane",
        &[(false, "차로 유지"), (true, "차로 변경")],
        Some(lane_change.is_some()),
        2,
    ) {
        Some(true) if lane_change.is_none() => {
            // From the side into the lane of the car, or out of it.
            *lane_change = Some(LaneChange {
                start_s: 2.,
                duration_s: 3.,
                lateral_m: if lateral_m.abs() < 0.5 { 3.5 } else { 0. },
            });
        }
        Some(false) => *lane_change = None,
        _ => {}
    }
    if let Some(c) = lane_change {
        field(ui, "변경 시작", &mut c.start_s, 0.0..=1e5, 0.1, "초", 1);
        field(ui, "변경 시간", &mut c.duration_s, 0.5..=60., 0.1, "초", 1);
        field(
            ui,
            "변경 후 위치",
            &mut c.lateral_m,
            -50.0..=50.,
            0.05,
            "m",
            2,
        );
    }
}

/// `used` by the ACC, which needs a forward view.
pub fn sensor(ui: &mut Ui, s: &mut Sensor, step_us: u32, used: bool) {
    note(ui, &format!("이름: {}", s.id), SOFT);
    sub(ui, "위치와 방향");
    let [x, y, z] = &mut s.position_m;
    field(ui, "앞뒤 x", x, -10.0..=10., 0.01, "m", 2);
    field(ui, "좌우 y", y, -3.0..=3., 0.01, "m", 2);
    field(ui, "높이 z", z, 0.0..=5., 0.01, "m", 2);
    let most = if used { 45. } else { 180. };
    field(ui, "좌우 방향", &mut s.yaw_deg, -most..=most, 1., "도", 1);
    field(ui, "상하 방향", &mut s.pitch_deg, -90.0..=90., 0.5, "도", 1);
    note(
        ui,
        "x와 y는 무게중심, z는 노면 기준입니다. 앞, 왼쪽, 위가 양수이고 상하 방향은 아래가 양수입니다.",
        DIM,
    );
    sub(ui, "보는 범위");
    field(
        ui,
        "가로 시야각",
        &mut s.horizontal_fov_deg,
        0.1..=360.,
        1.,
        "도",
        1,
    );
    field(
        ui,
        "세로 시야각",
        &mut s.vertical_fov_deg,
        0.1..=180.,
        1.,
        "도",
        1,
    );
    field(ui, "최대 거리", &mut s.range_m, 0.1..=500., 1., "m", 1);
    sub(ui, "신호 시간");
    millis(ui, "측정 주기", &mut s.period_us, step_us, 1);
    millis(ui, "전달 지연", &mut s.delay_us, step_us, 0);
    sub(ui, "잡음");
    let n = &mut s.noise;
    field(ui, "거리", &mut n.range_m, 0.0..=10., 0.01, "m", 3);
    let mut percent = n.range_ratio * 100.;
    if field(ui, "거리 비례", &mut percent, 0.0..=50., 0.1, "%", 2) {
        n.range_ratio = percent / 100.;
    }
    field(ui, "각도", &mut n.angle_deg, 0.0..=10., 0.01, "도", 3);
    if s.kind == SensorKind::Radar {
        field(
            ui,
            "상대 속도",
            &mut n.range_rate_mps,
            0.0..=10.,
            0.01,
            "m/s",
            3,
        );
    }
    let mut percent = n.miss_probability * 100.;
    if field(ui, "놓칠 확률", &mut percent, 0.0..=100., 0.5, "%", 1) {
        n.miss_probability = percent / 100.;
    }
    note(ui, "거리, 각도, 속도 잡음은 표준편차입니다.", DIM);
}

pub fn acc_sensor(ui: &mut Ui, acc: &mut Acc, sensors: &[Sensor], step_us: u32) {
    note(ui, "앞차를 볼 센서", SOFT);
    if let Some(i) = chips(
        ui,
        "acc-sensor",
        sensors.len(),
        sensors.iter().position(|s| s.id == acc.sensor),
        |i| kind_color(sensors[i].kind),
        |i| layouts::suits_acc(&sensors[i]),
        |i| kind_name(sensors[i].kind).into(),
    ) {
        acc.sensor = sensors[i].id.clone();
        align_acc(acc, sensors, step_us);
    }
}

pub fn acc(ui: &mut Ui, acc: &mut Acc, sensors: &[Sensor], case: &Case) {
    sub(ui, "ACC 세부");
    field(
        ui,
        "시간 간격",
        &mut acc.time_gap_s,
        0.5..=5.,
        0.05,
        "초",
        2,
    );
    field(
        ui,
        "정지 간격",
        &mut acc.standstill_m,
        1.0..=20.,
        0.1,
        "m",
        1,
    );
    for (name, value, high, unit) in [
        ("최대 가속", &mut acc.max_accel_mps2, 4., "m/s²"),
        ("최대 감속", &mut acc.max_decel_mps2, 8., "m/s²"),
        ("최대 저크", &mut acc.max_jerk_mps3, 50., "m/s³"),
    ] {
        field(ui, name, value, 0.1..=high, 0.05, unit, 2);
    }
    for (name, value, low, unit) in [
        ("속도 이득", &mut acc.speed_gain, 0.01, "1/s"),
        ("간격 이득", &mut acc.gap_gain, 0.01, "1/s²"),
        ("접근 이득", &mut acc.rate_gain, 0., "1/s"),
    ] {
        field(ui, name, value, low..=5., 0.01, unit, 2);
    }
    millis(ui, "제어 주기", &mut acc.period_us, case.step_us, 1);
    millis(ui, "신호 유효", &mut acc.timeout_us, case.step_us, 1);
    let mut fresh = Acc {
        sensor: acc.sensor.clone(),
        set_speed_kmh: acc.set_speed_kmh,
        ..Acc::default()
    };
    align_acc(&mut fresh, sensors, case.step_us);
    if wide(ui, "acc-reset", "ACC 기본값 복원", *acc != fresh) {
        *acc = fresh;
    }
    note(ui, "복원해도 목표 속도와 센서 선택은 유지합니다.", DIM);
}
