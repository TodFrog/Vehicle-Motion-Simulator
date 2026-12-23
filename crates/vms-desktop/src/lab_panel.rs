//! Editor for the surroundings of the car: traffic, ACC and virtual sensors.
//! It changes only the `World` it is given, and only on a user action.
use crate::theme::*;
use eframe::egui::*;
use vms_lab::layouts::{self, Layout, Spot};
use vms_lab::world::{
    Acc, Example, MAX_SENSORS, Motion, Outline, Sensor, SensorKind, Traffic, World, default_sensors,
};
use vms_runner::full::Case;
use vms_vehicle::Params;

mod detail;
mod diagram;
mod editor;
#[cfg(test)]
mod tests;
mod widgets;
use widgets::*;

const MAX_TIME_US: u32 = 1_000_000;
const MAX_TICKS: u64 = 40_000;

/// What the application has to do after a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Ask for a recording and replace `World::traffic`.
    ImportTraffic,
    /// Suggested test duration in seconds, a multiple of the solver step.
    Duration(f64),
}

#[derive(Default)]
pub struct Panel {
    /// Edited this frame, excluding selection and purely visual actions.
    pub changed: bool,
    /// Index in `World::sensors`.
    pub selected: Option<usize>,
    /// Vehicle shown in the details.
    vehicle: usize,
    /// Sensors taken away by a smaller count, returned by a larger one.
    removed: Vec<Sensor>,
    history: editor::History,
    editor: Option<editor::Editor>,
    held: Option<diagram::Held>,
    /// Why the last request was refused.
    refused: Option<String>,
    undo_traffic: Option<Vec<Traffic>>,
    /// Settings of a switched-off ACC.
    acc: Option<Acc>,
    /// World after the last frame. A difference means that the application
    /// loaded another one, so nothing kept above belongs to it.
    seen: Option<World>,
}

/// The world with recordings cut to their ends. Copying, comparing and
/// checking every recorded point would take too long for each frame.
fn light(world: &World) -> World {
    let traffic = world.traffic.iter().map(|t| {
        let motion = match &t.motion {
            Motion::Trajectory { points } => Motion::Trajectory {
                points: match &points[..] {
                    [first, .., last] => [*first, *last]
                        .map(|mut p| {
                            p.velocity_mps = None;
                            p
                        })
                        .to_vec(),
                    short => short.to_vec(),
                },
            },
            drive => drive.clone(),
        };
        Traffic {
            id: t.id.clone(),
            kind: t.kind,
            size_m: t.size_m,
            motion,
        }
    });
    World {
        seed: world.seed,
        sensors: world.sensors.clone(),
        traffic: traffic.collect(),
        acc: world.acc.clone(),
    }
}

/// Nearest multiple of the solver step in `low..=1 s`. A step that cannot run counts as the nearest
/// one that can.
fn align(us: f64, step_us: u32, low: u32) -> u32 {
    let step = step_us.clamp(1, 1000);
    let most = MAX_TIME_US / step;
    let ticks = (us / f64::from(step)).round() as u32;
    ticks.clamp(low.div_ceil(step), most) * step
}
fn align_sensor(mut s: Sensor, step_us: u32) -> Sensor {
    s.period_us = align(f64::from(s.period_us), step_us, 1);
    s.delay_us = align(f64::from(s.delay_us), step_us, 0);
    s
}
/// Keeps the timeout no shorter than the period plus delay of its sensor.
fn align_acc(acc: &mut Acc, sensors: &[Sensor], step_us: u32) {
    let low = sensors
        .iter()
        .find(|s| s.id == acc.sensor)
        .map_or(1, |s| s.period_us + s.delay_us);
    acc.period_us = align(f64::from(acc.period_us), step_us, 1);
    acc.timeout_us = align(f64::from(acc.timeout_us.max(low)), step_us, 1);
}
fn defaults(count: usize, case: &Case) -> Vec<Sensor> {
    default_sensors(count, &case.params)
        .into_iter()
        .map(|s| align_sensor(s, case.step_us))
        .collect()
}

fn faces_forward(s: &Sensor) -> bool {
    s.yaw_deg.abs() <= 45.
}
/// Best existing sensor for the ACC. An ultrasonic one sees too little.
fn front_sensor(sensors: &[Sensor]) -> Option<&Sensor> {
    sensors
        .iter()
        .filter(|s| layouts::suits_acc(s))
        .min_by_key(|s| match s.kind {
            SensorKind::Radar => 0,
            SensorKind::Lidar => 1,
            SensorKind::Camera => 2,
            SensorKind::Ultrasonic => 3,
        })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    Empty,
    Example(Example),
    Other,
}
/// Judged by structure, so an edited example keeps its name.
fn scene(traffic: &[Traffic]) -> Scene {
    match traffic {
        [] => Scene::Empty,
        [
            Traffic {
                motion: Motion::Drive {
                    brake, lane_change, ..
                },
                ..
            },
        ] => match (brake, lane_change) {
            (None, None) => Scene::Example(Example::Following),
            (Some(_), None) => Scene::Example(Example::HardBraking),
            (None, Some(_)) => Scene::Example(Example::CutIn),
            _ => Scene::Other,
        },
        _ => Scene::Other,
    }
}
/// Only the vehicles of an example. Its sensors, seed and ACC stay unused.
fn example_traffic(example: Example, case: &Case) -> Vec<Traffic> {
    example
        .world(&case.params, case.input.speed_kmh, 0, false)
        .traffic
}

