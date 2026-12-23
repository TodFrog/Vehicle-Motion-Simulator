//! The enlarged view reuses the same native scene, sample clock and transport.
use crate::{
    app::Workbench,
    exit::Exit,
    scene::{self, Actor, Sensor},
    theme::*,
};
use eframe::egui::*;
use vms_lab::world::{Outline, Pose, World};
use vms_vehicle::VehicleKind;

pub struct Movie {
    pub expanded: bool,
    pub auto_camera: bool,
    full_screen: bool,
    show_sensor: bool,
    show_traffic: bool,
}
impl Movie {
    pub fn new(expanded: bool, auto_camera: bool) -> Self {
        Self {
            expanded,
            auto_camera,
            full_screen: false,
            show_sensor: true,
            show_traffic: true,
        }
    }
    fn back(&mut self, ctx: &Context) {
        if self.full_screen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            self.full_screen = false;
        }
        self.expanded = false;
    }
}

// Carry the ground centre and the physical box dimensions all the way to
// the renderer, including imported actors with non-catalogue dimensions.
fn actor(kind: VehicleKind, size_m: [f64; 3], pose: Pose) -> Actor {
    Actor {
        kind,
        size_m,
        position_m: [pose.x_m, pose.y_m, pose.z_m],
        yaw_rad: pose.yaw_rad,
    }
}

fn sensor(world: &World, selected: Option<usize>) -> Option<Sensor> {
    let s = selected
        .and_then(|i| world.sensors.get(i))
        .or_else(|| {
            world
                .acc
                .as_ref()
                .and_then(|acc| world.sensors.iter().find(|s| s.id == acc.sensor))
        })
        .or_else(|| world.sensors.first())?;
    Some(Sensor {
        origin_m: s.position_m,
        yaw_rad: s.yaw_deg.to_radians(),
        half_angle_rad: 0.5 * s.horizontal_fov_deg.to_radians(),
        range_m: s.range_m,
    })
}

impl Workbench {
    pub(crate) fn stage_scene(&mut self) {
        let Some(trace) = &self.run.experiment else {
            let world = &self.setup.lab.world;
            let mut actors =
                [actor(VehicleKind::Sedan, [1.; 3], Pose::default()); scene::MAX_ACTORS];
            let mut n = 0;
            if !self.has_trace() && self.movie.show_traffic {
                let outline = Outline::of(&self.draft.params);
                for vehicle in world.traffic.iter().take(scene::MAX_ACTORS) {
                    if let Some(pose) = vehicle.pose(0., &outline) {
                        actors[n] = actor(vehicle.kind, vehicle.size_m, pose);
                        n += 1;
                    }
                }
            }
            self.scene.set_actors(&actors[..n]);
            self.scene
                .set_sensor(if !self.has_trace() && self.movie.show_sensor {
                    sensor(world, self.rig.panel.selected)
                } else {
                    None
                });
            return;
        };
        let world = &trace.setup.lab.world;
        let tick = self.tick();
        if self.movie.show_traffic {
            let mut actors =
                [actor(VehicleKind::Sedan, [1.; 3], Pose::default()); scene::MAX_ACTORS];
            let mut count = 0;
            for (target, vehicle) in trace.frames[tick]
                .targets
                .iter()
                .zip(&world.traffic)
                .take(actors.len())
            {
                if let Some(t) = target {
                    actors[count] = actor(vehicle.kind, vehicle.size_m, t.pose);
                    count += 1;
                }
            }
            self.scene.set_actors(&actors[..count]);
        } else {
            self.scene.set_actors(&[]);
        }
        self.scene.set_sensor(if self.movie.show_sensor {
            sensor(world, self.rig.panel.selected)
        } else {
            None
        });
    }

    pub(crate) fn scene_status(&self, p: &Painter, r: Rect, copyright_height: f32) {
        let tick = self.tick();
        let [l, right] = scene::surface_names(&self.run.case, self.run.samples[tick].time_s);
        let caption = if l == right {
            l.to_owned()
        } else {
            format!("왼쪽 {l}   오른쪽 {right}")
        };
        label(
            p,
            r.right_bottom() - vec2(21., 47. + copyright_height),
            Align2::RIGHT_CENTER,
            caption,
            bold(14.),
            WHITE,
        );
        if let Some(exp) = &self.run.experiment {
            let frame = &exp.frames[tick];
            let collision = frame.targets.iter().flatten().any(|t| t.overlap);
            let gap = frame
                .targets
                .iter()
                .flatten()
                .filter(|t| t.in_path)
                .map(|t| t.gap_m)
                .reduce(f64::min);
            let mut text = if collision {
                "차체 겹침".into()
            } else if let Some(gap) = gap {
                if exp
                    .setup
                    .lab
                    .map
                    .as_ref()
                    .is_some_and(|m| !m.obstacles.is_empty())
                {
                    format!("전방 간격  {gap:.1} m")
                } else {
                    format!("앞차 간격  {gap:.1} m")
                }
            } else {
                String::new()
            };
            if exp.setup.lab.world.traffic.len() > scene::MAX_ACTORS {
                text.push_str("   첫 4대 표시");
            }
            if !text.is_empty() {
                let area = rect(r.right() - 220., r.top() + 54., 205., 26.);
                p.rect_filled(area, 4., Color32::from_black_alpha(176));
                label(
                    p,
                    area.center(),
                    Align2::CENTER_CENTER,
                    text,
                    bold(13.),
                    if collision { BAD } else { WHITE },
                );
            }
        }
    }

