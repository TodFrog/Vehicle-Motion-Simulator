//! The first view of a command: its strength, its direction and what that means on the road.
use super::{Kind, Scope, graph::graph, strength::*, wave_form::start_of};
use crate::ui::{form::*, names, theme::*};
use eframe::egui::*;
use vms_vehicle::{Controls, GRAVITY};

pub(super) fn basic(
    ui: &mut Ui,
    scope: &Scope,
    reference: &Reference,
    kind: Kind,
    c: &mut Controls,
) {
    let level = reference.level(kind, c);
    let mut pick = level;
    choice(
        ui,
        ["steer-level", "drive-level", "brake-level"][kind as usize],
        &kind.levels(),
        &mut pick,
    );
    if pick != level
        && let Some(level) = pick
    {
        reference.set_level(kind, level, c, scope.duration());
    }
    if !kind.active(c) {
        return;
    }
    if pick.is_none() {
        note(ui, "세부 설정에서 직접 정한 세기입니다.");
    }
    if kind == Kind::Steer {
        steer_basic(ui, reference, c);
    }
    let strongest = match kind {
        Kind::Steer => main_angle(reference.steer),
        Kind::Drive => match reference.drive {
            Drive::Pedal(x) => x,
            Drive::Torque(x) => x[0].abs().max(x[1].abs()),
        },
        Kind::Brake => reference.brake_nm,
    } * reference.factor(kind, 3);
    let amplitude = match kind {
        Kind::Steer => main_angle([c.front_steer_deg, c.rear_steer_deg]),
        Kind::Drive => match drive_of(c) {
            Drive::Pedal(x) => x,
            Drive::Torque(x) => x[0].abs().max(x[1].abs()),
        },
        Kind::Brake => c.brake_nm,
    };
    // Different units after a change of type in the details: full height.
    let comparable = reference.ratio(kind, c).is_some();
    let height = if comparable {
        (amplitude / strongest).clamp(0.15, 1.)
    } else {
        1.
    };
    graph(ui, scope, kind, c, height);
    let wave = c.waves()[kind as usize];
    message(ui, &words(scope, kind, c));
    let (start, end, duration) = (start_of(&wave), wave.settled_s(), scope.duration());
    if start >= duration {
        warn(
            ui,
            &format!(
                "{start:.1}초에 시작하지만 시험은 {duration:.1}초에 끝나 동작이 나타나지 않습니다."
            ),
        );
    } else if end > duration + 1e-9 {
        warn(
            ui,
            &format!(
                "동작은 {end:.1}초에 끝나지만 시험은 {duration:.1}초에 끝납니다. 시험 시간을 늘리세요."
            ),
        );
    }
}

fn warn(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font(12.5)).color(BAD));
}

fn steer_basic(ui: &mut Ui, reference: &Reference, c: &mut Controls) {
    let angles = [c.front_steer_deg, c.rear_steer_deg];
    // Rear wheels that steer right turn the car left.
    let left = if angles[0] != 0. {
        angles[0] > 0.
    } else {
        angles[1] < 0.
    };
    let mut pick = left;
    choice(
        ui,
        "steer-side",
        &[(true, "왼쪽"), (false, "오른쪽")],
        &mut pick,
    );
    if pick != left {
        // Subtracting keeps an unused axle at plain zero.
        c.front_steer_deg = 0. - c.front_steer_deg;
        c.rear_steer_deg = 0. - c.rear_steer_deg;
    }
    let [front, rear] = [c.front_steer_deg, c.rear_steer_deg];
    let mode = (front != 0.).then_some({
        if rear == 0. {
            0_i8
        } else if (rear > 0.) == (front > 0.) {
            1
        } else {
            -1
        }
    });
    ui.add_space(2.);
    ui.label(RichText::new("뒷바퀴").font(font(12.5)).color(SOFT));
    let mut next = mode;
    choice(
        ui,
        "steer-rear",
        &[
            (Some(0), "고정"),
            (Some(1), "같은 쪽"),
            (Some(-1), "반대쪽"),
        ],
        &mut next,
    );
    if next != mode
        && let Some(mode) = next
    {
        // From rear-only steering, turn the same way with the front wheels.
        let front = if front != 0. { front } else { -rear };
        let [base_front, base_rear] = reference.steer;
        let base = if base_front == 0. {
            0.
        } else {
            base_rear / base_front
        };
        let sign = f64::from(mode);
        let share = if base * sign > 0. { base } else { 0.3 * sign };
        c.front_steer_deg = front;
        c.rear_steer_deg = if mode == 0 {
            0.
        } else {
            (share * front).clamp(-45., 45.)
        };
    }
    note(
        ui,
        match next {
            Some(1) => "빠른 속도에서 차체가 덜 돌며 옆으로 옮겨갑니다.",
            Some(-1) => "느린 속도에서 더 작은 원으로 돕니다.",
            Some(_) => "일반 승용차처럼 앞바퀴만 움직입니다.",
            None => "이 시험은 뒷바퀴만 움직입니다.",
        },
    );
}

/// What the strength means on the road, in everyday units.
fn words(scope: &Scope, kind: Kind, c: &Controls) -> String {
    let (p, v) = (&scope.case.params, speed(scope.case));
    let [grip_x, grip_y] = friction(p, c);
    match kind {
        Kind::Steer => {
            if v < 0.3 {
                return "서 있는 차는 핸들을 돌려도 방향이 바뀌지 않습니다.".into();
            }
            let share = lateral(p, v, c) / GRAVITY;
            if share > 0.9 * grip_y {
                "타이어가 버틸 수 있는 한계에 가까워 미끄러질 수 있습니다.".into()
            } else if share < 0.01 {
                "차가 거의 돌지 않는 세기입니다.".into()
            } else {
                format!(
                    "이대로 계속 돌면 몸무게의 약 {:.0}%만큼 옆으로 쏠립니다.",
                    100. * share
                )
            }
        }
        Kind::Drive => {
            let drive = drive_of(c);
            let source = match (drive, p.design) {
                (Drive::Pedal(x), Some(design)) => {
                    format!("{}, 페달 {:.0}%. ", names::engine(design.power), 100. * x)
                }
                _ => "바퀴를 직접 돌리는 힘. ".into(),
            };
            let torque = axle_torque(p, v, drive);
            let accel = 2. * (torque[0] + torque[1]) / (mass(p) * p.wheel_radius_m);
            let effect = if slips(p, v, drive, 1., grip_x) {
                "바퀴가 헛돌 수 있습니다.".into()
            } else if accel < 0. {
                format!("1초마다 시속 약 {:.0} km씩 느려집니다.", -3.6 * accel)
            } else {
                format!(
                    "처음에는 1초마다 시속 약 {:.0} km씩 빨라집니다.",
                    3.6 * accel
                )
            };
            source + &effect
        }
        Kind::Brake => {
            let decel = deceleration(p, c);
            if v < 0.3 && !Kind::Drive.active(c) {
                "이미 서 있어 속도가 바뀌지 않습니다.".into()
            } else if decel > 0.95 * grip_x * GRAVITY {
                "타이어가 버틸 수 있는 한계에 가까워 바퀴가 잠길 수 있습니다.".into()
            } else {
                format!("1초마다 시속 약 {:.0} km씩 느려집니다.", 3.6 * decel)
            }
        }
    }
}
