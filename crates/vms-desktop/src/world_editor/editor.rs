//! Placing sensors: the large window, reference layouts and undo.
use super::*;
use diagram::{Act, Picture};

const SIDE: f32 = 272.;

pub(super) struct Editor {
    /// The next click in the picture adds a sensor of this kind.
    adding: Option<SensorKind>,
}

/// Earlier sensor lists. One drag or one typed number is one step.
#[derive(Default)]
pub(super) struct History {
    /// Each with the sensor that the ACC followed.
    steps: Vec<(Vec<Sensor>, Option<String>)>,
    /// What is still changing the same thing.
    gesture: Option<Gesture>,
    /// The change of this frame came from the history itself.
    undone: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Gesture {
    Pointer,
    Typing(Id),
}

impl History {
    pub fn record(&mut self, ctx: &Context, before: &World, after: &World) {
        let pointer = ctx.input(|i| i.pointer.any_down());
        let now = if pointer {
            Some(Gesture::Pointer)
        } else {
            ctx.memory(|m| m.focused()).map(Gesture::Typing)
        };
        if std::mem::take(&mut self.undone) {
            self.gesture = None;
        } else if before.sensors != after.sensors {
            if now.is_none() || self.gesture != now {
                let followed = before.acc.as_ref().map(|acc| acc.sensor.clone());
                self.steps.push((before.sensors.clone(), followed));
                if self.steps.len() > 50 {
                    self.steps.remove(0);
                }
            }
            self.gesture = now;
        } else if self.gesture != now {
            self.gesture = None;
        }
    }
}

pub(super) fn used(world: &World, index: usize) -> bool {
    let id = world.sensors.get(index).map(|s| s.id.as_str());
    id.is_some() && world.acc.as_ref().map(|acc| acc.sensor.as_str()) == id
}

/// New sensors for a larger count: the general layout first, then usual spots.
/// A place that already has a sensor of the kind is left out.
pub(super) fn suggestions(case: &Case, sensors: &[Sensor]) -> Vec<Sensor> {
    let taken = |s: &Sensor| {
        sensors.iter().any(|old| {
            let [dx, dy, dz] = std::array::from_fn(|i| old.position_m[i] - s.position_m[i]);
            old.kind == s.kind && dx.hypot(dy).hypot(dz) < 0.1
        })
    };
    let general = defaults(MAX_SENSORS, case).into_iter();
    let spots = [SensorKind::Radar, SensorKind::Ultrasonic]
        .into_iter()
        .flat_map(|kind| {
            Spot::ALL.map(|spot| layouts::fresh(sensors, &case.params, case.step_us, kind, spot))
        });
    general.chain(spots).filter(|s| !taken(s)).collect()
}

impl Panel {
    /// The large window takes the arrow keys, Delete, Escape and Ctrl+Z.
    pub fn editor_open(&self) -> bool {
        self.editor.is_some()
    }
    /// Call when the panel is no longer shown.
    pub fn hide_editor(&mut self) {
        self.editor = None;
        self.held = None;
    }
    /// Open the large window with the next [`Panel::show`].
    pub fn open_editor(&mut self) {
        self.editor = Some(Editor { adding: None });
    }

