use crate::{
    app::{PRESETS, Section, Tab, Workbench, backend_name, preset},
    theme::*,
    work::{Request, SweepConfig},
};
use eframe::egui::*;
use vms_compute::{Backend, Budget};
use vms_runner::full::Case;
use vms_vehicle::Track;

fn heading(p: &Painter, y: f32, text: &str) {
    label(p, pos2(19., y), Align2::LEFT_CENTER, text, bold(13.), DIM);
}
fn side_item(
    ui: &mut Ui,
    r: Rect,
    id: impl std::hash::Hash,
    ico: Icon,
    name: &str,
    selected: bool,
    suffix: &str,
) -> Response {
    let response = click(ui, id, r);
    let p = ui.painter_at(r);
    if selected {
        p.rect_filled(r, 5., ACTIVE);
        p.rect_filled(rect(r.left(), r.top() + 3., 2.7, r.height() - 6.), 2., MINT);
    } else if response.hovered() {
        p.rect_filled(r, 5., RAISED);
    }
    let color = if selected {
        MINT
    } else if response.hovered() {
        WHITE
    } else {
        SOFT
    };
    icon(&p, r.left_center() + vec2(19., 0.), 16., color, ico);
    label(
        &p,
        r.left_center() + vec2(36., 0.),
        Align2::LEFT_CENTER,
        name,
        if selected { bold(13.5) } else { font(13.5) },
        color,
    );
    if !suffix.is_empty() {
        label(
            &p,
            r.right_center() - vec2(9., 0.),
            Align2::RIGHT_CENTER,
            suffix,
            mono(11.5),
            if selected { MINT } else { DIM },
        );
    }
    response
}

