//! What is driven and how it is calculated: speed, time, road, grip and method.
//! Beginner controls are views on the very same numeric case as the CLI.
use super::Section;
use crate::{
    app::Workbench,
    ui::{form::*, names, theme::*, widgets::*},
    workspace::preferences::Panel,
};
use eframe::egui::*;
use vms_runner::full::Case;
use vms_vehicle::Method;

impl Workbench {
    pub(super) fn experiment(&mut self, ui: &mut Ui) {
        self.car_card(ui);
        self.comfort(ui);
        self.travel(ui);
        if let Some(profile) = self.draft.profile() {
            group(ui, "노면 높이");
            pair(
                ui,
                "좌우 노면 길이",
                &format!("{:.1} m", profile.length_m()),
            );
            note(
                ui,
                "거리별 높이와 경사를 바퀴마다 계산합니다. 3D에서 높은 곳은 밝게, 낮은 곳은 푸르게 표시합니다.",
            );
        } else if self.draft.input.road.height_m != 0. || self.initial.input.road.height_m != 0. {
            let road = &mut self.draft.input.road;
            group(ui, &format!("{} 설정", shape(road.height_m)));
            choice(
                ui,
                "sides",
                &names::named(names::TRACKS, names::track),
                &mut road.track,
            );
            let mut height = road.height_m.abs();
            let sign = if road.height_m < 0.
                || (road.height_m == 0. && self.initial.input.road.height_m < 0.)
            {
                -1.
            } else {
                1.
            };
            choice(
                ui,
                "bump-feel",
                &[(0.025, "낮게"), (0.05, "보통"), (0.075, "높게")],
                &mut height,
            );
            if height != road.height_m.abs() {
                road.height_m = height * sign;
            }
        } else {
            group(ui, "도로 형태");
            let g = self.draft.input.controls.program.unwrap_or_default();
            if g.grip_after.is_some() {
                note(ui, "주행 중 좌우 마찰이 바뀌는 평탄로입니다.");
            } else if g.grip[0] != g.grip[1] {
                note(ui, "좌우가 서로 다른 마찰을 가진 평탄로입니다.");
            } else if g.grip[0] < 1. {
                note(ui, "미끄러운 평탄로입니다.");
            } else {
                note(ui, "평탄로입니다. 세부 설정에서 요철을 추가할 수 있습니다.");
            }
        }
        group(ui, "노면 상태");
        let mu = &mut self.draft.params.mu;
        choice(
            ui,
            "mu",
            &[
                (0.95, "마른 길"),
                (0.6, "젖은 길"),
                (0.3, "눈길"),
                (0.15, "빙판"),
            ],
            mu,
        );
        if self
            .draft
            .input
            .controls
            .program
            .is_some_and(|p| p.min_grip() < 1.)
        {
            note(ui, "선택한 조건에 시나리오별 마찰 배율이 더 적용됩니다.");
        }
        note(
            ui,
            "마찰에 따라 그림이 달라집니다. 강수량과 수막 두께는 계산하지 않습니다.",
        );
        group(ui, "계산 방법");
        let before = self.draft.solver();
        let mut mode = before;
        choice(
            ui,
            "solver",
            &names::named(Method::ALL, names::method),
            &mut mode,
        );
        if before != mode {
            self.draft.method = mode.id().into();
        }
        note(
            ui,
            match mode {
                Method::Ros2w => "평소 시험과 여러 조건을 비교할 때 사용합니다.",
                Method::Rk4 => "같은 식을 더 잘게 나눠 풉니다. 시간이 더 걸립니다.",
            },
        );
        if ui
            .link(RichText::new("계산 방법의 차이 보기").font(font(13.)))
            .clicked()
        {
            self.studio.panel = Some(Panel::Solver);
        }
        self.preview_toggle(ui);
        if details(ui, &mut self.studio.open[Section::Experiment]) {
            self.solver_details(ui);
            if self.draft.profile().is_none() {
                let shape = shape(self.draft.input.road.height_m);
                group(ui, &format!("{shape} 세부 설정"));
                bump(ui, &mut self.draft);
            }
        }
        if let Some(s) = self.active_scenario() {
            group(ui, "살펴볼 신호");
            message(ui, s.watch);
        }
    }

