//! The sensors of the car: how many, where, of which kind, and back to the default places.
use super::*;

impl Panel {
    pub(super) fn sensors(&mut self, ui: &mut Ui, case: &Case, world: &mut World, detailed: bool) {
        let count = world.sensors.len();
        let in_use = world
            .acc
            .as_ref()
            .is_some_and(|acc| world.sensors.iter().any(|s| s.id == acc.sensor));
        let fewest = usize::from(in_use);
        let mut wanted = stepper(ui, count, fewest..=MAX_SENSORS);
        if let Some(n) = segments(
            ui,
            "count",
            &[(0, "0"), (1, "1"), (3, "3"), (5, "5"), (8, "8"), (12, "12")],
            Some(count),
            6,
        ) {
            wanted = n.max(fewest);
        }
        if in_use && count == 1 {
            note_in(
                ui,
                "남은 센서를 ACC가 쓰고 있습니다. 0개로 줄이려면 ACC를 먼저 끄세요.",
                SOFT,
            );
        }
        if wanted != count {
            self.resize(case, world, wanted);
            // A single new sensor is ready to be placed by the user.
            if wanted == count + 1 {
                self.selected = Some(count);
            }
        }
        if wide(ui, "editor", "크게 보고 배치하기", true) {
            self.open_editor();
        }
        let width = ui.available_width();
        let size = vec2(width, (1.18 * width).clamp(236., 310.));
        self.picture(ui, case, world, size, None);
        if world.sensors.is_empty() {
            note_in(
                ui,
                "센서가 없습니다. +를 눌러 하나씩 더하거나 개수를 고르세요.",
                SOFT,
            );
        } else {
            note_in(
                ui,
                "번호를 끌면 위치가, 고른 센서의 동그란 손잡이를 끌면 방향이 바뀝니다.",
                SOFT,
            );
            note_in(
                ui,
                "부채꼴은 방향과 가로 시야각입니다. 길이는 멀수록 줄여 그립니다.",
                DIM,
            );
            legend(ui, &world.sensors);
            self.sensor_chips(ui, case, world);
            match self.selected.filter(|&i| i < world.sensors.len()) {
                Some(i) => self.sensor(ui, case, world, i, detailed),
                None => {
                    note_in(ui, "그림이나 번호를 눌러 센서를 고르세요.", SOFT);
                }
            }
            if wide(ui, "sensors-reset", "모든 센서 기본 배치로", true) {
                self.reset_sensors(case, world);
            }
        }
        self.undo_button(ui, case, world);
        self.layouts(ui, case, world);
        if detailed && !world.sensors.is_empty() {
            field(
                ui,
                "잡음 난수",
                &mut world.seed,
                0.0..=9_007_199_254_740_991.,
                1.,
                "",
                0,
            );
        }
        note_in(
            ui,
            "가상 센서는 물체의 위치만 알려 줍니다. 영상이나 점군은 만들지 않습니다.",
            DIM,
        );
    }

    pub(super) fn sensor_chips(&mut self, ui: &mut Ui, case: &Case, world: &World) {
        let car = Outline::of(&case.params);
        let chosen = chips(
            ui,
            "sensor",
            world.sensors.len(),
            self.selected,
            |i| kind_color(world.sensors[i].kind),
            |_| true,
            |i| place(&world.sensors[i], &car),
        );
        if chosen.is_some() {
            self.selected = chosen;
        }
    }