    pub(crate) fn movie_button(&mut self, ui: &mut Ui, _r: Rect, a: Rect) {
        if !self.movie.expanded
            && button(
                ui,
                "movie",
                rect(a.left() - 108., a.top(), 100., 31.),
                "영상 확대",
                false,
                true,
            )
            .on_hover_text("F11로 크게 보고 시야각과 표시 항목을 바꿉니다.")
            .clicked()
        {
            self.movie.expanded = true;
        }
    }
    pub(crate) fn movie_keys(&mut self, ctx: &Context) {
        if self.studio.panel.is_some()
            || self.exit == Exit::Asking
            || self.garage.is_open()
            || self.map_editor.editor_open()
            || self.rig.panel.editor_open()
            || self.show_help
            || self.error.is_some()
            || ctx.wants_keyboard_input()
        {
            return;
        }
        if self.movie.expanded
            && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::F11))
        {
            self.movie.back(ctx);
        } else if ctx.input(|i| i.key_pressed(Key::F11)) {
            self.movie.expanded = true;
        }
    }

    pub(crate) fn show_movie(&mut self, ui: &mut Ui, r: Rect) {
        let top = rect(r.left(), r.top(), r.width(), 56.);
        let timeline = rect(r.left(), r.bottom() - 50., r.width(), 50.);
        let view = Rect::from_min_max(top.left_bottom(), timeline.right_top());
        box_fill(ui.painter(), top, PANEL);
        box_fill(ui.painter(), timeline, PANEL);
        let x = top.left() + 14.;
        let y = top.top() + 12.;
        if button(
            ui,
            "movie-back",
            rect(x, y, 142., 32.),
            "작업 화면으로   Esc",
            false,
            true,
        )
        .clicked()
        {
            self.movie.back(ui.ctx());
        }
        if button(
            ui,
            "movie-full",
            rect(x + 150., y, 100., 32.),
            if self.movie.full_screen {
                "창으로 보기"
            } else {
                "전체 화면"
            },
            false,
            true,
        )
        .clicked()
        {
            self.movie.full_screen = !self.movie.full_screen;
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Fullscreen(self.movie.full_screen));
        }
        let mut fov = self.scene.field_of_view();
        label(
            ui.painter(),
            pos2(x + 275., top.center().y),
            Align2::LEFT_CENTER,
            "시야각",
            bold(13.),
            SOFT,
        );
        if ui
            .put(
                rect(x + 324., y, 159., 32.),
                Slider::new(&mut fov, 20.0..=90.)
                    .suffix("°")
                    .fixed_decimals(0),
            )
            .changed()
        {
            self.scene.set_field_of_view(fov);
        }
        let world = if self.has_trace() {
            self.run.experiment.as_ref().map(|e| &e.setup.lab.world)
        } else {
            Some(&self.setup.lab.world)
        };
        let has_sensor = world.is_some_and(|w| !w.sensors.is_empty());
        let has_traffic = world.is_some_and(|w| !w.traffic.is_empty());
        for (i, (name, v, enabled)) in [
            ("비와 눈", &mut self.scene.precipitation, true),
            ("주변 차량", &mut self.movie.show_traffic, has_traffic),
            ("센서 범위", &mut self.movie.show_sensor, has_sensor),
        ]
        .into_iter()
        .enumerate()
        {
            let title = format!("{}  {}", name, if *v && enabled { "켬" } else { "끔" });
            if button(
                ui,
                ("movie-choice", i),
                rect(top.right() - 367. + 119. * i as f32, y, 111., 32.),
                &title,
                false,
                enabled,
            )
            .on_hover_text(if enabled {
                "영상에 표시할 항목입니다. 계산값은 그대로 유지됩니다."
            } else {
                "주행 환경에 차량이나 센서를 추가하세요."
            })
            .clicked()
            {
                *v = !*v;
            }
        }
        self.viewport(ui, view);
        self.transport(ui, timeline);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traffic_uses_its_recorded_box_not_the_catalogue_dimensions() {
        for kind in VehicleKind::ALL {
            for yaw_rad in [0., 1.2, -2.8] {
                let a = actor(
                    kind,
                    [12., 2.5, 2.8],
                    Pose {
                        x_m: 11.,
                        y_m: -3.,
                        z_m: 0.2,
                        yaw_rad,
                        ..Default::default()
                    },
                );
                assert_eq!(a.position_m, [11., -3., 0.2]);
                assert_eq!(a.size_m, [12., 2.5, 2.8]);
                assert_eq!(a.yaw_rad, yaw_rad);
            }
        }
    }
}
