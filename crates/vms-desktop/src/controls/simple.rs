//! Beginner controls are views on the very same numeric case as the CLI.
use super::*;
use pickers::card_button;
pub(super) fn body_name(kind: VehicleKind) -> &'static str {
    match kind {
        VehicleKind::Sedan => "세단",
        VehicleKind::Suv => "SUV",
        VehicleKind::Hatchback => "해치백",
        VehicleKind::Sport => "스포츠 쿠페",
        VehicleKind::Minivan => "미니밴",
        VehicleKind::Pickup => "픽업",
    }
}
pub(super) fn body_trait(kind: VehicleKind) -> &'static str {
    match kind {
        VehicleKind::Sedan => "일상 주행",
        VehicleKind::Suv => "높은 차체",
        VehicleKind::Hatchback => "짧은 차체",
        VehicleKind::Sport => "낮은 무게중심",
        VehicleKind::Minivan => "넓은 실내",
        VehicleKind::Pickup => "긴 축거",
    }
}
pub(super) fn link_name(kind: Linkage) -> &'static str {
    match kind {
        Linkage::MacPherson => "맥퍼슨 스트럿",
        Linkage::DoubleWishbone => "더블 위시본",
        Linkage::MultiLink => "멀티링크",
        Linkage::TorsionBeam => "토션빔",
        Linkage::LeafAxle => "판스프링 일체축",
    }
}
pub(super) fn power_name(kind: Power) -> &'static str {
    match kind {
        Power::Electric => "전기",
        Power::Hybrid => "하이브리드",
        Power::Gasoline => "가솔린",
        Power::Diesel => "디젤",
    }
}
pub(super) fn driven_name(kind: Driven) -> &'static str {
    match kind {
        Driven::Front => "전륜구동",
        Driven::Rear => "후륜구동",
        Driven::All => "사륜구동",
    }
}
pub(super) fn action(ui: &mut Ui, id: &str, title: &str, enabled: bool) -> bool {
    let r = ui.allocate_space(vec2(ui.available_width(), 32.)).1;
    button(ui, id, r, title, false, enabled).clicked()
}
pub(super) fn message(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font(13.)).color(SOFT));
}
pub(super) fn details(ui: &mut Ui, open: &mut bool) -> bool {
    ui.add_space(4.);
    let r = ui.allocate_space(vec2(ui.available_width(), 33.)).1;
    let spacing = ui.spacing().item_spacing.y;
    ui.ctx().data_mut(|d| {
        if let Some((anchor, origin)) = d.get_temp::<(Id, f32)>(Id::new("detail-origin")) {
            d.insert_temp(anchor, (r.top() - origin - spacing).max(0.));
        }
    });
    let title = if *open {
        "세부 설정 접기"
    } else {
        "세부 설정"
    };
    if button(ui, "show-details", r, title, false, true).clicked() {
        *open = !*open;
        if *open {
            ui.scroll_to_rect(r, Some(Align::Min));
        }
        ui.ctx().request_discard("show the new details viewport");
    }
    if *open
        && ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(Id::new("focus-details")))
            == Some(true)
    {
        ui.scroll_to_rect(r, Some(Align::Min));
    }
    icon(
        ui.painter(),
        r.left_center() + vec2(15., 0.),
        14.,
        SOFT,
        Icon::Sliders,
    );
    let center = r.right_center() - vec2(16., 0.);
    let a = if *open { -1. } else { 1. };
    ui.painter().add(Shape::line(
        vec![
            center + vec2(-4., -2. * a),
            center + vec2(0., 2. * a),
            center + vec2(4., -2. * a),
        ],
        Stroke::new(1.6_f32, SOFT),
    ));
    *open
}

fn dropdown<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    choices: &[T],
    title: fn(T) -> &'static str,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(font(13.)).color(SOFT));
        let size = (ui.available_width() - 2.).min(176.);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ComboBox::from_id_salt(name)
                .width(size)
                .selected_text(RichText::new(title(*value)).font(bold(13.)))
                .show_ui(ui, |ui| {
                    for &v in choices {
                        ui.selectable_value(value, v, title(v));
                    }
                });
        });
    });
}

