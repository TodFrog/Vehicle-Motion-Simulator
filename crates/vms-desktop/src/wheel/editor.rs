//! Manual mapping. Edits a draft; the panel decides when it is used.
use super::*;
use vms_wheel::DeviceInfo;

pub fn show(ui: &mut Ui, c: &mut Calibration, device: &DeviceInfo, raw: &Axes) {
    let s = &mut c.steering;
    note_in(ui, "핸들", WHITE);
    axis(ui, "핸들 축", &mut s.axis, device);
    let now = raw[s.axis as usize];
    point(ui, "왼쪽 끝", &mut s.left, now);
    point(ui, "가운데", &mut s.center, now);
    point(ui, "오른쪽 끝", &mut s.right, now);
    if wide(ui, "좌우 반전", true) {
        std::mem::swap(&mut s.left, &mut s.right);
    }
    shape(ui, "핸들", &mut s.shape);

    ui.add_space(4.);
    note_in(ui, "페달", WHITE);
    let mut combined = matches!(c.pedals, Pedals::Combined { .. });
    if ui
        .checkbox(&mut combined, "두 페달이 한 축을 함께 사용")
        .changed()
    {
        c.pedals = convert(c.pedals, c.steering.axis, device);
    }
    match &mut c.pedals {
        Pedals::Separate { throttle, brake } => {
            pedal(ui, "가속", throttle, device, raw);
            pedal(ui, "브레이크", brake, device, raw);
        }
        Pedals::Combined {
            axis: a,
            throttle,
            released,
            brake,
            shape: s,
        } => {
            axis(ui, "페달 축", a, device);
            let now = raw[*a as usize];
            point(ui, "가속 끝", throttle, now);
            point(ui, "뗀 상태", released, now);
            point(ui, "브레이크 끝", brake, now);
            if wide(ui, "가속과 브레이크 반전", true) {
                std::mem::swap(throttle, brake);
            }
            shape(ui, "페달", s);
            note_in(
                ui,
                "이 방식에서는 두 페달을 함께 밟은 상태를 구분할 수 없습니다.",
                SOFT,
            );
        }
    }
}

fn pedal(ui: &mut Ui, name: &str, p: &mut Pedal, device: &DeviceInfo, raw: &Axes) {
    ui.push_id(name, |ui| {
        axis(ui, &format!("{name} 축"), &mut p.axis, device);
        let now = raw[p.axis as usize];
        point(ui, "뗀 상태", &mut p.released, now);
        point(ui, "끝까지", &mut p.pressed, now);
        if wide(ui, &format!("{name} 방향 반전"), true) {
            std::mem::swap(&mut p.released, &mut p.pressed);
        }
        shape(ui, name, &mut p.shape);
    });
}

fn row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [66., 24.],
            Label::new(RichText::new(name).font(font(12.)).color(SOFT)),
        );
        add(ui);
    });
}

fn axis(ui: &mut Ui, name: &str, axis: &mut Axis, device: &DeviceInfo) {
    row(ui, name, |ui| {
        ComboBox::from_id_salt(name)
            .width(70.)
            .selected_text(format!("{}축", axis.name()))
            .show_ui(ui, |ui| {
                for a in Axis::ALL {
                    if device.axes[a as usize] {
                        ui.selectable_value(axis, a, format!("{}축", a.name()));
                    }
                }
            });
    });
}

/// A calibrated position with a button that stores the current one.
fn point(ui: &mut Ui, name: &str, value: &mut f64, now: Option<f64>) {
    row(ui, name, |ui| {
        ui.add(
            DragValue::new(value)
                .range(0. ..=1.)
                .speed(0.005)
                .fixed_decimals(2),
        );
        let button = ui.add_enabled(now.is_some(), Button::new("현재 값"));
        if let (true, Some(now)) = (button.clicked(), now) {
            *value = now;
        }
    });
}

fn shape(ui: &mut Ui, name: &str, s: &mut Shape) {
    let mut slider = |label: &str, value: &mut f64, [low, high]: [f64; 2], help: &str| {
        row(ui, label, |ui| {
            ui.add(
                DragValue::new(value)
                    .range(low..=high)
                    .speed(0.005)
                    .fixed_decimals(2),
            )
            .on_hover_text(format!("{name}: {help}"));
        });
    };
    slider(
        "데드존",
        &mut s.deadzone,
        Shape::DEADZONE,
        "처음 위치에서 이 비율만큼은 움직여도 0으로 둡니다.",
    );
    slider(
        "민감도",
        &mut s.sensitivity,
        Shape::SENSITIVITY,
        "1보다 크면 처음에 빠르게, 작으면 천천히 반응합니다. 끝 값은 같습니다.",
    );
}

/// Switch between separate and combined pedals, keeping what still applies.
fn convert(pedals: Pedals, steering: Axis, device: &DeviceInfo) -> Pedals {
    match pedals {
        Pedals::Separate { throttle, .. } => Pedals::Combined {
            axis: throttle.axis,
            throttle: 0.,
            released: 0.5,
            brake: 1.,
            shape: throttle.shape,
        },
        Pedals::Combined { axis, shape, .. } => {
            let pedal = |axis| Pedal {
                axis,
                released: 1.,
                pressed: 0.,
                shape,
            };
            let free = Axis::ALL
                .into_iter()
                .find(|&a| device.axes[a as usize] && a != axis && a != steering);
            Pedals::Separate {
                throttle: pedal(axis),
                // Without a free axis the check explains what is wrong.
                brake: pedal(free.unwrap_or(axis)),
            }
        }
    }
}
