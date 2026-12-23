//! The details of a command: angles, torques, times, shapes and grip as numbers.
use super::{Kind, Scope, graph::tile, strength::*, wave_form::*};
use crate::ui::{form::*, widgets::*};
use eframe::egui::*;
use vms_vehicle::{
    Controls,
    wave::{GripChange, Wave},
};

const TILE_H: f32 = 58.;

/// A number that is limited only when the user changes it.
#[allow(clippy::too_many_arguments)]
fn number(
    ui: &mut Ui,
    name: &str,
    value: &mut f64,
    scale: f64,
    [low, high]: [f64; 2],
    drag: f64,
    unit: &str,
    decimals: usize,
) -> bool {
    let mut shown = *value * scale;
    let changed = field(ui, name, &mut shown, drag, unit, decimals).changed();
    if changed && shown.is_finite() {
        *value = (shown / scale).clamp(low, high);
    }
    changed
}

fn wave_details(ui: &mut Ui, scope: &Scope, kind: Kind, c: &mut Controls) {
    let old = c.waves()[kind as usize];
    let mut w = old;
    let steer = kind == Kind::Steer;
    let current = Form::of(&w);
    let offered: Vec<_> = FORMS
        .into_iter()
        .filter(|&s| steer || matches!(s, Form::Ramp | Form::Pulse | Form::Sine) || s == current)
        .collect();
    for row in offered.chunks(2) {
        let r = ui.allocate_space(vec2(ui.available_width(), TILE_H)).1;
        let width = 0.5 * (r.width() - 6.);
        for (i, &shape) in row.iter().enumerate() {
            let cell = rect(r.left() + i as f32 * (width + 6.), r.top(), width, TILE_H);
            if tile(ui, kind, shape, cell, shape == current) && shape != current {
                w = convert(w, shape, scope.duration(), !steer);
            }
        }
    }
    const EDGE: [f64; 2] = [0.01, 1_000.];
    const HOLD: [f64; 2] = [0., 1_000.];
    const HZ: [f64; 2] = [0.01, 20.];
    let mut time = |name: &str, value: &mut f64, range| {
        number(ui, name, value, 1., range, 0.02, "초", 2);
    };
    let begin = "시작 시각";
    const START: [f64; 2] = [0., 100_000.];
    match &mut w {
        Wave::Ramp { start_s, rise_s } => {
            time(begin, start_s, START);
            time("걸리는 시간", rise_s, EDGE);
        }
        Wave::Pulse {
            start_s,
            rise_s,
            hold_s,
            fall_s,
        } => {
            time(begin, start_s, START);
            time("걸리는 시간", rise_s, EDGE);
            time("유지 시간", hold_s, HOLD);
            time("놓는 시간", fall_s, EDGE);
        }
        Wave::Sine {
            start_s,
            frequency_hz,
            cycles,
        } => {
            time(begin, start_s, START);
            if !steer && *cycles == 0.5 {
                let mut length = 0.5 / *frequency_hz;
                if number(
                    ui,
                    "전체 시간",
                    &mut length,
                    1.,
                    [0.025, 50.],
                    0.02,
                    "초",
                    2,
                ) {
                    *frequency_hz = (0.5 / length).clamp(HZ[0], HZ[1]);
                }
            } else {
                frequency(ui, "빠르기", frequency_hz);
                if number(ui, "반복 횟수", cycles, 1., [0.5, 1_000.], 0.05, "회", 1) {
                    *cycles = (2. * *cycles).round().max(1.) / 2.;
                }
                period(ui, *frequency_hz);
            }
        }
        Wave::PairedSine {
            start_s,
            frequency_hz,
            gap_s,
        } => {
            time(begin, start_s, START);
            time("사이 시간", gap_s, HOLD);
            frequency(ui, "빠르기", frequency_hz);
            period(ui, *frequency_hz);
        }
        Wave::SineDwell {
            start_s,
            frequency_hz,
            dwell_s,
        } => {
            time(begin, start_s, START);
            time("멈추는 시간", dwell_s, HOLD);
            frequency(ui, "빠르기", frequency_hz);
            period(ui, *frequency_hz);
        }
        Wave::Chirp {
            start_s,
            from_hz,
            to_hz,
            length_s,
            taper_s,
        } => {
            time(begin, start_s, START);
            time("전체 시간", length_s, [0.02, 1_000.]);
            time("서서히 구간", taper_s, EDGE);
            frequency(ui, "처음 빠르기", from_hz);
            frequency(ui, "끝 빠르기", to_hz);
        }
    }
    if w != old {
        if let Wave::Chirp {
            length_s, taper_s, ..
        } = &mut w
        {
            *taper_s = taper_s.min(0.5 * *length_s);
        }
        edit(c, |p| *kind.wave(p) = Some(w));
    }
}

fn frequency(ui: &mut Ui, name: &str, hz: &mut f64) {
    number(ui, name, hz, 1., [0.01, 20.], 0.01, "Hz", 2);
}

fn period(ui: &mut Ui, hz: f64) {
    note(ui, &format!("좌우로 한 번 오가는 데 {:.2}초", 1. / hz));
}

pub(super) fn steer_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "핸들 조작의 각도와 시간");
    const ANGLE: [f64; 2] = [-45., 45.];
    number(
        ui,
        "앞바퀴 각도",
        &mut c.front_steer_deg,
        1.,
        ANGLE,
        0.05,
        "°",
        2,
    );
    number(
        ui,
        "뒷바퀴 각도",
        &mut c.rear_steer_deg,
        1.,
        ANGLE,
        0.05,
        "°",
        2,
    );
    note(
        ui,
        "핸들이 아니라 바퀴가 꺾인 각도입니다. 양수는 왼쪽입니다.",
    );
    wave_details(ui, scope, Kind::Steer, c);
}

