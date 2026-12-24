//! The picture of the car on its road, with the camera buttons and the values at this time.
use super::*;
use crate::scene::VIEWS;
use vms_vehicle::idx;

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
                        .on_hover_text("네 바퀴가 밟은 높이를 한 표면으로 그리기 어려워 바퀴별 높이를 표시합니다.");
                }
            }
            return;
        }
        let s = self.run.samples[self.tick()];
        let mut child = ui.new_child(UiBuilder::new().id_salt("scene").max_rect(r));
        child.set_clip_rect(r);
        if self.scene.show(&mut child, r, &self.run.case, &s) && !self.busy() {
            self.choices.panel = Some(Panel::Vehicles);
        }
        let p = ui.painter_at(r);
        let dark = Color32::from_black_alpha(166);
        let map = if self.has_trace() {
            self.run
                .experiment
                .as_ref()
                .and_then(|e| e.setup.lab.map.as_ref())
        } else {
            self.setup.lab.map.as_ref()
        };
        let copyright_height = if map.is_some_and(|m| m.osm.is_some()) {
            19.
        } else {
            0.
        };
        let osm_visible = copyright_height > 0.;
        let width = VIEWS.len() as f32 * 50. + 4.;
        let strip = rect(r.left() + 15., r.top() + 14., width, 31.);
        p.rect_filled(strip, 5., dark);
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
        p.rect_filled(a, 5., dark);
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
        let strip = rect(
            r.left(),
            r.bottom() - 80. - copyright_height,
            r.width(),
            80. + copyright_height,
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
            let by = rect(r.right() - 202., r.bottom() - 21., 192., 18.);
            p.rect_filled(by, 3., dark);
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
        let speed = s.state[idx::VX].hypot(s.state[idx::VY]) * 3.6;
        let txt = p.text(
            r.left_bottom() + vec2(21., -28.),
            Align2::LEFT_CENTER,
            format!("{speed:.1}"),
            bold(32.),
            WHITE,
        );
        label(
            &p,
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
        let detail = if profile {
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
            &p,
            r.right_bottom() - vec2(21., 24. + copyright_height),
            Align2::RIGHT_CENTER,
            detail,
            bold(14.),
            WHITE,
        );
        self.scene_status(&p, r, copyright_height);
        if self.scene.schematic_road || self.scene.schematic_grip {
            let a = rect(r.left() + 16., r.top() + 86., 235., 26.);
            p.rect_filled(a, 4., dark);
            label(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                "바퀴 궤적이 겹쳐 경계는 참고용",
                bold(13.),
                WHITE,
            );
        }
        if !self.calculated() {
            let a = rect(r.left() + 16., r.top() + 54., 178., 26.);
            p.rect_filled(a, 4., dark);
            label(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                if self.has_trace() {
                    "변경 전 계산 결과 표시 중"
                } else {
                    "출발 전  •  계산 대기"
                },
                bold(13.),
                WHITE,
            );
        }
    }
}
