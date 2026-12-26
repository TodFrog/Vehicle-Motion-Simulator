//! The picture of the car on its road, with the camera buttons and the values at this time.
use super::*;
use crate::scene::VIEWS;
use vms_runner::full::Sample;
use vms_vehicle::idx;

/// Behind text that stands on the picture.
const DARK: Color32 = Color32::from_black_alpha(166);

impl Workbench {
    pub(crate) fn viewport(&mut self, ui: &mut Ui, r: Rect) {
        if self.pose_pending {
            let caption = if self.equipment.problem.is_some() || self.choices.named_error.is_some()
            {
                "입력값을 확인하면 출발 위치를 표시합니다."
            } else {
                "출발 위치를 준비하고 있습니다."
            };
            label(
                &ui.painter_at(r),
                r.center(),
                Align2::CENTER_CENTER,
                caption,
                bold(15.),
                SOFT,
            );
            return;
        }
        self.stage_scene();
        let profile = self.run.case.profile().is_some();
        let can_draw = self.scene.can_show_profile();
        if self.has_trace() && profile && (self.choices.profile_plot || !can_draw) {
            self.road_plot(ui, r, can_draw);
            return;
        }
        let s = self.run.samples[self.tick()];
        let mut child = ui.new_child(UiBuilder::new().id_salt("scene").max_rect(r));
        child.set_clip_rect(r);
        if self.scene.show(&mut child, r, &self.run.case, &s) && !self.busy() {
            self.choices.panel = Some(Panel::Vehicles);
        }
        self.camera_buttons(ui, r, profile);
        let osm_visible = self.map_in_picture().is_some_and(|map| map.osm.is_some());
        let credit_height = if osm_visible { 19. } else { 0. };
        let p = ui.painter_at(r);
        let strip = rect(
            r.left(),
            r.bottom() - 80. - credit_height,
            r.width(),
            80. + credit_height,
        );
        let mut mesh = Mesh::default();
        for (pos, c) in [
            (strip.left_top(), Color32::TRANSPARENT),
            (strip.right_top(), Color32::TRANSPARENT),
            (strip.left_bottom(), Color32::from_black_alpha(176)),
            (strip.right_bottom(), Color32::from_black_alpha(176)),
        ] {
            mesh.colored_vertex(pos, c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        p.add(Shape::mesh(mesh));
        if osm_visible {
            map_credit(ui, r);
        }
        self.drive_values(&p, r, &s, credit_height);
        self.scene_status(&p, r, credit_height);
        self.notices(&p, r);
    }

    /// Height of the road under each wheel over time, instead of the picture.
    fn road_plot(&mut self, ui: &mut Ui, r: Rect, can_draw: bool) {
        self.road_graphs(ui, r);
        if self.calculated() {
            let area = rect(r.right() - 170., r.top() + 5., 150., 28.);
            if can_draw {
                if button(ui, "back-to-road", area, "3D 주행 보기", false, true).clicked() {
                    self.choices.profile_plot = false;
                }
            } else {
                label(
                    ui.painter(),
                    area.center(),
                    Align2::CENTER_CENTER,
                    "좌우 노면 그래프 전용",
                    bold(12.5),
                    SOFT,
                );
                ui.interact(area, Id::new("profile-explanation"), Sense::hover())
                    .on_hover_text(
                        "네 바퀴가 밟은 높이를 한 표면으로 그리기 어려워 바퀴별 높이를 표시합니다.",
                    );
            }
        }
    }

    fn camera_buttons(&mut self, ui: &mut Ui, r: Rect, profile: bool) {
        let p = ui.painter_at(r);
        let width = VIEWS.len() as f32 * 50. + 4.;
        let strip = rect(r.left() + 15., r.top() + 14., width, 31.);
        p.rect_filled(strip, 5., DARK);
        for (i, view) in VIEWS.iter().enumerate() {
            let hit = rect(
                strip.left() + 3. + i as f32 * 50.,
                strip.top() + 3.,
                48.,
                25.,
            );
            let response = click(ui, ("view", i), hit);
            let selected = self.view == view.id;
            if selected || response.hovered() {
                p.rect_filled(hit, 3., if selected { ACTIVE } else { RAISED });
            }
            label(
                &p,
                hit.center(),
                Align2::CENTER_CENTER,
                view.title,
                bold(12.5),
                if selected { MINT } else { WHITE },
            );
            if response.clicked() {
                self.movie.auto_camera = false;
                self.view = view.id;
                self.scene.set_view(view.id);
            }
        }
        let a = rect(r.right() - 46., r.top() + 14., 31., 31.);
        p.rect_filled(a, 5., DARK);
        if icon_button(ui, "camera-reset", a, Icon::Reset, "카메라 초기화", false).clicked() {
            self.scene.set_view(self.view);
        }
        self.movie_button(ui, a);
        if self.has_trace()
            && profile
            && (!self.movie.expanded || r.width() > 835.)
            && button(
                ui,
                "plot-road",
                rect(
                    a.left() - if self.movie.expanded { 126. } else { 234. },
                    a.top(),
                    118.,
                    31.,
                ),
                "노면 높이 보기",
                false,
                true,
            )
            .clicked()
        {
            self.choices.profile_plot = true;
        }
    }

    fn map_in_picture(&self) -> Option<&vms_lab::map::Map> {
        if self.has_trace() {
            self.run.experiment.as_ref()?.setup.lab.map.as_ref()
        } else {
            self.setup.lab.map.as_ref()
        }
    }

    /// Speed and road at the time in the picture.
    fn drive_values(&self, p: &Painter, r: Rect, s: &Sample, credit_height: f32) {
        let speed = s.state[idx::VX].hypot(s.state[idx::VY]) * 3.6;
        let txt = p.text(
            r.left_bottom() + vec2(21., -28.),
            Align2::LEFT_CENTER,
            format!("{speed:.1}"),
            bold(32.),
            WHITE,
        );
        label(
            p,
            pos2(txt.right() + 7., txt.center().y + 6.),
            Align2::LEFT_CENTER,
            "km/h",
            bold(14.),
            WHITE,
        );
        let road = &self.run.case.input.road;
        let name = if road.height_m == 0. {
            "평탄로"
        } else {
            names::track(road.track)
        };
        let detail = if self.run.case.profile().is_some() {
            format!(
                "앞바퀴 노면    왼쪽 {:.1}    오른쪽 {:.1} mm",
                s.obs.road_m[0] * 1000.,
                s.obs.road_m[1] * 1000.
            )
        } else if road.height_m == 0. {
            format!(
                "{}    |    요각  {:.1}°",
                name,
                s.state[idx::YAW].to_degrees()
            )
        } else {
            format!(
                "{} {}    |    {:.0} mm",
                name,
                if road.height_m > 0. {
                    names::BUMP
                } else {
                    names::DIP_IN_PICTURE
                },
                road.height_m * 1000.
            )
        };
        label(
            p,
            r.right_bottom() - vec2(21., 24. + credit_height),
            Align2::RIGHT_CENTER,
            detail,
            bold(14.),
            WHITE,
        );
    }

    /// What is only schematic or out of date in the picture.
    fn notices(&self, p: &Painter, r: Rect) {
        if self.scene.schematic_road || self.scene.schematic_grip {
            let a = rect(r.left() + 16., r.top() + 86., 235., 26.);
            p.rect_filled(a, 4., DARK);
            label(
                p,
                a.center(),
                Align2::CENTER_CENTER,
                "바퀴 궤적이 겹쳐 경계는 참고용",
                bold(13.),
                WHITE,
            );
        }
        if !self.calculated() {
            let a = rect(r.left() + 16., r.top() + 54., 178., 26.);
            p.rect_filled(a, 4., DARK);
            label(
                p,
                a.center(),
                Align2::CENTER_CENTER,
                if self.has_trace() {
                    "변경 전 계산 결과 표시 중"
                } else if self.busy() {
                    "출발 전  •  계산 중"
                } else if self.input_issue().is_some() {
                    "출발 전  •  입력 확인"
                } else {
                    "출발 전  •  계산 대기"
                },
                bold(13.),
                WHITE,
            );
        }
    }
}

/// The credit that OpenStreetMap asks for, as a link.
fn map_credit(ui: &Ui, r: Rect) {
    let p = ui.painter_at(r);
    let by = rect(r.right() - 202., r.bottom() - 21., 192., 18.);
    p.rect_filled(by, 3., DARK);
    label(
        &p,
        by.center(),
        Align2::CENTER_CENTER,
        names::OSM_IN_PICTURE,
        font(11.5),
        WHITE,
    );
    if ui
        .interact(by, Id::new("osm-copyright"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(vms_lab::map::OSM_ATTRIBUTION)
        .clicked()
    {
        ui.ctx()
            .open_url(OpenUrl::new_tab("https://www.openstreetmap.org/copyright"));
    }
}