impl Workbench {
    pub fn header(&mut self, ui: &mut Ui, r: Rect) {
        let mid = r.center().y;
        let p = ui.painter().clone();
        let logo = |ps: &[(f32, f32)]| {
            p.add(Shape::convex_polygon(
                ps.iter().map(|(x, y)| pos2(18. + x, mid + y)).collect(),
                MINT,
                Stroke::NONE,
            ))
        };
        logo(&[(0., -10.), (8., -10.), (17., 5.), (13., 12.)]);
        logo(&[(12., -10.), (26., -10.), (19., 1.)]);
        let compact = r.width() < 1230.;
        let w = if compact { 106. } else { 249. };
        label(
            &p,
            pos2(55., mid - 1.),
            Align2::LEFT_CENTER,
            if compact {
                "VMS"
            } else {
                "Vehicle Motion Simulator"
            },
            bold(16.),
            WHITE,
        );
        line(&p, pos2(w, 13.), pos2(w, r.bottom() - 13.), BORDER);
        let ctx = ui.ctx().clone();
        let io_x = w + 11.;
        if icon_button(
            ui,
            "open",
            rect(io_x, mid - 16., 33., 32.),
            Icon::Folder,
            "시험 파일 열기  Ctrl+O",
            false,
        )
        .clicked()
        {
            self.open(&ctx);
        }
        if icon_button(
            ui,
            "save",
            rect(io_x + 37., mid - 16., 33., 32.),
            Icon::Save,
            "새 이름으로 JSON 저장  Ctrl+S",
            false,
        )
        .clicked()
        {
            self.save();
        }
        if icon_button(
            ui,
            "help",
            rect(io_x + 74., mid - 16., 33., 32.),
            Icon::File,
            "사용 안내",
            self.show_help,
        )
        .clicked()
        {
            self.show_help = !self.show_help;
        }
        line(
            &p,
            pos2(io_x + 119., 14.),
            pos2(io_x + 119., r.bottom() - 14.),
            BORDER,
        );
        let model_x = io_x + 138.;
        label(
            &p,
            pos2(model_x, mid),
            Align2::LEFT_CENTER,
            "전차량 14 DOF",
            bold(14.),
            WHITE,
        );
        icon(&p, pos2(model_x + 114., mid), 13., DIM, Icon::Arrow);
        let last = r.right() - 18.;
        let is_batch = self.section == Section::Batch;
        let blocked = is_batch && self.draft.params.suspension.is_some();
        let label_run = if self.busy() {
            "계산 중"
        } else if is_batch {
            "배치 실행"
        } else {
            "시험 실행"
        };
        let run_box = rect(last - 131., mid - 18., 131., 36.);
        let clr = if self.busy() || blocked { DIM } else { INK };
        if button(
            ui,
            "execute",
            run_box,
            &format!("     {label_run}"),
            true,
            !self.busy() && !blocked,
        )
        .clicked()
        {
            self.start(
                &ctx,
                if is_batch {
                    Request::Sweep(self.config.clone())
                } else {
                    Request::Persist
                },
            );
        }
        icon(
            &p,
            run_box.left_center() + vec2(25., 0.),
            15.,
            clr,
            if is_batch { Icon::Grid } else { Icon::Play },
        );
        let cli = rect(run_box.left() - 146., mid - 18., 134., 36.);
        if button(ui, "cli-copy", cli, "     CLI 명령 복사", false, !blocked)
            .on_hover_text("PowerShell에 붙여 넣으면 같은 입력으로 실행합니다.")
            .clicked()
        {
            self.copy_cli(&ctx);
        }
        icon(
            &p,
            cli.left_center() + vec2(18., 0.),
            16.,
            SOFT,
            Icon::Terminal,
        );
        let ok = self.draft.validate().is_ok();
        let chk = rect(cli.left() - 106., mid - 17., 96., 34.);
        let color = if ok { MINT } else { BAD };
        icon(
            &p,
            chk.left_center() + vec2(13., 0.),
            15.,
            color,
            if ok { Icon::Check } else { Icon::Close },
        );
        label(
            &p,
            chk.left_center() + vec2(27., 0.),
            Align2::LEFT_CENTER,
            if ok { "입력 정상" } else { "입력 확인" },
            font(13.),
            color,
        );
        let clip = ui.painter_at(rect(
            model_x + 125.,
            0.,
            chk.left() - model_x - 134.,
            r.height(),
        ));
        label(
            &clip,
            pos2(model_x + 131., mid),
            Align2::LEFT_CENTER,
            &self.draft.case_id,
            mono(13.5),
            SOFT,
        );
    }
    pub fn sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let w = r.width();
        let row_h = (r.height() * 0.0475).clamp(29., 40.);
        let y0 = r.top();
        icon(&p, pos2(25., y0 + 25.), 18., WHITE, Icon::Grid);
        label(
            &p,
            pos2(44., y0 + 25.),
            Align2::LEFT_CENTER,
            "프로젝트",
            bold(15.),
            WHITE,
        );
        line(&p, pos2(0., y0 + 49.), pos2(w, y0 + 49.), BORDER);
        let mut y = y0 + 69.;
        heading(&p, y, "시험 시나리오");
        y += 17.;
        for (i, title) in PRESETS.iter().enumerate() {
            let area = rect(10., y, w - 20., row_h - 2.);
            let ico = if i < 3 {
                Icon::Road
            } else if i == 3 {
                Icon::Chart
            } else {
                Icon::Car
            };
            if side_item(
                ui,
                area,
                ("scenario", i),
                ico,
                title,
                self.selected_preset == Some(i),
                &format!("{:02}", i + 1),
            )
            .clicked()
            {
                self.set_draft(&ctx, preset(i), Some(i));
            }
            y += row_h;
        }
        y += 10.;
        line(&p, pos2(15., y), pos2(w - 15., y), BORDER);
        y += 21.;
        heading(&p, y, "설정");
        y += 17.;
        for (i, (page, ico, name)) in [
            (Section::Experiment, Icon::Sliders, "노면과 시험 조건"),
            (Section::Vehicle, Icon::Car, "차량과 현가장치"),
            (Section::Controls, Icon::Chart, "조향과 구동계"),
            (Section::Batch, Icon::Grid, "배치 시험"),
        ]
        .into_iter()
        .enumerate()
        {
            let suffix = if page == Section::Batch && w > 192. {
                "GPU"
            } else {
                ""
            };
            if side_item(
                ui,
                rect(10., y, w - 20., row_h - 2.),
                ("section", i),
                ico,
                name,
                self.section == page,
                suffix,
            )
            .clicked()
            {
                self.section = page;
                if page == Section::Batch {
                    self.tab = Tab::Batch;
                } else if self.tab == Tab::Batch {
                    self.tab = Tab::Signals;
                }
            }
            y += row_h;
        }
        let res_h = if r.height() < 690. { 92. } else { 122. };
        let res = rect(13., r.bottom() - res_h - 14., w - 26., res_h);
        y += 12.;
        let region = rect(0., y, w, res.top() - y - 8.);
        if region.height() >= 42. {
            line(&p, pos2(15., y), pos2(w - 15., y), BORDER);
            heading(&p, y + 21., "최근 실행");
            if icon_button(
                ui,
                "history",
                rect(w - 41., y + 8., 26., 26.),
                Icon::Reset,
                "기록 새로 고침",
                false,
            )
            .clicked()
            {
                self.history = crate::work::recent(&self.root);
            }
            if self.history.is_empty() && region.height() > 61. {
                label(
                    &p,
                    pos2(19., y + 51.),
                    Align2::LEFT_CENTER,
                    "저장된 기록 없음",
                    font(12.5),
                    DIM,
                );
            }
            if region.height() > 64. && !self.history.is_empty() {
                let content = rect(10., y + 40., w - 20., region.height() - 40.);
                let mut child = ui.new_child(UiBuilder::new().id_salt("recent").max_rect(content));
                child.set_clip_rect(content);
                let current = self.run.run_id.as_deref();
                let mut load = None;
                ScrollArea::vertical()
                    .id_salt("recent-scroll")
                    .auto_shrink([false; 2])
                    .show(&mut child, |ui| {
                        for (i, (id, case)) in self.history.iter().enumerate() {
                            let (row, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), row_h - 4.),
                                Sense::hover(),
                            );
                            let short = case
                                .chars()
                                .take(if w < 207. { 12 } else { 17 })
                                .collect::<String>();
                            if side_item(
                                ui,
                                row,
                                ("history", i),
                                Icon::History,
                                &short,
                                current == Some(id.as_str()),
                                "",
                            )
                            .on_hover_text(format!("{case}\n{id}"))
                            .clicked()
                            {
                                load = Some(id.clone());
                            }
                        }
                    });
                if let Some(id) = load
                    && !self.busy()
                {
                    self.selected_preset = None;
                    self.tab = Tab::Signals;
                    self.start(&ctx, Request::Load(id));
                }
            }
        }
        p.rect_filled(res, 6., BG);
        outline(&p, res, BORDER);
        icon(&p, res.left_top() + vec2(20., 22.), 16., MINT, Icon::Cpu);
        label(
            &p,
            res.left_top() + vec2(37., 22.),
            Align2::LEFT_CENTER,
            "연산 자원",
            bold(13.5),
            WHITE,
        );
        let proc = if self.job.as_ref().is_some_and(|j| j.batch) {
            "실행 중"
        } else {
            backend_name(self.config.options.backend)
        };
        for (i, (a, b)) in [("단일 시험", "CPU  f64"), ("배치 시험", proc)]
            .into_iter()
            .enumerate()
        {
            let y = res.top() + 48. + i as f32 * 24.;
            label(
                &p,
                pos2(res.left() + 14., y),
                Align2::LEFT_CENTER,
                a,
                font(12.5),
                SOFT,
            );
            label(
                &p,
                pos2(res.right() - 13., y),
                Align2::RIGHT_CENTER,
                b,
                bold(12.5),
                if i == 0 { MINT } else { BLUE },
            );
        }
        if res_h > 95. {
            let gpu = self
                .adapter
                .replace("NVIDIA GeForce ", "")
                .replace("AMD Radeon ", "");
            let gpu = gpu.chars().take(23).collect::<String>();
            label(
                &ui.painter_at(res),
                res.left_bottom() + vec2(13., -19.),
                Align2::LEFT_CENTER,
                format!("3D   {gpu}"),
                font(12.),
                DIM,
            );
        }
    }

    pub fn inspector(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let old = self.draft.clone();
        let title = match self.section {
            Section::Experiment => "시험 조건",
            Section::Vehicle => "차량 제원",
            Section::Controls => "조향과 구동계",
            Section::Batch => "배치 설정",
        };
        let pos = r.left_top();
        icon(&p, pos + vec2(22., 25.), 17., SOFT, Icon::Sliders);
        label(
            &p,
            pos + vec2(41., 25.),
            Align2::LEFT_CENTER,
            title,
            bold(15.),
            WHITE,
        );
        if icon_button(
            ui,
            "restore",
            rect(r.right() - 44., pos.y + 10., 30., 30.),
            Icon::Reset,
            "현재 시나리오의 기본값으로 복원",
            false,
        )
        .clicked()
            && !self.busy()
        {
            if self.section == Section::Batch {
                self.config = SweepConfig::default();
            } else {
                self.draft = self.initial.clone();
            }
        }
        line(&p, pos + vec2(0., 49.), pos + vec2(r.width(), 49.), BORDER);
        let content = rect(
            r.left() + 15.,
            r.top() + 61.,
            r.width() - 25.,
            r.height() - 70.,
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt("settings")
                .max_rect(content)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(content);
        let muted = self.busy();
        if muted {
            child.disable();
        }
        let mut submit = false;
        ScrollArea::vertical()
            .id_salt(("inspector", self.section as u8))
            .auto_shrink([false; 2])
            .show(&mut child, |ui| {
                ui.set_width((content.width() - 9.).max(170.));
                match self.section {
                    Section::Experiment => experiment(ui, &mut self.draft),
                    Section::Vehicle => vehicle(ui, &mut self.draft),
                    Section::Controls => controls(ui, &mut self.draft),
                    Section::Batch => submit = search(ui, &mut self.config, &self.draft),
                }
                ui.add_space(14.);
            });
        if self.draft != old {
            self.edited();
        }
        if submit && !muted {
            self.start(&ctx, Request::Sweep(self.config.clone()));
        }
    }
}

