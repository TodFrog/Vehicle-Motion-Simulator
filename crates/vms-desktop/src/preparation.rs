//! Manual setup shows a pose and prescribed input. No call to an integrator.
use crate::{
    app::Workbench,
    map_editor::Action,
    theme::*,
    work::{self, Request, Run, Setup},
};
use eframe::egui::*;
use std::{path::Path, sync::Arc};
use vms_lab::map::{MAX_OSM_BYTES, Map, import_osm};
use vms_runner::{
    self as runner,
    full::{Case, Sample},
};

#[cfg(test)]
mod tests;

impl Run {
    pub(crate) fn initial_pose(case: Case, setup: &Setup) -> runner::Result<Self> {
        case.validate()?;
        if setup.active() {
            setup
                .lab
                .validate(&case)
                .map_err(|e| runner::Error::new(2, "INVALID_INPUT", "validate", e))?;
        }
        let state = vms_vehicle::initial(&case.params, &case.input);
        let obs =
            vms_vehicle::observe_with(&case.params, &case.input, 0., &state, case.environment());
        Ok(Self {
            case,
            samples: vec![Sample {
                time_s: 0.,
                state,
                obs,
            }],
            run_id: None,
            experiment: None,
            refinement_limited: false,
        })
    }
}

impl Workbench {
    pub(crate) fn has_trace(&self) -> bool {
        // A valid run always includes the initial and at least one later sample.
        self.run.samples.len() > 1
    }
    /// Retire the old display immediately, even if a partial edit is invalid.
    /// Keep saved files and an explicitly pinned comparison independent.
    pub(crate) fn detach_trace(&mut self) {
        self.pose_pending = true;
        self.replay_map = Default::default();
        self.playing = false;
        self.from_history = false;
        self.run.run_id = None;
        self.run.experiment = None;
        self.run.samples.truncate(1);
        self.run.refinement_limited = false;
        self.scene.set_actors(&[]);
        self.scene.set_sensor(None);
        // No scene is drawn while pose_pending. Leave the GPU geometry cached
        // until prepare_pose or the completed trace supplies the updated map.
    }
    pub(crate) fn stage_or_preview(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        self.detach_trace();
        self.refresh_validation();
        if self.studio.named_error.is_some() || self.rig.problem.is_some() {
            return;
        }
        if self.studio.auto_preview {
            self.start(ctx, Request::Preview);
        } else {
            self.prepare_pose(ctx);
        }
    }
    pub(crate) fn prepare_pose(&mut self, ctx: &Context) {
        match Run::initial_pose(self.draft.clone(), &self.setup) {
            Ok(pose) => {
                self.run = pose;
                self.pose_pending = false;
                self.time = 0.;
                self.from_history = false;
                self.playing = false;
                self.studio.profile_plot = false;
                self.scene.prepare(&self.run.case, &self.run.samples);
                self.scene.set_map(self.setup.lab.map.as_ref());
                self.note("설정 완료   시험 실행(F5)을 누르면 새로 계산합니다.");
                ctx.request_repaint();
            }
            Err(e) => self.fail(e),
        }
    }
    pub(crate) fn preview_toggle(&mut self, ui: &mut Ui) {
        ui.add_space(6.);
        if ui.checkbox(&mut self.studio.auto_preview,"입력 변경 시 자동 미리보기")
            .on_hover_text("자동 미리보기는 저장하지 않습니다. 시험 실행은 매번 초기 상태에서 새로 계산합니다.")
            .changed() && self.studio.auto_preview && !self.calculated(){
                self.edited();
        }
    }
    pub(crate) fn waiting_bar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let mid = r.center().y;
        let pending = self.busy();
        let title = if pending {
            "계산 중"
        } else if self.rig.problem.is_some() || self.studio.named_error.is_some() {
            "입력 확인"
        } else {
            "실행 준비"
        };
        p.circle_filled(pos2(r.left() + 20., mid), 4., MINT);
        label(
            &p,
            pos2(r.left() + 34., mid),
            Align2::LEFT_CENTER,
            title,
            bold(14.),
            WHITE,
        );
        if r.width() > 478. {
            label(
                &p,
                pos2(r.left() + 116., mid),
                Align2::LEFT_CENTER,
                "현재 설정으로 처음부터 계산합니다.",
                font(13.),
                SOFT,
            );
        }
        let start = rect(r.right() - 132., mid - 16., 117., 32.);
        if button(
            ui,
            "start-single",
            start,
            "시험 실행  F5",
            false,
            self.can_request_run(),
        )
        .clicked()
        {
            self.request_run(ui.ctx(), crate::app::Section::Experiment);
        }
    }

    pub(crate) fn preparation(&self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        if self.pose_pending {
            label(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                "조건이 바뀌어 이전 결과를 닫았습니다.",
                font(14.),
                SOFT,
            );
            return;
        }
        let case = &self.draft;
        let duration = case.duration_us as f64 / 1e6;
        let lab = &self.setup.lab;
        let point = r.left_top() + vec2(12., 20.);
        let solver = if case.method == "rk4" {
            "정밀 비교"
        } else {
            "빠른 계산"
        };
        label(
            &p,
            point,
            Align2::LEFT_CENTER,
            "예정된 시험",
            bold(15.),
            WHITE,
        );
        let summary = format!(
            "{:.1} km/h     {:.2} s     {} µs     {solver}",
            case.input.speed_kmh, duration, case.step_us
        );
        label(
            &p,
            pos2(r.right() - 12., point.y),
            Align2::RIGHT_CENTER,
            summary,
            font(13.),
            MINT,
        );
        let v = r.shrink2(vec2(13., 49.));
        let caption = if let Some(map) = &lab.map {
            overview(&p, v, map);
            format!(
                "도로 {}개   장애물 {}개   센서 {}개     {}",
                map.roads.len(),
                map.obstacles.len(),
                lab.world.sensors.len(),
                if lab.follow_route.is_some() {
                    "도로 중심선 따라가기"
                } else {
                    "자유 주행"
                }
            )
        } else if let Some(profile) = case.profile() {
            let end = profile.length_m();
            let x = [("왼쪽", true), ("오른쪽", false)].map(|(side, left)| {
                (
                    side,
                    (0..=500)
                        .map(|k| profile.sample(end * k as f64 / 500., left).0)
                        .collect::<Vec<_>>(),
                )
            });
            curve(&p, v, &x, end, true);
            "거리별 노면 높이".into()
        } else if case.input.road.height_m != 0. {
            let road = &case.input.road;
            let end = road.front_distance_m + 2. * road.length_m;
            let values = (0..=500)
                .map(|k| {
                    let phase = ((end * k as f64 / 500. - road.front_distance_m) / road.length_m)
                        .clamp(0., 1.);
                    0.5 * road.height_m * (1. - (std::f64::consts::TAU * phase).cos())
                })
                .collect::<Vec<_>>();
            curve(&p, v, &[("높이", values)], end, true);
            format!(
                "노면 높이   {:.1} cm     시작 {:.1} m     길이 {:.1} m",
                100. * road.height_m,
                road.front_distance_m,
                road.length_m
            )
        } else if let Some(driver) = &lab.driver {
            let mut signals = ["조향", "가속", "제동"].map(|name| (name, Vec::with_capacity(501)));
            // Match the solver's hold of the last available driver sample.
            for k in 0..=500 {
                let at = duration * f64::from(k) / 500.;
                let n = driver.samples.partition_point(|s| s.time_s <= at);
                let s = &driver.samples[n - 1];
                for ((_, points), value) in
                    signals.iter_mut().zip([s.steering, s.throttle, s.brake])
                {
                    points.push(value);
                }
            }
            curve(&p, v, &signals, duration, false);
            "시간별 운전 입력".into()
        } else if lab.world.acc.is_some() || !lab.world.traffic.is_empty() {
            let lane = r.center().y;
            line(
                &p,
                pos2(v.left(), lane - 25.),
                pos2(v.right(), lane - 25.),
                BORDER,
            );
            line(
                &p,
                pos2(v.left(), lane + 25.),
                pos2(v.right(), lane + 25.),
                BORDER,
            );
            label(
                &p,
                v.center(),
                Align2::CENTER_CENTER,
                if lab.world.acc.is_some() {
                    "차간 거리 제어 켜짐"
                } else {
                    "차간 거리 제어 꺼짐"
                },
                bold(15.),
                WHITE,
            );
            format!(
                "주변 차량 {}대     센서 {}개     실행 후 감지 결과를 표시합니다.",
                lab.world.traffic.len(),
                lab.world.sensors.len()
            )
        } else {
            let c = &case.input.controls;
            let waves = c.waves();
            let active = [
                c.front_steer_deg != 0. || c.rear_steer_deg != 0.,
                c.front_drive_nm != 0.
                    || c.rear_drive_nm != 0.
                    || c.program.is_some_and(|p| p.pedal != 0.),
                c.brake_nm > 0.,
            ];
            let values = std::array::from_fn::<_, 3, _>(|j| {
                let points = if active[j] {
                    (0..=500)
                        .map(|k| waves[j].value(duration * f64::from(k) / 500.))
                        .collect()
                } else {
                    Vec::new()
                };
                (["조향", "구동", "제동"][j], points)
            });
            curve(&p, v, &values, duration, false);
            if active.contains(&true) {
                "설정한 크기 대비 입력 비율".into()
            } else {
                "평탄로에서 조작 없이 주행".into()
            }
        };
        label(
            &p,
            r.left_bottom() + vec2(12., -22.),
            Align2::LEFT_CENTER,
            caption,
            font(13.),
            SOFT,
        );
    }

    pub(crate) fn map_controls(&mut self, ui: &mut Ui) {
        if self.paused() {
            self.map_editor.hide_editor();
            self.paused_experiment(ui);
            return;
        }
        let lab = &mut Arc::make_mut(&mut self.setup).lab;
        let action = self
            .map_editor
            .show(ui, &mut lab.map, &mut lab.follow_route);
        if self.map_editor.changed {
            self.lab_changed();
        }
        if self.setup.lab.follow_route.is_some() {
            ui.label(RichText::new("도로 중심선을 향해 자동으로 조향합니다. 속도는 가감속 설정을 따릅니다. 도로 끝에서는 조향을 풉니다.").color(SOFT));
        }
        if self
            .setup
            .lab
            .map
            .as_ref()
            .is_some_and(|m| !m.obstacles.is_empty())
        {
            ui.label(
                RichText::new("장애물의 감지와 차체 겹침을 계산합니다. 충돌 반력은 없습니다.")
                    .color(SOFT),
            );
        }
        if let Some(action) = action
            && !self.busy()
        {
            self.playing = false;
            if let Err(e) = self.map_dialog(action) {
                self.fail(e);
            }
        }
    }
    fn map_dialog(&mut self, action: Action) -> Result<(), String> {
        match action {
            Action::Save => {
                if let Some(path) = work::pick_output("road.vms-map.json", "json") {
                    let map = self.setup.lab.map.as_ref().ok_or("지도가 없습니다.")?;
                    map.validate()?;
                    let data = serde_json::to_vec(map).map_err(|e| e.to_string())?;
                    runner::write_new(&path, &data).map_err(|e| e.to_string())?;
                    self.note("지도와 장애물을 새 파일에 저장했습니다.");
                }
            }
            Action::Load | Action::Import => {
                #[cfg(windows)]
                let path = if action == Action::Load {
                    work::pick_case()
                } else {
                    rfd::FileDialog::new()
                        .add_filter("OSM XML / Overpass JSON", &["osm", "xml", "json"])
                        .pick_file()
                };
                #[cfg(not(windows))]
                let path = work::pick_case();
                if let Some(path) = path {
                    self.load_map(&path, action == Action::Import)?;
                }
            }
        }
        Ok(())
    }
    pub(crate) fn load_map(&mut self, path: &Path, osm: bool) -> Result<(), String> {
        let bytes = runner::read_file(
            path,
            if osm {
                MAX_OSM_BYTES as u64
            } else {
                32 * 1024 * 1024
            },
        )
        .map_err(|e| e.to_string())?;
        let map = if osm {
            import_osm(&bytes, self.map_editor.import_origin()?)?
        } else {
            let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            serde_json::from_slice::<Map>(text).map_err(|e| e.to_string())?
        };
        map.validate()?;
        let lab = &mut Arc::make_mut(&mut self.setup).lab;
        lab.map = Some(map);
        lab.follow_route = None;
        self.map_editor.reset();
        self.lab_changed();
        Ok(())
    }
}