pub(super) fn drive_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "가속의 세기와 시간");
    let params = &scope.case.params;
    let v = speed(scope.case);
    // With both at zero the value does not tell the type. Remember the last
    // one, so that dragging a torque through zero does not swap the field.
    let memory = ui.id().with("drive-by-pedal");
    let pedal = match drive_of(c) {
        Drive::Pedal(_) => true,
        Drive::Torque([0., 0.]) => {
            params.design.is_some() && ui.data(|d| d.get_temp(memory)).unwrap_or(true)
        }
        Drive::Torque(_) => false,
    };
    let mut pick = pedal;
    if params.design.is_some() {
        choice(
            ui,
            "drive-type",
            &[(true, "가속 페달"), (false, "바퀴 토크")],
            &mut pick,
        );
        if pick != pedal {
            // Carry the present strength over to the other type.
            let old = drive_of(c);
            if old != Drive::Torque([0.; 2]) {
                let torque = axle_torque(params, v, old);
                set_drive(
                    c,
                    if pick {
                        let full = axle_torque(params, v, Drive::Pedal(1.));
                        let share = (torque[0] + torque[1]) / (full[0] + full[1]).max(1.);
                        Drive::Pedal(share.clamp(0.01, 1.))
                    } else {
                        Drive::Torque(torque.map(|x| x.round()))
                    },
                );
            }
        }
        ui.data_mut(|d| d.insert_temp(memory, pick));
    }
    if pick {
        let mut value = match drive_of(c) {
            Drive::Pedal(x) => x,
            Drive::Torque(_) => 0.,
        };
        if number(ui, "페달 밟기", &mut value, 100., [0., 1.], 0.5, "%", 1) {
            set_drive(c, Drive::Pedal(value));
        }
        note(
            ui,
            "동력 종류와 속도에 따라 바퀴에 전달되는 힘이 달라집니다.",
        );
    } else {
        let mut torque = [c.front_drive_nm, c.rear_drive_nm];
        const TORQUE: [f64; 2] = [-10_000., 10_000.];
        let front = number(ui, "앞바퀴 토크", &mut torque[0], 1., TORQUE, 5., "N m", 0);
        let rear = number(ui, "뒷바퀴 토크", &mut torque[1], 1., TORQUE, 5., "N m", 0);
        if front || rear {
            set_drive(c, Drive::Torque(torque));
        }
        note(
            ui,
            "바퀴 한 개에 거는 힘입니다. 속도가 올라가도 줄지 않습니다.",
        );
    }
    wave_details(ui, scope, Kind::Drive, c);
}

pub(super) fn brake_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "제동의 세기와 시간");
    number(
        ui,
        "앞바퀴 제동",
        &mut c.brake_nm,
        1.,
        [0., 20_000.],
        5.,
        "N m",
        0,
    );
    let mut ratio = c.program.map_or(1., |p| p.rear_brake_ratio);
    if number(ui, "뒷바퀴 비율", &mut ratio, 100., [0., 1.], 0.5, "%", 0) {
        edit(c, |p| p.rear_brake_ratio = ratio);
    }
    pair(ui, "뒷바퀴 제동", &format!("{:.0} N m", c.brake_nm * ratio));
    note(
        ui,
        "바퀴 한 개에 거는 힘입니다. 뒷바퀴가 먼저 잠기면 차가 돌 수 있어 보통 앞을 더 세게 합니다.",
    );
    wave_details(ui, scope, Kind::Brake, c);
}

pub(super) fn grip_details(ui: &mut Ui, scope: &Scope, c: &mut Controls) {
    group(ui, "좌우 노면의 접지력");
    let mut p = c.program.unwrap_or_default();
    // The model needs a friction of 0.05; stay clear of rounding.
    let low = (0.0501 / scope.case.params.mu).clamp(0.1, 1.);
    let sides = |ui: &mut Ui, grip: &mut [f64; 2], names: [&str; 2]| {
        for (value, name) in grip.iter_mut().zip(names) {
            number(ui, name, value, 100., [low, 1.], 0.5, "%", 0);
        }
    };
    sides(ui, &mut p.grip, ["왼쪽 바퀴", "오른쪽 바퀴"]);
    note(ui, "100%는 차량 제원의 마찰계수를 그대로 쓴다는 뜻입니다.");
    let changes = p.grip_after.is_some();
    let mut pick = changes;
    choice(
        ui,
        "grip-change",
        &[(false, "계속 같음"), (true, "도중에 바뀜")],
        &mut pick,
    );
    if pick != changes {
        p.grip_after = pick.then(|| GripChange {
            start_s: tidy(0.5 * scope.duration()),
            rise_s: 0.2,
            grip: [0.3_f64.max(low); 2],
        });
    }
    if let Some(after) = &mut p.grip_after {
        number(
            ui,
            "바뀌는 시각",
            &mut after.start_s,
            1.,
            [0., 100_000.],
            0.02,
            "초",
            2,
        );
        number(
            ui,
            "걸리는 시간",
            &mut after.rise_s,
            1.,
            [0.01, 1_000.],
            0.02,
            "초",
            2,
        );
        sides(ui, &mut after.grip, ["바뀐 왼쪽", "바뀐 오른쪽"]);
    }
    if p != c.program.unwrap_or_default() {
        c.program = Some(p);
    }
}