fn group(ui: &mut Ui, title: &str) {
    ui.add_space(3.);
    ui.label(RichText::new(title).font(bold(14.)).color(MINT));
    let rect = ui.allocate_space(vec2(ui.available_width(), 1.)).1;
    line(
        ui.painter(),
        rect.left_center(),
        rect.right_center(),
        BORDER,
    );
    ui.add_space(1.);
}
fn note(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(font(12.)).color(DIM));
}
fn pair(ui: &mut Ui, key: &str, value: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    label(
        ui.painter(),
        r.left_center(),
        Align2::LEFT_CENTER,
        key,
        font(13.),
        SOFT,
    );
    label(
        ui.painter(),
        r.right_center(),
        Align2::RIGHT_CENTER,
        value,
        bold(13.),
        WHITE,
    );
}
fn field<T: emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    speed: f64,
    unit: &str,
    dec: usize,
) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    let p = ui.painter().clone();
    label(
        &p,
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        font(13.),
        SOFT,
    );
    let suffix = if unit.is_empty() {
        0.
    } else if unit.len() > 5 {
        48.
    } else {
        40.
    };
    let input = rect(r.right() - suffix - 79., r.top(), 79., r.height());
    let response = ui.put(
        input,
        DragValue::new(value).speed(speed).fixed_decimals(dec),
    );
    label(
        &p,
        r.right_center(),
        Align2::RIGHT_CENTER,
        unit,
        font(12.),
        DIM,
    );
    response
}
fn choice<T: Copy + PartialEq>(ui: &mut Ui, id: &str, values: &[(T, &str)], current: &mut T) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::hover());
    let w = r.width() / values.len() as f32;
    for (i, (v, s)) in values.iter().enumerate() {
        let a = rect(r.left() + i as f32 * w, r.top(), w - 3., r.height());
        let selected = *current == *v;
        let response = click(ui, (id, i), a);
        ui.painter().rect_filled(
            a,
            4.,
            if selected {
                ACTIVE
            } else if response.hovered() {
                BORDER
            } else {
                RAISED
            },
        );
        if selected {
            outline(ui.painter(), a, rgb(44, 119, 114));
        }
        label(
            ui.painter(),
            a.center(),
            Align2::CENTER_CENTER,
            s,
            bold(12.5),
            if selected { MINT } else { SOFT },
        );
        if response.clicked() {
            *current = *v;
        }
    }
}
fn experiment(ui: &mut Ui, c: &mut Case) {
    group(ui, "차량");
    pair(ui, "기본 모델", "세단  /  14 DOF");
    pair(
        ui,
        "축거",
        &format!("{:.2}  m", c.params.a_m + c.params.b_m),
    );
    field(ui, "진입 속도", &mut c.input.speed_kmh, 0.5, "km/h", 1);
    if c.params.suspension.is_some() {
        pair(ui, "현가장치", "축별 비선형 / JSON");
    } else {
        field(
            ui,
            "감쇠계수",
            &mut c.params.damper_n_s_per_m,
            25.,
            "N s/m",
            0,
        );
    }
    ui.add_space(7.);
    group(ui, "노면");
    if let Some(profile) = c.profile() {
        pair(ui, "좌우 프로파일", &format!("{:.3} m", profile.length_m()));
        pair(ui, "표본 간격", &format!("{:.4} m", profile.spacing_m()));
        note(ui, "노면과 시드는 JSON 파일에서 수정하세요.");
    } else {
        bump(ui, c);
    }
    solver(ui, c);
}
fn bump(ui: &mut Ui, c: &mut Case) {
    choice(
        ui,
        "road-track",
        &[
            (Track::Both, "양쪽"),
            (Track::Left, "왼쪽"),
            (Track::Right, "오른쪽"),
        ],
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
fn solver(ui: &mut Ui, c: &mut Case) {
    ui.add_space(4.);
    group(ui, "계산 조건");
    let mut method = if c.method == "rk4" { 1 } else { 0 };
    choice(ui, "method", &[(0, "ROS2-W"), (1, "RK4 기준")], &mut method);
    c.method = if method == 1 { "rk4" } else { "ros2w" }.into();
    field(ui, "계산 간격", &mut c.step_us, 50., "µs", 0);
    let mut duration = c.duration_us as f64 / 1e6;
    if field(ui, "시험 시간", &mut duration, 0.05, "s", 3).changed() {
        c.duration_us = (duration * 1e6).round() as u32;
    }
    if c.profile().is_some() {
        pair(ui, "시드", &c.seed.to_string());
    } else {
        field(ui, "시드", &mut c.seed, 1., "", 0);
    }
    ui.add_space(3.);
    note(ui, "값을 드래그하거나 클릭해 직접 입력하세요.");
    if let Err(e) = c.validate() {
        ui.label(RichText::new(e.to_string()).color(BAD).size(12.));
    }
}
fn vehicle(ui: &mut Ui, c: &mut Case) {
    let p = &mut c.params;
    group(ui, "차체와 바퀴");
    field(ui, "현가 질량", &mut p.sprung_mass_kg, 5., "kg", 1);
    field(ui, "비현가 질량", &mut p.unsprung_mass_kg, 0.25, "kg", 2);
    field(ui, "무게중심 높이", &mut p.cg_height_m, 0.005, "m", 3);
    field(ui, "앞축까지", &mut p.a_m, 0.01, "m", 3);
    field(ui, "뒤축까지", &mut p.b_m, 0.01, "m", 3);
    field(ui, "윤거", &mut p.track_m, 0.01, "m", 3);
    field(ui, "휠 반지름", &mut p.wheel_radius_m, 0.001, "m", 3);
    group(ui, "현가장치와 타이어");
    if p.suspension.is_some() {
        pair(ui, "현가장치", "축별 비선형 / JSON");
    } else {
        field(ui, "스프링 강성", &mut p.spring_n_per_m, 100., "N/m", 0);
        field(ui, "감쇠계수", &mut p.damper_n_s_per_m, 25., "N s/m", 0);
    }
    field(ui, "타이어 강성", &mut p.tire_n_per_m, 1000., "N/m", 0);
    field(ui, "마찰계수", &mut p.mu, 0.01, "", 3);
    if p.tire.is_none() {
        field(ui, "저속 기준", &mut p.slip_speed_mps, 0.02, "m/s", 2);
    }
    group(ui, "관성 모멘트");
    field(ui, "롤", &mut p.roll_inertia_kg_m2, 5., "kg m²", 1);
    field(ui, "피치", &mut p.pitch_inertia_kg_m2, 5., "kg m²", 1);
    field(ui, "요", &mut p.yaw_inertia_kg_m2, 5., "kg m²", 1);
    field(
        ui,
        "바퀴 회전",
        &mut p.wheel_spin_inertia_kg_m2,
        0.01,
        "kg m²",
        2,
    );
    if p.tire.is_some() {
        group(ui, "타이어 접지 모델");
        note(
            ui,
            "축별 타이어 특성과 저속 기준은 JSON 파일에서 수정하세요.",
        );
    } else {
        group(ui, "하중당 타이어 강성");
        field(
            ui,
            "종방향",
            &mut p.longitudinal_stiffness_per_load,
            0.1,
            "",
            2,
        );
        field(
            ui,
            "앞축 횡방향",
            &mut p.front_cornering_stiffness_per_load,
            0.1,
            "",
            2,
        );
        field(
            ui,
            "뒤축 횡방향",
            &mut p.rear_cornering_stiffness_per_load,
            0.1,
            "",
            2,
        );
    }
    note(ui, "비현가 질량과 현가장치 제원은 바퀴 한 개 기준입니다.");
}
fn controls(ui: &mut Ui, c: &mut Case) {
    group(ui, "초기 조건과 명령 시점");
    field(ui, "진입 속도", &mut c.input.speed_kmh, 0.5, "km/h", 1);
    let a = &mut c.input.controls;
    field(ui, "명령 시작", &mut a.start_s, 0.01, "s", 3);
    field(ui, "상승 시간", &mut a.ramp_s, 0.01, "s", 3);
    ui.add_space(8.);
    group(ui, "4륜 조향");
    field(ui, "전륜 조향각", &mut a.front_steer_deg, 0.05, "°", 2);
    field(ui, "후륜 조향각", &mut a.rear_steer_deg, 0.05, "°", 2);
    note(ui, "실제 바퀴의 각도이며 양수이면 왼쪽으로 조향합니다.");
    ui.add_space(8.);
    group(ui, "구동과 제동");
    field(ui, "전륜 구동", &mut a.front_drive_nm, 5., "N m", 1);
    field(ui, "후륜 구동", &mut a.rear_drive_nm, 5., "N m", 1);
    field(ui, "전체 제동", &mut a.brake_nm, 5., "N m", 1);
    note(
        ui,
        "바퀴 한 개에 가하는 토크입니다. 제동은 모든 바퀴에 적용합니다.",
    );
    ui.add_space(14.);
    group(ui, "명령 크기");
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., BG);
    let duration = c.duration_us as f64 / 1e6;
    let line = (0..=120)
        .map(|j| {
            let x = j as f64 / 120.;
            let v = ((duration * x - a.start_s) / a.ramp_s.max(1e-6)).clamp(0., 1.);
            pos2(
                r.left() + 10. + (r.width() - 20.) * x as f32,
                r.bottom() - 12. - (v * v * (3. - 2. * v)) as f32 * 54.,
            )
        })
        .collect();
    p.add(Shape::line(line, Stroke::new(2_f32, BLUE)));
    pair(ui, "명령 도달", &format!("{:.3} s", a.start_s + a.ramp_s));
}
fn search(ui: &mut Ui, s: &mut SweepConfig, c: &Case) -> bool {
    if c.params.suspension.is_some() {
        group(ui, "속도와 감쇠계수");
        note(ui, crate::work::NO_LINEAR_SWEEP);
        note(ui, "단일 시험은 시험 조건에서 실행하세요.");
        return false;
    }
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
                "작은 배치는 CPU로 계산합니다. 대규모 시험은 두 장치의 예비 측정 결과로 선택합니다."
            }
            Backend::Gpu => "GPU f32로 병렬 계산하고 후보를 CPU f64로 다시 확인합니다.",
            Backend::Cpu => "CPU f64로 각 조건을 여러 스레드에서 계산합니다.",
        },
    );
    ui.add_space(7.);
    group(ui, "작업 우선순위");
    choice(
        ui,
        "budget",
        &[
            (Budget::Background, "절약"),
            (Budget::Balanced, "균형"),
            (Budget::Throughput, "처리량"),
        ],
        &mut s.options.budget,
    );
    ui.add_space(7.);
    group(ui, "진입 속도");
    field(ui, "최솟값", &mut s.speed[0], 0.5, "km/h", 1);
    field(ui, "최댓값", &mut s.speed[1], 0.5, "km/h", 1);
    field(ui, "조건 수", &mut s.samples[0], 1., "개", 0);
    group(ui, "감쇠계수");
    field(ui, "최솟값", &mut s.damping[0], 10., "N s/m", 0);
    field(ui, "최댓값", &mut s.damping[1], 10., "N s/m", 0);
    field(ui, "조건 수", &mut s.samples[1], 1., "개", 0);
    ui.add_space(5.);
    let count = u64::from(s.samples[0]) * u64::from(s.samples[1]);
    pair(ui, "전체 조합", &format!("{count}개"));
    let ok = c.method == "ros2w"
        && s.samples.iter().all(|&v| v >= 2)
        && count <= 65_536
        && s.speed[0] <= s.speed[1]
        && s.damping[0] <= s.damping[1];
    if !ok {
        ui.label(
            RichText::new(
                "ROS2-W를 사용하고 각 축의 조건 수를 2개 이상, 전체를 65,536개 이하로 지정하세요.",
            )
            .color(BAD)
            .size(12.5),
        );
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    let submit = button(ui, "start-sweep", r, "배치 시험 실행", true, ok).clicked();
    note(
        ui,
        "각 조건의 차체 수직가속도 절댓값 중 최댓값이 작은 순서로 표시합니다.",
    );
    submit
}