impl Workbench {
    pub(super) fn apply_edit(&mut self, old: &Case) {
        if self.studio.named_error.is_none()
            && self.draft.params == self.initial.params
            && self.draft.input.speed_kmh == self.initial.input.speed_kmh
            && self.draft.duration_us == self.initial.duration_us
            && self.draft.step_us == self.initial.step_us
            && self.draft.seed == self.initial.seed
        {
            return;
        }
        if self.selected_preset.is_some()
            && (old.input.speed_kmh != self.draft.input.speed_kmh
                || old.params != self.draft.params
                || old.duration_us != self.draft.duration_us
                || old.step_us != self.draft.step_us
                || old.seed != self.draft.seed)
        {
            // No generator is called with a non-finite speed, invalid geometry or zero step.
            self.rebuild();
        }
    }
    pub(super) fn repair(&mut self, ui: &mut Ui) {
        if !(1..=1000).contains(&self.draft.step_us) {
            if action(ui, "fix-dt", "간격을 1 ms로 변경", true) {
                self.draft.step_us = 1000;
            }
        } else if !(1..=40_000).contains(&self.draft.ticks())
            || !self.draft.duration_us.is_multiple_of(self.draft.step_us)
        {
            let dt = self.draft.step_us;
            let us =
                ((self.draft.duration_us as f64 / dt as f64).round() as u32).clamp(1, 40_000) * dt;
            if action(
                ui,
                "fix-duration",
                &format!("시험 시간을 {:.6}초로 맞추기", us as f64 / 1e6),
                true,
            ) {
                self.draft.duration_us = us;
            }
        } else if self.draft.method == "rk4" && action(ui, "fix-method", "빠른 계산 사용", true)
        {
            self.draft.method = "ros2w".into();
        }
    }
    pub(super) fn recommend(&mut self) {
        if let Some(s) = self.active_scenario() {
            self.draft.input.speed_kmh = s.speed_kmh;
            self.draft.duration_us = s.duration_us;
        }
    }
    fn car_card(&mut self, ui: &mut Ui) {
        let params = &self.draft.params;
        let r = ui.allocate_space(vec2(ui.available_width(), 94.)).1;
        let response = card_button(ui, "vehicle-card", r, "차량 바꾸기", false);
        let p = ui.painter_at(r);
        let width = (r.width() * 0.56).min(175.);
        if let Some(id) = self
            .setup
            .vehicle_label
            .as_deref()
            .and_then(|n| self.garage.photo(ui.ctx(), params, n))
        {
            let w = (width - 9.).min(2. * (r.height() - 12.));
            p.image(
                id,
                Rect::from_center_size(
                    pos2(r.left() + width * 0.5, r.center().y),
                    vec2(w, w * 0.5),
                ),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        } else {
            vehicle_art::paint_params(
                &p,
                rect(r.left() + 6., r.top() + 6., width - 9., r.height() - 12.),
                params,
                true,
            );
        }
        let left = r.left() + width + 7.;
        let text = params.design.map_or("파일 차량", |d| body_name(d.kind));
        label(
            &p,
            pos2(left, r.top() + 22.),
            Align2::LEFT_CENTER,
            text,
            bold(15.5),
            WHITE,
        );
        label(
            &p,
            pos2(left, r.top() + 45.),
            Align2::LEFT_CENTER,
            params.design.map_or_else(
                || "직접 설정".to_owned(),
                |d| {
                    format!(
                        "{}  {}",
                        power_name(d.power),
                        match d.driven {
                            Driven::Front => "전륜",
                            Driven::Rear => "후륜",
                            Driven::All => "사륜",
                        }
                    )
                },
            ),
            font(12.5),
            SOFT,
        );
        label(
            &p,
            pos2(left, r.top() + 70.),
            Align2::LEFT_CENTER,
            "차량 바꾸기",
            bold(13.),
            MINT,
        );
        icon(&p, pos2(left + 77., r.top() + 70.), 12., MINT, Icon::Arrow);
        if response
            .on_hover_text("차량 그림을 누르면 기본 6개 차종과 아이오닉 5 중에서 고를 수 있습니다.")
            .clicked()
        {
            self.studio.panel = Some(Panel::Vehicles);
        }
        if let Some(name) = self.setup.vehicle_label.as_deref().or_else(|| {
            params
                .design
                .and_then(|d| d.variant)
                .map(|_| "Hyundai IONIQ 5")
        }) {
            ui.label(RichText::new(name).font(bold(14.)).color(MINT));
        }
    }
    fn comfort(&mut self, ui: &mut Ui) {
        let Some(mut design) = self.draft.params.design else {
            return;
        };
        group(ui, "승차감");
        let current = design.ride;
        choice(
            ui,
            "comfort",
            &[
                (Ride::Soft, "부드럽게"),
                (Ride::Balanced, "균형"),
                (Ride::Firm, "탄탄하게"),
            ],
            &mut design.ride,
        );
        if current != design.ride {
            self.choose_design(design, true);
        }
        let edited = studio::vehicle_edits(design, &self.draft.params);
        if edited.iter().any(|s| s.starts_with("suspension")) {
            note(
                ui,
                "직접 바꾼 현가 수치는 유지됩니다. 차량 설정에서 기본값으로 되돌릴 수 있습니다.",
            );
        } else {
            note(
                ui,
                match design.ride {
                    Ride::Soft => "충격을 부드럽게 받지만 차체가 더 기울 수 있어요.",
                    Ride::Balanced => "노면 충격과 차체 흔들림을 함께 고려합니다.",
                    Ride::Firm => "차체 기울기를 줄이지만 충격이 더 클 수 있어요.",
                },
            );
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
            group(
                ui,
                if road.height_m < 0. {
                    "구덩이 설정"
                } else {
                    "방지턱 설정"
                },
            );
            choice(
                ui,
                "sides",
                &[
                    (Track::Both, "양쪽"),
                    (Track::Left, "왼쪽"),
                    (Track::Right, "오른쪽"),
                ],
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
        let mut mode = usize::from(self.draft.method == "rk4");
        let before = mode;
        choice(
            ui,
            "solver",
            &[(0, "빠른 계산"), (1, "정밀 비교")],
            &mut mode,
        );
        if before != mode {
            self.draft.method = if mode == 0 { "ros2w" } else { "rk4" }.into();
        }
        note(
            ui,
            if mode == 0 {
                "평소 시험과 여러 조건을 비교할 때 사용합니다."
            } else {
                "같은 식을 더 잘게 나눠 풉니다. 시간이 더 걸립니다."
            },
        );
        if ui
            .link(RichText::new("계산 방법의 차이 보기").font(font(13.)))
            .clicked()
        {
            self.studio.panel = Some(Panel::Solver);
        }
        self.preview_toggle(ui);
        if details(ui, &mut self.studio.detail[0]) {
            self.solver_details(ui);
            if self.draft.profile().is_none() {
                group(
                    ui,
                    if self.draft.input.road.height_m < 0. {
                        "구덩이 세부 설정"
                    } else {
                        "방지턱 세부 설정"
                    },
                );
                bump(ui, &mut self.draft);
            }
        }
        if let Some(s) = self.active_scenario() {
            group(ui, "살펴볼 신호");
            message(ui, s.watch);
        }
    }
    fn solver_details(&mut self, ui: &mut Ui) {
        group(ui, "계산과 기록");
        let case = &mut self.draft;
        if case.method == "rk4" {
            pair(ui, "적분 방법", "RK4");
            note(
                ui,
                &format!(
                    "한 간격을 {}회로 나눕니다. 내부 간격은 최대 50 µs입니다.",
                    case.substeps()
                ),
            );
        } else {
            pair(ui, "적분 방법", "ROS2-W");
            note(
                ui,
                "2차 적분법을 쓰고 타이어의 접촉이 급변하면 간격을 더 잘게 나눕니다.",
            );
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
    pub(super) fn vehicle_setup(&mut self, ui: &mut Ui) {
        self.car_card(ui);
        if action(ui, "personal-garage", "내 차량 보관함", !self.busy()) {
            self.open_garage();
        }
        if self.setup.vehicle_label.is_some() {
            note(
                ui,
                "사진은 카드에만 표시합니다. 3D는 선택한 차종의 기본 외형입니다.",
            );
        }
        if let Some(mut d) = self.draft.params.design {
            self.comfort(ui);
            d.ride = self.draft.params.design.unwrap().ride;
            group(ui, "동력과 구동");
            dropdown(ui, "동력원", &mut d.power, &Power::ALL, power_name);
            choice(
                ui,
                "driven",
                &[
                    (Driven::Front, "전륜"),
                    (Driven::Rear, "후륜"),
                    (Driven::All, "사륜"),
                ],
                &mut d.driven,
            );
            note(
                ui,
                match d.power {
                    Power::Electric => "전동기로 구동합니다. 저속에서 큰 토크를 쓸 수 있습니다.",
                    Power::Hybrid => {
                        "엔진과 모터의 힘을 합칩니다. 배터리 잔량은 계산하지 않습니다."
                    }
                    Power::Gasoline => "가솔린 엔진의 회전 속도에 따른 구동력 한계를 적용합니다.",
                    Power::Diesel => "저속 토크가 큰 디젤의 구동력 한계를 적용합니다.",
                },
            );
            if !self
                .draft
                .input
                .controls
                .program
                .is_some_and(|p| p.pedal > 0.)
            {
                note(
                    ui,
                    "구동력 차이는 가속 페달을 쓰는 시험에서 볼 수 있습니다.",
                );
            }
            group(ui, "현가장치");
            dropdown(
                ui,
                "앞바퀴",
                &mut d.linkage[0],
                &[
                    Linkage::MacPherson,
                    Linkage::DoubleWishbone,
                    Linkage::MultiLink,
                ],
                link_name,
            );
            dropdown(ui, "뒷바퀴", &mut d.linkage[1], &Linkage::ALL, link_name);
            note(
                ui,
                "형식별 질량과 스프링, 감쇠, 좌우 연결 효과를 바퀴 기준으로 근사합니다. 링크의 실제 궤적은 계산하지 않습니다.",
            );
            if Some(d) != self.draft.params.design {
                self.choose_design(d, true);
            }
            let changes = studio::vehicle_edits(d, &self.draft.params);
            if !changes.is_empty() {
                message(
                    ui,
                    "직접 입력한 제원을 유지합니다. 질량이나 바퀴 위치를 바꿔도 관성, 현가와 타이어가 함께 보정되지는 않습니다.",
                );
            }
            if !changes.is_empty()
                && action(
                    ui,
                    "reset-overrides",
                    &format!("직접 바꾼 값 {}개 되돌리기", changes.len()),
                    true,
                )
            {
                self.choose_design(d, false);
            }
        } else {
            message(
                ui,
                "직접 지정한 차량입니다. 차종을 고르면 해당 차종의 현가와 동력 구성을 쓸 수 있습니다.",
            );
        }
        self.aero_choice(ui);
        let p = &self.draft.params;
        pair(
            ui,
            "전체 질량",
            &format!("{:.0} kg", p.sprung_mass_kg + 4. * p.unsprung_mass_kg),
        );
        pair(ui, "앞뒤 바퀴 거리", &format!("{:.2} m", p.a_m + p.b_m));
        if details(ui, &mut self.studio.detail[1]) {
            if p.tire.is_some() && action(ui, "to-tire", "타이어 힘 곡선 보기", true) {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("focus-tire"), true));
            }
            self.aero_fields(ui);
            vehicle(ui, &mut self.draft);
            if let Some(axles) = &mut self.draft.params.suspension {
                for (i, x) in axles.iter_mut().enumerate() {
                    let title = if i == 0 {
                        "앞축 현가"
                    } else {
                        "뒤축 현가"
                    };
                    group(ui, title);
                    steady(ui, title, |ui| {
                        field(ui, "스프링 강성", &mut x.spring_n_per_m, 100., "N/m", 1);
                        field(ui, "롤 강성 계수", &mut x.anti_roll_n_per_m, 100., "N/m", 1);
                        for (side, lo, hi, knee) in [
                            (
                                "압축",
                                &mut x.compression_low_n_s_per_m,
                                &mut x.compression_high_n_s_per_m,
                                &mut x.compression_knee_mps,
                            ),
                            (
                                "복원",
                                &mut x.rebound_low_n_s_per_m,
                                &mut x.rebound_high_n_s_per_m,
                                &mut x.rebound_knee_mps,
                            ),
                        ] {
                            field(ui, &format!("{side} 저속 감쇠"), lo, 10., "N s/m", 1);
                            field(ui, &format!("{side} 고속 감쇠"), hi, 10., "N s/m", 1);
                            field(ui, &format!("{side} 전환 속도"), knee, 0.005, "m/s", 3);
                        }
                        field(ui, "압축 여유", &mut x.bump_gap_m, 0.001, "m", 3);
                        field(ui, "복원 여유", &mut x.rebound_gap_m, 0.001, "m", 3);
                        field(ui, "압축 스토퍼", &mut x.bump_stop_n_per_m, 500., "N/m", 0);
                        field(
                            ui,
                            "복원 스토퍼",
                            &mut x.rebound_stop_n_per_m,
                            500.,
                            "N/m",
                            0,
                        );
                        field(ui, "스토퍼 전환 길이", &mut x.stop_blend_m, 0.001, "m", 4);
                        field(
                            ui,
                            "스토퍼 감쇠",
                            &mut x.stop_damping_s_per_m,
                            0.01,
                            "s/m",
                            3,
                        );
                    });
                }
            }
        }
    }

    pub(super) fn search(&mut self, ui: &mut Ui) -> bool {
        if self.setup.active() {
            group(ui, "단일 시험 사용 중");
            message(
                ui,
                "주변 차량, 센서, 차량 컴퓨터와 운전 기록은 단일 CPU 시험에서만 계산합니다. 배치로 바꾸려면 먼저 이 조건을 꺼 주세요.",
            );
            if action(ui, "suspend-lab", "실험 설정을 잠시 끄기", true) {
                self.suspend_lab();
            }
            return false;
        }
        if self.rig.suspended.is_some()
            && action(ui, "resume-lab-batch", "실험 설정 다시 켜기", true)
        {
            self.resume_lab();
            return false;
        }
        group(ui, "비교할 조건");
        let nonlinear = self.draft.params.suspension.is_some();
        message(
            ui,
            "진입 속도와 현가장치의 움직임을 바꾸며 여러 시험을 한 번에 계산합니다.",
        );
        let s = &mut self.config;
        let mut n = if s.samples[0] == s.samples[1] {
            s.samples[0]
        } else {
            0
        };
        let old = n;
        choice(
            ui,
            "batch-size",
            &[(3, "간단히"), (8, "기본"), (32, "촘촘히")],
            &mut n,
        );
        if old != n {
            s.samples = [n; 2];
        }
        let count = u64::from(s.samples[0]) * u64::from(s.samples[1]);
        pair(
            ui,
            "시험 조합",
            &format!("{} × {} = {}개", s.samples[0], s.samples[1], count),
        );
        pair(
            ui,
            "진입 속도",
            &format!("{:.1} ~ {:.1} km/h", s.speed[0], s.speed[1]),
        );
        let value = if nonlinear { s.scale } else { s.damping };
        if nonlinear {
            pair(
                ui,
                "앞뒤 감쇠",
                &format!("{:.2} ~ {:.2}배", value[0], value[1]),
            );
            note(
                ui,
                "1배가 현재 차량입니다. 배율이 클수록 현가장치가 움직일 때 저항이 큽니다.",
            );
        } else {
            pair(
                ui,
                "감쇠계수",
                &format!("{:.0} ~ {:.0} N s/m", value[0], value[1]),
            );
        }
        note(
            ui,
            "조향과 제동 명령은 고정합니다. 상하 가속도가 작은 순서로 정렬합니다.",
        );
        group(ui, "계산 장치");
        choice(
            ui,
            "backend",
            &[
                (Backend::Auto, "자동"),
                (Backend::Cpu, "CPU"),
                (Backend::Gpu, "GPU"),
            ],
            &mut s.options.backend,
        );
        note(
            ui,
            match s.options.backend {
                Backend::Auto => {
                    "작은 시험은 CPU로, 큰 시험은 두 장치의 처리 시간을 재서 선택합니다."
                }
                Backend::Cpu => "한 번에 여러 조건을 CPU로 계산합니다.",
                Backend::Gpu => "GPU로 후보를 고르고 CPU로 다시 확인합니다.",
            },
        );
        group(ui, "작업 우선순위");
        choice(
            ui,
            "budget",
            &[
                (Budget::Background, "다른 작업"),
                (Budget::Balanced, "균형"),
                (Budget::Throughput, "계산 속도"),
            ],
            &mut s.options.budget,
        );
        if details(ui, &mut self.studio.detail[3]) {
            for (i, name, vals, unit, step, dec) in [
                (0, "진입 속도", &mut s.speed, "km/h", 0.5, 1),
                if nonlinear {
                    (1, "감쇠 배율", &mut s.scale, "배", 0.01, 3)
                } else {
                    (1, "감쇠계수", &mut s.damping, "N s/m", 10., 1)
                },
            ] {
                group(ui, name);
                field(ui, "최솟값", &mut vals[0], step, unit, dec);
                field(ui, "최댓값", &mut vals[1], step, unit, dec);
                field(ui, "조건 수", &mut s.samples[i], 1., "개", 0);
            }
        }
        if self.draft.method != "ros2w" {
            note(ui, "여러 조건 비교는 빠른 계산을 사용합니다.");
            if action(ui, "switch-fast", "빠른 계산으로 바꾸기", true) {
                self.draft.method = "ros2w".into();
            }
            return false;
        }
        let ok = s.samples.iter().all(|&v| v >= 2)
            && count <= 65_536
            && s.speed[0] <= s.speed[1]
            && value[0] <= value[1]
            && count.saturating_mul(u64::from(self.draft.ticks())) <= 500_000_000;
        if !ok {
            note(
                ui,
                "최솟값과 최댓값을 확인하세요. 각 축은 2개 이상, 전체는 65,536개와 5억 계산 단계 이내여야 합니다.",
            );
        }
        action(ui, "start-sweep", "여러 조건 계산하기", ok)
    }
}