/// Scale the input graph in physical units. The horizontal coordinate is
/// always distance or time, even if an imported steering record is irregular.
fn curve(p: &Painter, r: Rect, signals: &[(&str, Vec<f64>)], end: f64, road: bool) {
    let left = r.left() + 56.;
    let chart = Rect::from_min_max(pos2(left, r.top() + 7.), r.right_bottom() - vec2(14., 22.));
    if !chart.is_positive() {
        return;
    }
    let (lo, hi) = signals
        .iter()
        .flat_map(|(_, v)| v)
        .fold((0_f64, 0_f64), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    let limit = if road { lo.abs().max(hi).max(1e-6) } else { 1. };
    let bottom = if lo < 0. { -limit } else { 0. };
    let top = if hi <= 0. && lo < 0. { 0. } else { limit };
    let y = |v: f64| chart.bottom() - chart.height() * ((v - bottom) / (top - bottom)) as f32;
    let x = |f: f32| chart.left() + chart.width() * f;
    for k in 0..=4 {
        let fraction = k as f32 / 4.;
        let px = x(fraction);
        line(p, pos2(px, chart.top()), pos2(px, chart.bottom()), BORDER);
        let n = end * f64::from(fraction);
        let decimals = if end < 0.1 {
            4
        } else if end < 10. {
            2
        } else {
            1
        };
        let text = if k == 0 {
            "0".to_owned()
        } else {
            format!("{n:.decimals$} {}", if road { "m" } else { "s" })
        };
        label(
            p,
            pos2(px, chart.bottom() + 13.),
            if k == 4 {
                Align2::RIGHT_CENTER
            } else {
                Align2::CENTER_CENTER
            },
            text,
            font(12.),
            SOFT,
        );
    }
    for v in [top, (top + bottom) * 0.5, bottom] {
        line(
            p,
            pos2(left, y(v)),
            pos2(chart.right(), y(v)),
            if v == 0. { DIM } else { BORDER },
        );
        let text = if road {
            if limit < 0.01 {
                format!("{:.2} mm", 1000. * v)
            } else {
                format!("{:.1} cm", 100. * v)
            }
        } else {
            format!("{:.0}%", 100. * v)
        };
        label(
            p,
            pos2(left - 8., y(v)),
            Align2::RIGHT_CENTER,
            text,
            font(12.),
            SOFT,
        );
    }
    let mut tag = r.right() - 2.;
    for (i, (name, v)) in signals.iter().enumerate().rev() {
        let color = [MINT, BLUE, BAD][i];
        if signals.len() > 1 {
            let center = pos2(tag, r.bottom() + 27.);
            label(p, center, Align2::RIGHT_CENTER, *name, font(12.5), WHITE);
            let length = if name.chars().count() == 3 { 42. } else { 31. };
            p.circle_filled(center - vec2(length, 0.), 3.5, color);
            tag -= length + 23.;
        }
        // A zero trace coincides with the labelled baseline.
        if v.len() < 2 || v.iter().all(|v| *v == 0.) {
            continue;
        }
        let points = v
            .iter()
            .enumerate()
            .map(|(k, vv)| pos2(x(k as f32 / (v.len() - 1) as f32), y(*vv)))
            .collect();
        p.add(Shape::line(points, Stroke::new(2_f32, color)));
    }
}
fn overview(p: &Painter, r: Rect, map: &Map) {
    let p = p.with_clip_rect(r);
    // At rest, show a local plan around the car independently of the 3D camera.
    let scale = (r.width() / 150.).min(r.height() / 64.);
    let origin = r.center() - vec2(r.width() * 0.27, 0.);
    let screen = |[x, y]: [f64; 2]| origin + vec2(x as f32, -(y as f32)) * scale;
    for road in &map.roads {
        for pair in road.centerline.windows(2) {
            let a = screen(pair[0]);
            let b = screen(pair[1]);
            if r.expand(road.width_m as f32 * scale)
                .intersects(Rect::from_two_pos(a, b))
            {
                p.line_segment(
                    [a, b],
                    Stroke::new((road.width_m as f32 * scale).max(1.), BORDER),
                );
                line(&p, a, b, DIM);
            }
        }
    }
    for obs in &map.obstacles {
        p.circle_filled(screen(obs.position_m), 3.5, BAD);
    }
    p.add(Shape::convex_polygon(
        vec![
            origin + vec2(8., 0.),
            origin + vec2(-6., 5.),
            origin + vec2(-6., -5.),
        ],
        MINT,
        Stroke::NONE,
    ));
    if map.osm.is_some() {
        label(
            &p,
            r.right_bottom(),
            Align2::RIGHT_BOTTOM,
            "© OpenStreetMap contributors",
            font(11.),
            WHITE,
        );
    }
}