    pub(super) fn window(&mut self, ui: &mut Ui, case: &Case, world: &mut World) {
        if self.editor.is_none() {
            return;
        }
        let ctx = ui.ctx().clone();
        let enabled = ui.is_enabled();
        if enabled {
            self.keys(&ctx, case, world);
        }
        let screen = ctx.screen_rect().size();
        let height = (screen.y - 110.).clamp(260., 600.);
        let width = (screen.x - SIDE - 90.).clamp(220., 0.95 * height);
        let mut open = self.editor.is_some();
        Window::new("센서 배치")
            .id(Id::new("sensor-editor"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(pos2(0.5 * (screen.x - width - SIDE).max(20.) - 10., 40.))
            .show(&ctx, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal_top(|ui| {
                        let adding = self.editor.as_ref().and_then(|e| e.adding);
                        self.picture(ui, case, world, vec2(width, height), Some(adding));
                        ui.allocate_ui_with_layout(
                            vec2(SIDE, height),
                            eframe::egui::Layout::top_down(Align::Min),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("sensor-editor-side")
                                    .auto_shrink(false)
                                    .show(ui, |ui| {
                                        // Clear of the scroll bar.
                                        ui.set_max_width(SIDE - 14.);
                                        self.side(ui, case, world);
                                    });
                            },
                        );
                    });
                });
            });
        if !open {
            self.hide_editor();
        }
    }

    fn side(&mut self, ui: &mut Ui, case: &Case, world: &mut World) {
        sub(ui, "센서 추가");
        let room = world.sensors.len() < MAX_SENSORS;
        let adding = self.editor.as_ref().and_then(|e| e.adding);
        // The plus sign tells them from the buttons that change the chosen sensor.
        let kinds = SensorKind::ALL.map(|kind| (kind, format!("+ {}", kind.name())));
        let kinds = kinds.each_ref().map(|(kind, name)| (*kind, name.as_str()));
        let picked = ui
            .add_enabled_ui(room, |ui| segments(ui, "add", &kinds, adding, 4))
            .inner;
        if let Some(editor) = &mut self.editor {
            if let Some(kind) = picked {
                editor.adding = (adding != Some(kind)).then_some(kind);
            }
            if !room {
                editor.adding = None;
            }
        }
        let full = format!("센서는 최대 {MAX_SENSORS}개입니다. 하나를 삭제하면 더할 수 있습니다.");
        let help = match adding {
            _ if !room => &full,
            Some(_) => "그림에서 놓을 곳을 누르세요. + 표시는 흔히 쓰는 위치입니다.",
            None => "종류를 누른 다음 그림에서 놓을 곳을 누르세요.",
        };
        note_in(ui, help, if adding.is_some() { MINT } else { SOFT });
        if !world.sensors.is_empty() {
            sub(ui, &format!("센서 {}개", world.sensors.len()));
            legend(ui, &world.sensors);
            self.sensor_chips(ui, case, world);
            match self.selected.filter(|&i| i < world.sensors.len()) {
                Some(i) => self.sensor(ui, case, world, i, true),
                None => {
                    note_in(ui, "그림이나 번호를 눌러 센서를 고르세요.", SOFT);
                }
            }
        }
        self.undo_button(ui, case, world);
        note_in(
            ui,
            "끌기: 5 cm와 5도 간격, Shift를 누르면 더 세밀하게\n화살표: 고른 센서를 5 cm씩 이동\nDelete: 삭제, Ctrl+Z: 되돌리기, Esc: 닫기",
            DIM,
        );
        self.layouts(ui, case, world);
        if wide(ui, "editor-done", "배치 마치기", true) {
            self.hide_editor();
        }
    }

    fn keys(&mut self, ctx: &Context, case: &Case, world: &mut World) {
        // A number being typed or a focused button keeps its keys.
        if ctx.memory(|m| m.focused()).is_some() {
            return;
        }
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::NONE, Key::Escape) {
            match &mut self.editor {
                Some(editor) if editor.adding.is_some() => editor.adding = None,
                _ => self.hide_editor(),
            }
        }
        if pressed(Modifiers::COMMAND, Key::Z) {
            self.undo(case, world);
        }
        let Some(i) = self.selected.filter(|&i| i < world.sensors.len()) else {
            return;
        };
        for (key, [dx, dy]) in [
            (Key::ArrowUp, [1., 0.]),
            (Key::ArrowDown, [-1., 0.]),
            (Key::ArrowLeft, [0., 1.]),
            (Key::ArrowRight, [0., -1.]),
        ] {
            let step = if pressed(Modifiers::SHIFT, key) {
                0.01
            } else if pressed(Modifiers::NONE, key) {
                0.05
            } else {
                continue;
            };
            let car = Outline::of(&case.params);
            let [x, y, _] = world.sensors[i].position_m;
            let to = [x + dx * step, y + dy * step];
            self.act(case, world, Act::Move(i, diagram::settle(to, &car, true)));
        }
        if pressed(Modifiers::NONE, Key::Delete) && !used(world, i) {
            self.delete(world, i);
        }
    }

    /// `adding` is `None` in the narrow column.
    pub(super) fn picture(
        &mut self,
        ui: &mut Ui,
        case: &Case,
        world: &mut World,
        size: Vec2,
        adding: Option<Option<SensorKind>>,
    ) {
        let picture = Picture {
            size,
            share: if adding.is_some() {
                diagram::LARGE
            } else {
                diagram::SMALL
            },
            sensors: &world.sensors,
            selected: self.selected,
            adding: adding.flatten(),
            acc: world.acc.as_ref().map(|acc| acc.sensor.as_str()),
        };
        let act = diagram::top_view(ui, &case.params, &mut self.held, &picture);
        if let Some(act) = act {
            self.act(case, world, act);
        }
    }

    fn act(&mut self, case: &Case, world: &mut World, act: Act) {
        match act {
            Act::Select(selected) => self.selected = selected,
            Act::Move(i, [x, y]) => {
                let p = &mut world.sensors[i].position_m;
                [p[0], p[1]] = [x, y];
            }
            Act::Turn(i, yaw_deg) => world.sensors[i].yaw_deg = yaw_deg,
            Act::Add([x, y], spot) => {
                let kind = self.editor.as_mut().and_then(|e| e.adding.take());
                if let Some(kind) = kind
                    && world.sensors.len() < MAX_SENSORS
                {
                    let (params, step) = (&case.params, case.step_us);
                    let mut s = layouts::fresh(&world.sensors, params, step, kind, spot);
                    [s.position_m[0], s.position_m[1]] = [x, y];
                    self.selected = Some(world.sensors.len());
                    world.sensors.push(s);
                }
            }
        }
    }

    pub(super) fn delete(&mut self, world: &mut World, index: usize) {
        // Not kept for a larger count: the user did not want this one.
        world.sensors.remove(index);
        self.selected = None;
    }

    pub(super) fn undo_button(&mut self, ui: &mut Ui, case: &Case, world: &mut World) {
        if !self.history.steps.is_empty() && wide(ui, "sensors-undo", "이전 센서로 되돌리기", true)
        {
            self.undo(case, world);
        }
    }
    /// Only the sensors go back. Other settings of the ACC stay.
    fn undo(&mut self, case: &Case, world: &mut World) {
        let Some((sensors, followed)) = self.history.steps.pop() else {
            return;
        };
        world.sensors = sensors;
        if let (Some(acc), Some(id)) = (&mut world.acc, followed) {
            acc.sensor = id;
        }
        self.keep_acc(case, world);
        self.removed.clear();
        self.selected = self.selected.filter(|&i| i < world.sensors.len());
        self.history.undone = true;
    }

    /// Gives the ACC a forward sensor after the list was replaced, or
    /// switches it off and remembers its settings.
    pub(super) fn keep_acc(&mut self, case: &Case, world: &mut World) {
        let Some(acc) = &mut world.acc else { return };
        let kept = world
            .sensors
            .iter()
            .any(|s| s.id == acc.sensor && faces_forward(s));
        if !kept {
            match layouts::best_for_acc(&world.sensors) {
                Some(s) => acc.sensor.clone_from(&s.id),
                None => {
                    self.acc = world.acc.take();
                    return;
                }
            }
        }
        align_acc(acc, &world.sensors, case.step_us);
    }

    pub(super) fn layouts(&mut self, ui: &mut Ui, case: &Case, world: &mut World) {
        sub(ui, "실차 참고 배치");
        note_in(
            ui,
            "공개 매뉴얼의 센서 종류와 부위를 따릅니다. 누르면 지금 센서를 모두 바꿉니다.",
            SOFT,
        );
        let mut current = None;
        let mut blocked = false;
        for layout in Layout::ALL.into_iter().filter(|&l| l != Layout::General) {
            let sensors: Vec<_> = layout
                .sensors(&case.params)
                .into_iter()
                .map(|s| align_sensor(s, case.step_us))
                .collect();
            if sensors == world.sensors {
                current = Some(layout);
            }
            let fits = world.acc.is_none() || layouts::best_for_acc(&sensors).is_some();
            blocked |= !fits;
            let title = if current == Some(layout) {
                format!("{} (적용됨)", layout.name())
            } else {
                format!("{} ({}개)", layout.name(), sensors.len())
            };
            if wide(ui, layout.id(), &title, fits && current != Some(layout)) {
                match layouts::apply(world, &case.params, case.step_us, layout) {
                    Ok(()) => {
                        self.selected = None;
                        self.removed.clear();
                        self.refused = None;
                    }
                    Err(e) => self.refused = Some(e),
                }
            }
        }
        if blocked {
            note_in(
                ui,
                "주차 배치에는 앞을 멀리 보는 센서가 없습니다. ACC를 끄면 고를 수 있습니다.",
                SOFT,
            );
        }
        if let Some(e) = &self.refused {
            issue(ui, e);
        }
        if let Some(layout) = current {
            let info = layout.info();
            for (name, text) in [
                ("기준", info.vehicle),
                ("문서에서 확인", info.confirmed),
                ("가정", info.assumed),
                ("다른 점", info.left_out),
                ("출처", info.document),
            ] {
                note_in(ui, &format!("{name}: {text}"), WHITE);
            }
            note_in(ui, info.url, DIM);
        }
    }
}