    pub(super) fn sensor(
        &mut self,
        ui: &mut Ui,
        case: &Case,
        world: &mut World,
        index: usize,
        detailed: bool,
    ) {
        let car = Outline::of(&case.params);
        let used = editor::used(world, index);
        let s = &mut world.sensors[index];
        ui.label(
            RichText::new(format!("{}번 {}", index + 1, place(s, &car)))
                .font(bold(13.))
                .color(kind_color(s.kind)),
        );
        note_in(
            ui,
            &format!(
                "방향: {}\n시야각: {:.0}도, 거리: {:.0} m",
                heading_name(s.yaw_deg),
                s.horizontal_fov_deg,
                s.range_m
            ),
            WHITE,
        );
        if used {
            note_in(
                ui,
                "ACC가 앞차를 볼 때 쓰는 센서입니다. 앞에서 45도 안쪽만 볼 수 있고, 초음파로 바꾸거나 삭제할 수 없습니다.",
                MINT,
            );
        }
        let mut kinds = names::named(SensorKind::ALL, SensorKind::name).to_vec();
        kinds.retain(|(kind, _)| !used || kind.acc_rank().is_some());
        if let Some(kind) = segments(ui, "kind", &kinds, Some(s.kind), 4)
            && kind != s.kind
        {
            *s = layouts::with_kind(s, kind, case.step_us);
            if used && let Some(acc) = &mut world.acc {
                align_acc(acc, &world.sensors, case.step_us);
            }
        }
        note_in(
            ui,
            "종류를 바꾸면 위치와 방향은 두고 나머지를 그 종류의 기본값으로 바꿉니다.",
            DIM,
        );
        let twin = layouts::mirrored(&world.sensors, &world.sensors[index])
            .filter(|_| world.sensors.len() < MAX_SENSORS);
        if wide(ui, "sensor-mirror", "반대쪽에 하나 더", twin.is_some())
            && let Some(twin) = twin
        {
            self.selected = Some(world.sensors.len());
            world.sensors.push(twin);
        }
        if wide(ui, "sensor-delete", "이 센서 삭제", !used) {
            self.delete(world, index);
            return;
        }
        if detailed {
            let s = &mut world.sensors[index];
            detail::sensor(ui, s, case.step_us, used);
            let fresh = defaults(MAX_SENSORS, case)
                .into_iter()
                .find(|d| d.id == s.id)
                .unwrap_or_else(|| {
                    align_sensor(
                        Sensor::new(&s.id, s.kind, s.position_m, s.yaw_deg),
                        case.step_us,
                    )
                });
            if wide(ui, "sensor-reset", "이 센서 기본값 복원", *s != fresh) {
                world.sensors[index] = fresh;
                if used && let Some(acc) = &mut world.acc {
                    align_acc(acc, &world.sensors, case.step_us);
                }
            }
        }
    }

    /// Sensors that stay keep every edit. The one of the ACC goes last.
    fn resize(&mut self, case: &Case, world: &mut World, wanted: usize) {
        let selected = self.selected.map(|i| world.sensors[i].id.clone());
        while world.sensors.len() > wanted {
            let used = world.acc.as_ref().map(|acc| acc.sensor.as_str());
            let Some(i) = world
                .sensors
                .iter()
                .rposition(|s| Some(s.id.as_str()) != used)
            else {
                break;
            };
            self.removed.insert(0, world.sensors.remove(i));
        }
        if world.sensors.len() < wanted {
            let free = |sensors: &[Sensor], s: &Sensor| sensors.iter().all(|old| old.id != s.id);
            self.removed.retain(|s| free(&world.sensors, s));
            let back = self.removed.len().min(wanted - world.sensors.len());
            world.sensors.extend(self.removed.drain(..back));
            for s in editor::suggestions(case, &world.sensors) {
                if world.sensors.len() < wanted && free(&world.sensors, &s) {
                    world.sensors.push(s);
                }
            }
        }
        self.selected = selected.and_then(|id| world.sensors.iter().position(|s| s.id == id));
    }

    fn reset_sensors(&mut self, case: &Case, world: &mut World) {
        let fresh = defaults(world.sensors.len(), case);
        world.sensors = fresh;
        self.removed.clear();
        self.keep_acc(case, world);
        self.selected = self.selected.filter(|&i| i < world.sensors.len());
    }
}

pub(super) fn kind_color(kind: SensorKind) -> Color32 {
    match kind {
        SensorKind::Radar => MINT,
        SensorKind::Camera => BLUE,
        SensorKind::Lidar => rgb(203, 166, 255),
        SensorKind::Ultrasonic => rgb(245, 205, 118),
    }
}

/// Name from the mounting position, such as `앞 왼쪽 레이더`.
pub(super) fn place(s: &Sensor, car: &Outline) -> String {
    let [x, y, z] = s.position_m;
    let along = if x > car.front_m - 0.6 {
        "앞"
    } else if x < car.rear_m + 0.6 {
        "뒤"
    } else if z >= car.height_m {
        "지붕"
    } else {
        "차체"
    };
    let side = if y > 0.15 * car.width_m {
        " 왼쪽"
    } else if y < -0.15 * car.width_m {
        " 오른쪽"
    } else {
        ""
    };
    format!("{along}{side} {}", s.kind.name())
}

pub(super) fn heading_name(yaw_deg: f64) -> String {
    match yaw_deg {
        y if y.abs() < 0.5 => "앞쪽".into(),
        y if y.abs() > 179.5 => "뒤쪽".into(),
        y if y > 0. => format!("왼쪽으로 {y:.0}도"),
        y => format!("오른쪽으로 {:.0}도", -y),
    }
}

pub(super) fn legend(ui: &mut Ui, sensors: &[Sensor]) {
    ui.horizontal_wrapped(|ui| {
        for (kind, name) in names::named(SensorKind::ALL, SensorKind::name) {
            let n = sensors.iter().filter(|s| s.kind == kind).count();
            if n > 0 {
                ui.label(
                    RichText::new(format!("{name} {n}"))
                        .font(bold(12.))
                        .color(kind_color(kind)),
                );
            }
        }
    });
}