    fn travel(&mut self, ui: &mut Ui) {
        group(ui, "주행 조건");
        let speed = &mut self.draft.input.speed_kmh;
        field(ui, "진입 속도", speed, 0.5, "km/h", 1);
        let mut duration = self.draft.duration_us as f64 / 1e6;
        if field(ui, "시험 시간", &mut duration, 0.05, "초", 3).changed() {
            self.draft.duration_us = (duration * 1e6).round() as u32;
        }
        if let Some(s) = self.active_scenario() {
            let c = &self.draft;
            let short = c.duration_us < s.duration_us;
            let bump = c.input.road;
            let miss =
                bump.height_m != 0. && c.input.speed_kmh / 3.6 * duration <= bump.front_distance_m;
            if s.speed_kmh == 0. && c.input.speed_kmh > 0. {
                note(
                    ui,
                    "현재 진입 속도에서 가속합니다. 멈춘 상태에서 출발하려면 권장 조건을 누르세요.",
                );
            } else if c.input.speed_kmh == 0.
                && s.speed_kmh > 0.
                && c.input.controls.front_drive_nm == 0.
                && c.input.controls.rear_drive_nm == 0.
                && !c.input.controls.program.is_some_and(|p| p.pedal > 0.)
            {
                note(
                    ui,
                    "진입 속도가 0이고 구동 입력이 없어 차가 움직이지 않습니다.",
                );
            } else if miss {
                ui.label(
                    RichText::new("현재 속도로는 시험 중 요철에 닿지 못할 수 있습니다.")
                        .font(font(12.5))
                        .color(BAD),
                );
            } else if short {
                ui.label(
                    RichText::new("시험이 끝날 때까지 모든 동작을 보지 못할 수 있습니다.")
                        .font(font(12.5))
                        .color(BLUE),
                );
            }
            if (c.input.speed_kmh != s.speed_kmh || short || miss)
                && action(
                    ui,
                    "recommended",
                    &format!(
                        "권장 조건 적용    {:.0} km/h  ·  {:.1}초",
                        s.speed_kmh,
                        s.duration_us as f64 * 1e-6
                    ),
                    true,
                )
            {
                self.recommend();
            }
            if short
                && action(
                    ui,
                    "extend-only",
                    &format!("속도 유지하고 {:.1}초로 연장", s.duration_us as f64 * 1e-6),
                    true,
                )
            {
                self.draft.duration_us = s.duration_us;
            }
        }
    }

    fn preview_toggle(&mut self, ui: &mut Ui) {
        ui.add_space(6.);
        if ui.checkbox(&mut self.studio.auto_preview,"입력 변경 시 자동 미리보기")
            .on_hover_text("자동 미리보기는 저장하지 않습니다. 시험 실행은 매번 초기 상태에서 새로 계산합니다.")
            .changed() && self.studio.auto_preview && !self.calculated(){
                self.edited();
        }
    }

    fn solver_details(&mut self, ui: &mut Ui) {
        group(ui, "계산과 기록");
        let case = &mut self.draft;
        pair(ui, "적분 방법", names::algorithm(case.solver()));
        match case.solver() {
            Method::Rk4 => note(
                ui,
                &format!(
                    "한 간격을 {}회로 나눕니다. 내부 간격은 최대 50 µs입니다.",
                    case.substeps()
                ),
            ),
            Method::Ros2w => note(
                ui,
                "2차 적분법을 쓰고 타이어의 접촉이 급변하면 간격을 더 잘게 나눕니다.",
            ),
        }
        choice(
            ui,
            "step",
            &[(1000, "1 ms"), (500, "0.5 ms"), (250, "0.25 ms")],
            &mut case.step_us,
        );
        field(ui, "계산 간격", &mut case.step_us, 50., "µs", 0);
        note(
            ui,
            "1,000 µs는 1 ms입니다. 한 시험은 최대 40,000단계입니다.",
        );
        let mut seed = case.seed;
        if field(ui, "난수 시드", &mut seed, 1., "", 0).changed() {
            self.studio.named_error = case.reseed(seed).err().map(|e| e.to_string());
        }
        if let Some(p) = case.profile() {
            pair(ui, "노면 표본 간격", &format!("{:.4} m", p.spacing_m()));
        }
        field(ui, "마찰계수", &mut case.params.mu, 0.01, "", 3);
        note(ui, "숫자를 클릭해 입력하거나 좌우로 끌어 바꿀 수 있습니다.");
    }
}

/// Name of a bump of this height.
fn shape(height_m: f64) -> &'static str {
    if height_m < 0. {
        names::DIP
    } else {
        names::BUMP
    }
}

fn bump(ui: &mut Ui, c: &mut Case) {
    steady(ui, "bump", |ui| bump_rows(ui, c));
}

fn bump_rows(ui: &mut Ui, c: &mut Case) {
    choice(
        ui,
        "road-track",
        &names::named(names::TRACKS, names::track),
        &mut c.input.road.track,
    );
    let road = &mut c.input.road;
    let mut height = road.height_m * 1000.;
    if field(ui, "높이", &mut height, 1., "mm", 1).changed() {
        road.height_m = height / 1000.;
    }
    field(ui, "길이", &mut road.length_m, 0.025, "m", 2);
    field(ui, "앞바퀴 거리", &mut road.front_distance_m, 0.1, "m", 2);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let mid = r.center().x;
    let y = if height >= 0. {
        r.bottom() - 17.
    } else {
        r.top() + 17.
    };
    let ht = if height == 0. {
        0.
    } else {
        height.signum() as f32 * (height.abs() as f32 * 0.55).clamp(5., 39.)
    };
    let width = r.width() * 0.68;
    let segments: Vec<_> = (0..=72)
        .map(|j| {
            let u = j as f32 / 72.;
            pos2(
                mid + width * (u - 0.5),
                y - ht * 0.5 * (1. - (u * std::f32::consts::TAU).cos()),
            )
        })
        .collect();
    line(&p, pos2(r.left() + 9., y), pos2(r.right() - 9., y), DIM);
    for i in 0..6 {
        let a = mid - width * 0.5 + i as f32 * width / 6.;
        line(&p, pos2(a, y - ht), pos2(a + width / 12., y - ht), BORDER);
    }
    p.add(Shape::line(segments, Stroke::new(2_f32, MINT)));
    label(
        &p,
        pos2(
            mid,
            if height >= 0. {
                r.bottom() - 8.
            } else {
                r.top() + 8.
            },
        ),
        Align2::CENTER_CENTER,
        format!("{:.2} m", road.length_m),
        mono(11.),
        SOFT,
    );
}
