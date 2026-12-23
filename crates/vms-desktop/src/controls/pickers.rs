use super::*;

impl Workbench {
    pub fn pickers(&mut self, ctx: &Context) {
        let Some(panel) = self.studio.panel else {
            return;
        };
        let (title, width): (&str, f32) = match panel {
            Panel::Vehicles => ("차량 선택", 850.),
            Panel::Scenarios => ("시나리오 찾기", 880.),
            Panel::Solver => ("계산 방법 고르기", 520.),
            Panel::Reset => ("되돌릴 항목 선택", 430.),
        };
        let frame = Frame::new()
            .fill(PANEL)
            .corner_radius(12)
            .stroke(Stroke::new(1_f32, BORDER))
            .inner_margin(22);
        let response = Modal::new(Id::new(("selector", panel as u8)))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(162))
            .show(ctx, |ui| {
                ui.set_width(width.min(ctx.screen_rect().width() - 80.));
                let r = ui.allocate_space(vec2(ui.available_width(), 31.)).1;
                label(
                    ui.painter(),
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    title,
                    bold(21.),
                    WHITE,
                );
                if icon_button(
                    ui,
                    "close-picker",
                    Rect::from_center_size(r.right_center() - vec2(15., 0.), vec2(30., 30.)),
                    Icon::Close,
                    "닫기   Esc",
                    false,
                )
                .clicked()
                {
                    self.studio.panel = None;
                }
                ui.add_space(2.);
                match panel {
                    Panel::Vehicles => self.vehicles(ui),
                    Panel::Scenarios => self.library(ui, ctx),
                    Panel::Solver => self.solvers(ui, ctx),
                    Panel::Reset => self.reset_menu(ui, ctx),
                }
            });
        if response.should_close() {
            self.studio.panel = None;
        }
    }
    fn vehicles(&mut self, ui: &mut Ui) {
        let old = self.draft.params.design;
        let edited = old
            .map(|d| studio::vehicle_edits(d, &self.draft.params).len())
            .unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("기본 6종은 합성 차량입니다.     공개 제원 차량").color(SOFT));
            if ui.selectable_label(old.is_some_and(|d|d.variant.is_some()),RichText::new("SUV   Hyundai IONIQ 5   →").color(MINT).strong())
                .on_hover_text("롱레인지 2WD 19인치 근사 모델로 차량 제원을 교체합니다. 노면 마찰은 유지합니다.")
                .clicked() {
                self.use_vehicle(vms_vehicle::ioniq5(),"Hyundai IONIQ 5".into());
            }
        });
        ui.add_space(5.);
        let w = (ui.available_width() - 24.) / 3.;
        let h = ((ui.ctx().screen_rect().height() - 253.) / 2.).clamp(154., 200.);
        let mut selected = None;
        for row in VehicleKind::ALL.chunks(3) {
            let r = ui.allocate_space(vec2(ui.available_width(), h)).1;
            for (i, &kind) in row.iter().enumerate() {
                let design = Design::standard(kind);
                let chosen = old.is_some_and(|d| d.kind == kind && d.variant.is_none());
                let params = design.params();
                let card = rect(r.left() + i as f32 * (w + 12.), r.top(), w, h);
                let hit = card_button(ui, ("kind", kind.id()), card, body_name(kind), chosen);
                let p = ui.painter_at(card);
                label(
                    &p,
                    card.left_top() + vec2(14., 21.),
                    Align2::LEFT_CENTER,
                    body_name(kind),
                    bold(16.),
                    if chosen { MINT } else { WHITE },
                );
                if chosen {
                    icon(
                        &p,
                        card.right_top() + vec2(-21., 21.),
                        17.,
                        MINT,
                        Icon::Check,
                    );
                } else {
                    label(
                        &p,
                        card.right_top() + vec2(-14., 21.),
                        Align2::RIGHT_CENTER,
                        body_trait(kind),
                        font(12.),
                        SOFT,
                    );
                }
                let drawing = rect(card.left() + 12., card.top() + 32., w - 24., h - 80.);
                vehicle_art::paint(&p, drawing, kind, vehicle_art::color(kind), true);
                let mass = params.sprung_mass_kg + 4. * params.unsprung_mass_kg;
                label(
                    &p,
                    card.center_bottom() - vec2(0., 34.),
                    Align2::CENTER_CENTER,
                    format!(
                        "{}    /    {}",
                        power_name(design.power),
                        driven_name(design.driven)
                    ),
                    bold(13.),
                    WHITE,
                );
                label(
                    &p,
                    card.center_bottom() - vec2(0., 15.),
                    Align2::CENTER_CENTER,
                    format!(
                        "차량 질량 {mass:.0} kg     축거 {:.2} m",
                        params.a_m + params.b_m
                    ),
                    font(12.),
                    SOFT,
                );
                if hit
                    .on_hover_text(format!(
                        "앞 {} / 뒤 {}\n{}",
                        link_name(design.linkage[0]),
                        link_name(design.linkage[1]),
                        body_trait(kind)
                    ))
                    .clicked()
                {
                    selected = Some(kind);
                }
            }
            ui.add_space(4.);
        }
        if old.is_some() {
            ui.checkbox(
                &mut self.studio.keep_edits,
                if edited > 0 {
                    format!("변경한 승차감과 구동 방식, 현가 형식, 직접 입력한 값 {edited}개 유지")
                } else {
                    "변경한 승차감, 구동 방식과 현가 형식 유지".to_owned()
                },
            );
            note(
                ui,
                if edited > 0 && self.studio.keep_edits {
                    "직접 입력한 값은 새 차의 기본 제원보다 우선합니다. 관성과 현가가 새 질량에 맞는지 확인하세요."
                } else {
                    "위 수치는 각 차종의 기본 구성입니다. 노면 상태와 시험 조건은 유지됩니다."
                },
            );
        } else {
            message(
                ui,
                "차종을 고르면 현재 차량 제원을 교체합니다. 원본 파일과 기록은 그대로 남습니다.",
            );
        }
        if let Some(kind) = selected {
            let mut next = Design::standard(kind);
            if let Some(prev) = old
                && self.studio.keep_edits
            {
                let base = if prev.variant.is_some() {
                    Design::ioniq5()
                } else {
                    Design::standard(prev.kind)
                };
                if prev.ride != base.ride {
                    next.ride = prev.ride;
                }
                if prev.power != base.power {
                    next.power = prev.power;
                }
                if prev.driven != base.driven {
                    next.driven = prev.driven;
                }
                for i in 0..2 {
                    if prev.linkage[i] != base.linkage[i] {
                        next.linkage[i] = prev.linkage[i];
                    }
                }
            }
            self.choose_design(next, self.studio.keep_edits);
        }
    }

    fn library(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut groups = vec![];
        for test in ALL {
            if !groups.contains(&test.group) {
                groups.push(test.group);
            }
        }
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.add_sized(
                [w - 310., 33.],
                TextEdit::singleline(&mut self.studio.query)
                    .hint_text("시험 이름이나 관심 항목 검색   예) 제동, 롤, 차로 변경")
                    .margin(vec2(10., 8.)),
            );
            if ui.button("지우기").clicked() {
                self.studio.query.clear();
                self.studio.group = None;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "유지할 조건   {:.1} km/h    {:.2}초",
                        self.draft.input.speed_kmh,
                        self.draft.duration_us as f64 * 1e-6
                    ))
                    .color(MINT)
                    .font(bold(13.)),
                );
            });
        });
        ui.horizontal_wrapped(|ui| {
            for g in std::iter::once(None).chain(groups.iter().copied().map(Some)) {
                let selected = self.studio.group == g;
                let id = g.unwrap_or("전체");
                let text =
                    RichText::new(id)
                        .font(bold(13.))
                        .color(if selected { INK } else { SOFT });
                if ui
                    .add(
                        Button::new(text)
                            .fill(if selected { MINT } else { RAISED })
                            .corner_radius(5)
                            .min_size(vec2(64., 31.)),
                    )
                    .clicked()
                {
                    self.studio.group = g;
                }
            }
        });
        let q = self.studio.query.trim().to_lowercase().replace(' ', "");
        let matches = ALL
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                self.studio.group.is_none_or(|group| s.group == group)
                    && (q.is_empty()
                        || [s.title, s.group, s.id, s.watch, s.description]
                            .iter()
                            .any(|s| s.to_lowercase().replace(' ', "").contains(&q)))
            })
            .collect::<Vec<_>>();
        note(
            ui,
            &format!(
                "{}개 시험   /   원하는 시험을 누르세요. 처음 설정한 속도와 시간은 자동으로 바뀌지 않습니다.",
                matches.len()
            ),
        );
        let mut next = None;
        let h = (ctx.screen_rect().height() - 255.).clamp(286., 520.);
        let inner = ui.allocate_space(vec2(w, h)).1;
        let mut scroll = ui.new_child(UiBuilder::new().id_salt("scenario-list").max_rect(inner));
        scroll.set_clip_rect(inner);
        if matches.is_empty() {
            label(
                ui.painter(),
                inner.center(),
                Align2::CENTER_CENTER,
                "검색 결과가 없습니다. 분류나 검색어를 바꿔보세요.",
                font(15.),
                SOFT,
            );
        } else {
            ScrollArea::vertical()
                .id_salt(("test-scroll", self.studio.group, &q))
                .auto_shrink([false; 2])
                .show(&mut scroll, |ui| {
                    for pair in matches.chunks(2) {
                        let r = ui.allocate_space(vec2(w - 15., 113.)).1;
                        let rw = (r.width() - 10.) / 2.;
                        for (col, &(i, test)) in pair.iter().enumerate() {
                            let card = rect(r.left() + col as f32 * (rw + 10.), r.top(), rw, 112.);
                            let chosen = self.selected_preset == Some(i);
                            let hit =
                                card_button(ui, ("test-id", test.id), card, test.title, chosen);
                            let p = ui.painter_at(card.shrink(1.));
                            let xy = card.left_top() + vec2(14., 20.);
                            label(
                                &p,
                                xy,
                                Align2::LEFT_CENTER,
                                test.title,
                                bold(15.),
                                if chosen { MINT } else { WHITE },
                            );
                            label(
                                &p,
                                card.right_top() + vec2(-14., 20.),
                                Align2::RIGHT_CENTER,
                                test.group,
                                bold(12.5),
                                MINT,
                            );
                            let summary =
                                p.layout(test.description.into(), font(13.), SOFT, rw - 28.);
                            p.galley(xy + vec2(0., 16.), summary, SOFT);
                            label(
                                &p,
                                card.left_bottom() + vec2(14., -17.),
                                Align2::LEFT_CENTER,
                                format!(
                                    "권장   {:.0} km/h   /   {:.1}초",
                                    test.speed_kmh,
                                    test.duration_us as f64 / 1e6
                                ),
                                font(12.5),
                                DIM,
                            );
                            if chosen {
                                label(
                                    &p,
                                    card.right_bottom() + vec2(-14., -17.),
                                    Align2::RIGHT_CENTER,
                                    "선택됨",
                                    bold(12.),
                                    MINT,
                                );
                            }
                            if hit
                                .on_hover_text(format!("{}\n{}", test.watch, test.id))
                                .clicked()
                            {
                                next = Some(i);
                            }
                        }
                    }
                });
        }
        if let Some(i) = next {
            self.select_scenario(ctx, i);
        }
    }

    fn solvers(&mut self, ui: &mut Ui, ctx: &Context) {
        message(ui, "같은 차량과 노면을 서로 다른 계산법으로 풉니다.");
        let steps = vms_vehicle::rk4_substeps(self.draft.step_us.max(1));
        let descriptions = [
            (
                "ros2w",
                "빠른 계산",
                "평소 시험과 여러 조건을 한꺼번에 비교할 때",
                "ROS2-W",
                "한 단계에 힘을 두 번 계산합니다. 타이어 접촉이 급변하면 더 작게 나눕니다.".into(),
            ),
            (
                "rk4",
                "정밀 비교",
                "시간이 더 걸려도 계산 차이를 확인하고 싶을 때",
                "RK4",
                format!(
                    "현재 간격을 {steps}개로 나눠 각각 힘을 네 번 계산합니다. 한 번에 한 조건만 계산합니다."
                ),
            ),
        ];
        for (method, name, when, alg, how) in descriptions {
            let r = ui.allocate_space(vec2(ui.available_width(), 107.)).1;
            let hit = card_button(ui, method, r, name, self.draft.method == method);
            let p = ui.painter_at(r);
            let start = r.left_top() + vec2(14., 19.);
            label(&p, start, Align2::LEFT_CENTER, name, bold(16.), MINT);
            label(
                &p,
                r.right_top() + vec2(-15., 19.),
                Align2::RIGHT_CENTER,
                alg,
                mono(13.),
                SOFT,
            );
            label(
                &p,
                start + vec2(0., 25.),
                Align2::LEFT_CENTER,
                when,
                bold(14.),
                WHITE,
            );
            let g = p.layout(how, font(13.), SOFT, r.width() - 30.);
            p.galley(start + vec2(0., 42.), g, SOFT);
            if hit.clicked() {
                self.draft.method = method.into();
                self.studio.panel = None;
                self.edited();
            }
        }
        note(
            ui,
            "두 계산이 비슷해도 실제 차량의 측정값과 일치한다는 뜻은 아닙니다.",
        );
        if action(
            ui,
            "solver-check",
            "두 방법으로 계산해 차이 보기",
            !self.busy() && self.calculated(),
        ) {
            self.studio.panel = None;
            self.compare_solver(ctx);
        }
    }
    fn reset_menu(&mut self, ui: &mut Ui, ctx: &Context) {
        message(
            ui,
            "선택한 항목만 되돌립니다. 저장한 파일과 이전 실행은 바뀌지 않습니다.",
        );
        let mut apply = false;
        if self.selected_preset.is_some() {
            if action(
                ui,
                "reset-inputs",
                "현재 시험의 노면과 운전 입력만 복원",
                true,
            ) {
                self.draft.input.controls = self.initial.input.controls;
                self.draft.input.road = self.initial.input.road;
                self.draft.terrain = self.initial.terrain.clone();
                apply = true;
            }
            if action(
                ui,
                "reset-clock",
                "시험 시간과 진입 속도를 권장값으로 변경",
                true,
            ) {
                self.recommend();
                apply = true;
            }
            if action(
                ui,
                "reset-solver",
                "계산 설정만 복원   빠른 계산 / 1 ms",
                true,
            ) {
                self.draft.method = "ros2w".into();
                self.draft.step_us = 1000;
                apply = true;
            }
        } else if action(ui, "reset-file", "처음 열었던 시험 조건으로 복원", true) {
            self.draft = self.initial.clone();
            self.return_recordings();
            self.setup = self.rig.original.clone();
            self.rig
                .reset_for_input(!self.run.matches_setup(&self.setup));
            apply = true;
        }
        if let Some(d) = self.draft.params.design
            && action(
                ui,
                "reset-car",
                "현재 차종의 기본 제원과 구성으로 복원",
                true,
            )
        {
            self.choose_design(Design::standard(d.kind), false);
            apply = true;
        }
        if action(
            ui,
            "reset-batch",
            "여러 조건 비교 범위와 계산 장치만 복원",
            true,
        ) {
            self.config = SweepConfig::default();
            self.studio.panel = None;
        }
        if action(
            ui,
            "reset-everything",
            "모든 시험 설정과 직접 편집한 값 초기화",
            true,
        ) {
            self.studio.reset_edits();
            self.return_recordings();
            self.setup = Default::default();
            self.rig.original = self.setup.clone();
            self.rig
                .reset_for_input(!self.run.matches_setup(&self.setup));
            self.rig.details = [false; 3];
            self.selected_preset = None;
            self.studio.panel = None;
            self.draft = studio::base();
            self.config = SweepConfig::default();
            self.section = Section::Experiment;
            self.tab = Tab::Signals;
            self.select_scenario(ctx, 0);
            return;
        }
        if apply {
            self.studio.panel = None;
            self.rebuild();
            self.edited();
        }
    }
}

pub(super) fn card_button(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    card: Rect,
    title: &str,
    selected: bool,
) -> Response {
    let hit = click(ui, id, card);
    hit.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    let active = hit.hovered() || hit.has_focus();
    ui.painter().rect_filled(
        card,
        7.,
        if selected {
            ACTIVE
        } else if active {
            rgb(38, 52, 67)
        } else {
            RAISED
        },
    );
    outline(
        ui.painter(),
        card,
        if active || selected { MINT } else { BORDER },
    );
    hit
}