/// Korean advice for an error of `World::validate`.
fn issue(error: &str) -> String {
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

impl Panel {
    /// Fits a column of 211 to 297 points. Call inside a vertical scroll area.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        case: &Case,
        world: &mut World,
        detailed: bool,
    ) -> Option<Action> {
        let before = light(world);
        if self.seen.as_ref().is_some_and(|seen| *seen != before) {
            *self = Self {
                selected: self.selected,
                editor: self.editor.take(),
                ..Self::default()
            };
        }
        self.selected = self.selected.filter(|&i| i < world.sensors.len());
        let mut action = None;
        ui.push_id("lab", |ui| {
            if let Err(e) = before.validate(case.step_us) {
                note(ui, &issue(&e), BAD).on_hover_text(&e);
                if (e.contains("must be a multiple") || e.contains("is shorter"))
                    && wide(ui, "align", "시간 값 자동으로 맞추기", true)
                {
                    for s in &mut world.sensors {
                        *s = align_sensor(s.clone(), case.step_us);
                    }
                    if let Some(acc) = &mut world.acc {
                        align_acc(acc, &world.sensors, case.step_us);
                    }
                }
            }
            heading(ui, "주변 교통");
            action = self.traffic(ui, case, world, detailed);
            heading(ui, "앞차 간격 유지 (ACC)");
            self.cruise(ui, case, world, detailed);
            heading(ui, "센서");
            self.sensors(ui, case, world, detailed);
            self.window(ui, case, world);
        });
        if !ui.input(|i| i.pointer.any_down()) {
            self.held = None;
        }
        let after = light(world);
        self.history.record(ui.ctx(), &before, &after);
        self.changed = after != before;
        if self.changed {
            // Messages above were laid out before the change.
            ui.ctx().request_repaint();
        }
        self.seen = Some(after);
        action
    }

    fn traffic(
        &mut self,
        ui: &mut Ui,
        case: &Case,
        world: &mut World,
        detailed: bool,
    ) -> Option<Action> {
        let mut action = None;
        let current = scene(&world.traffic);
        let mut next = None;
        let mut cut_in_ok = true;
        for row in [
            [
                Scene::Example(Example::Following),
                Scene::Example(Example::HardBraking),
            ],
            [Scene::Example(Example::CutIn), Scene::Empty],
        ] {
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::hover());
            let w = 0.5 * (area.width() - 6.);
            for (i, choice) in row.into_iter().enumerate() {
                let vehicles = match choice {
                    Scene::Example(e) => example_traffic(e, case),
                    _ => Vec::new(),
                };
                let candidate = World {
                    traffic: vehicles,
                    ..World::default()
                };
                let enabled = candidate.validate(case.step_us).is_ok();
                if choice == Scene::Example(Example::CutIn) {
                    cut_in_ok = enabled;
                }
                let card = rect(area.left() + i as f32 * (w + 6.), area.top(), w, 62.);
                // Choosing the current one again must not undo its edits.
                if diagram::situation(ui, card, choice, current == choice, enabled)
                    && current != choice
                {
                    next = Some(candidate.traffic);
                }
            }
        }
        if !cut_in_ok {
            note(
                ui,
                "지금 속도에서는 끼어들기가 너무 급합니다. 시험 속도를 약 27 km/h 이상으로 올리면 고를 수 있습니다.",
                SOFT,
            );
        }
        if wide(ui, "import", "교통 CSV 불러오기", true) {
            action = Some(Action::ImportTraffic);
        }
        if let Scene::Example(example) = current {
            for text in detail::describe(&world.traffic[0]) {
                note(ui, &text, WHITE);
            }
            let step = u64::from(case.step_us.max(1));
            let ticks = ((example.duration_s() * 1e6) as u64).div_ceil(step);
            if ticks != u64::from(case.duration_us) / step {
                let fits = ticks <= MAX_TICKS;
                let title = format!("권장 시간 {:.0}초 적용", example.duration_s());
                if wide(ui, "duration", &title, fits) {
                    action = Some(Action::Duration((ticks * step) as f64 * 1e-6));
                }
                if !fits {
                    note(
                        ui,
                        "계산 간격이 짧아 권장 시간을 쓸 수 없습니다. 한 시험은 최대 40,000단계입니다.",
                        SOFT,
                    );
                }
            }
        } else if current == Scene::Other {
            let recorded = world
                .traffic
                .iter()
                .any(|t| matches!(t.motion, Motion::Trajectory { .. }));
            let name = if recorded {
                "불러온 교통"
            } else {
                "직접 만든 교통"
            };
            note(ui, &format!("{name}: {}대", world.traffic.len()), WHITE);
        }
        if !world.traffic.is_empty() {
            note(
                ui,
                "주변 차량은 정해진 대로 움직이고 내 차에 반응하지 않습니다. 겹쳐도 충돌 힘은 계산하지 않습니다.",
                DIM,
            );
            if case.terrain.is_some() {
                note(ui, "노면의 높낮이는 주변 차량에 적용되지 않습니다.", DIM);
            }
        }
        if detailed && !world.traffic.is_empty() {
            self.vehicle_details(ui, world);
            if let Scene::Example(example) = current {
                let fresh = example_traffic(example, case);
                let usable = World {
                    traffic: fresh.clone(),
                    ..World::default()
                }
                .validate(case.step_us)
                .is_ok();
                if fresh != world.traffic
                    && wide(ui, "traffic-reset", "이 상황 기본값 복원", usable)
                {
                    next = Some(fresh);
                }
            }
        }
        if let Some(next) = next {
            self.undo_traffic = Some(std::mem::replace(&mut world.traffic, next));
            self.vehicle = 0;
        } else if self.undo_traffic.is_some()
            && wide(ui, "traffic-undo", "이전 교통으로 되돌리기", true)
            && let Some(old) = self.undo_traffic.take()
        {
            world.traffic = old;
            self.vehicle = 0;
        }
        action
    }

    /// A forward sensor for the ACC that can still be added.
    fn spare_front(&self, case: &Case, sensors: &[Sensor]) -> Option<Sensor> {
        if sensors.len() >= MAX_SENSORS {
            return None;
        }
        self.removed
            .iter()
            .cloned()
            .chain(defaults(MAX_SENSORS, case))
            .find(|s| layouts::suits_acc(s) && sensors.iter().all(|old| old.id != s.id))
    }

    fn cruise(&mut self, ui: &mut Ui, case: &Case, world: &mut World, detailed: bool) {
        let ready = front_sensor(&world.sensors).is_some();
        let spare = if ready {
            None
        } else {
            self.spare_front(case, &world.sensors)
        };
        let possible = ready || spare.is_some() || world.acc.is_some();
        let picked = ui
            .add_enabled_ui(possible, |ui| {
                segments(
                    ui,
                    "acc",
                    &[(false, "끔"), (true, "켬")],
                    Some(world.acc.is_some()),
                    2,
                )
            })
            .inner;
        match picked {
            Some(true) if world.acc.is_none() => {
                if let Some(sensor) = spare {
                    self.removed.retain(|s| s.id != sensor.id);
                    world.sensors.push(sensor);
                }
                let mut acc = self.acc.take().unwrap_or_else(|| Acc {
                    set_speed_kmh: case.input.speed_kmh.clamp(0., 250.),
                    ..Acc::default()
                });
                let kept = world
                    .sensors
                    .iter()
                    .any(|s| s.id == acc.sensor && faces_forward(s));
                if !kept && let Some(s) = front_sensor(&world.sensors) {
                    acc.sensor = s.id.clone();
                }
                align_acc(&mut acc, &world.sensors, case.step_us);
                world.acc = Some(acc);
            }
            Some(false) if world.acc.is_some() => self.acc = world.acc.take(),
            _ => {}
        }
        let Some(acc) = &mut world.acc else {
            note(
                ui,
                if ready {
                    "켜면 센서로 앞차를 보고 속도와 간격을 맞춥니다."
                } else if possible {
                    "켜면 앞을 보는 센서를 하나 추가하고, 앞차와의 간격을 맞춥니다."
                } else {
                    "앞을 멀리 보는 센서가 없습니다. 레이더, 카메라, 라이다 중 하나를 앞으로 돌리거나 센서를 줄인 뒤 켜세요."
                },
                SOFT,
            );
            return;
        };
        field(
            ui,
            "목표 속도",
            &mut acc.set_speed_kmh,
            0.0..=250.,
            1.,
            "km/h",
            0,
        );
        if let Some(gap) = segments(
            ui,
            "gap",
            &[(1.2, "가깝게"), (1.8, "보통"), (2.5, "멀리")],
            Some(acc.time_gap_s),
            3,
        ) {
            acc.time_gap_s = gap;
        }
        let distance = acc.standstill_m + acc.time_gap_s * acc.set_speed_kmh / 3.6;
        note(
            ui,
            &format!(
                "{:.0} km/h에서 앞차와 약 {distance:.0} m를 유지합니다.",
                acc.set_speed_kmh
            ),
            WHITE,
        );
        let c = &case.input.controls;
        let pedal = c.program.is_some_and(|p| p.pedal != 0.);
        if pedal || c.front_drive_nm != 0. || c.rear_drive_nm != 0. {
            note(
                ui,
                "시험에 정해 둔 구동 명령은 쓰지 않습니다. ACC가 구동을 대신합니다.",
                BLUE,
            );
        }
        if c.brake_nm != 0. {
            note(
                ui,
                "시험의 제동 명령은 그대로 작동합니다. ACC 제동과 겹치면 바퀴마다 더 센 쪽을 쓰고, 제동 중에는 ACC가 가속하지 않습니다.",
                BLUE,
            );
        }
        if c.front_steer_deg != 0. || c.rear_steer_deg != 0. {
            note(
                ui,
                "조향은 시험 명령을 따릅니다. ACC는 방향을 바꾸지 않습니다.",
                BLUE,
            );
        }
        let valid = world
            .sensors
            .iter()
            .any(|s| s.id == acc.sensor && faces_forward(s));
        if detailed || !valid {
            detail::acc_sensor(ui, acc, &world.sensors, case.step_us);
        }
        if detailed {
            detail::acc(ui, acc, &world.sensors, case);
        }
    }

    fn sensors(&mut self, ui: &mut Ui, case: &Case, world: &mut World, detailed: bool) {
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
            note(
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
            note(
                ui,
                "센서가 없습니다. +를 눌러 하나씩 더하거나 개수를 고르세요.",
                SOFT,
            );
        } else {
            note(
                ui,
                "번호를 끌면 위치가, 고른 센서의 동그란 손잡이를 끌면 방향이 바뀝니다.",
                SOFT,
            );
            note(
                ui,
                "부채꼴은 방향과 가로 시야각입니다. 길이는 멀수록 줄여 그립니다.",
                DIM,
            );
            legend(ui, &world.sensors);
            self.sensor_chips(ui, case, world);
            match self.selected.filter(|&i| i < world.sensors.len()) {
                Some(i) => self.sensor(ui, case, world, i, detailed),
                None => {
                    note(ui, "그림이나 번호를 눌러 센서를 고르세요.", SOFT);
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
        note(
            ui,
            "가상 센서는 물체의 위치만 알려 줍니다. 영상이나 점군은 만들지 않습니다.",
            DIM,
        );
    }

    fn sensor_chips(&mut self, ui: &mut Ui, case: &Case, world: &World) {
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

    fn sensor(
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
        note(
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
            note(
                ui,
                "ACC가 앞차를 볼 때 쓰는 센서입니다. 앞에서 45도 안쪽만 볼 수 있고, 초음파로 바꾸거나 삭제할 수 없습니다.",
                MINT,
            );
        }
        let kinds = if used { &KINDS[..3] } else { &KINDS[..] };
        if let Some(kind) = segments(ui, "kind", kinds, Some(s.kind), 4)
            && kind != s.kind
        {
            *s = layouts::with_kind(s, kind, case.step_us);
            if used && let Some(acc) = &mut world.acc {
                align_acc(acc, &world.sensors, case.step_us);
            }
        }
        note(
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

const KINDS: [(SensorKind, &str); 4] = [
    (SensorKind::Radar, "레이더"),
    (SensorKind::Camera, "카메라"),
    (SensorKind::Lidar, "라이다"),
    (SensorKind::Ultrasonic, "초음파"),
];
fn kind_name(kind: SensorKind) -> &'static str {
    KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.1)
}
fn kind_color(kind: SensorKind) -> Color32 {
    match kind {
        SensorKind::Radar => MINT,
        SensorKind::Camera => BLUE,
        SensorKind::Lidar => rgb(203, 166, 255),
        SensorKind::Ultrasonic => rgb(245, 205, 118),
    }
}
/// Name from the mounting position, such as `앞 왼쪽 레이더`.
fn place(s: &Sensor, car: &Outline) -> String {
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
    format!("{along}{side} {}", kind_name(s.kind))
}
fn heading_name(yaw_deg: f64) -> String {
    match yaw_deg {
        y if y.abs() < 0.5 => "앞쪽".into(),
        y if y.abs() > 179.5 => "뒤쪽".into(),
        y if y > 0. => format!("왼쪽으로 {y:.0}도"),
        y => format!("오른쪽으로 {:.0}도", -y),
    }
}
fn legend(ui: &mut Ui, sensors: &[Sensor]) {
    ui.horizontal_wrapped(|ui| {
        for (kind, name) in KINDS {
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
