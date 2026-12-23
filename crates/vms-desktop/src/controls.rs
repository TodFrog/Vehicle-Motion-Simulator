use crate::{
    app::{Section, Tab, Workbench, backend_name},
    studio::{self, Panel},
    theme::*,
    vehicle_art,
    work::{Request, SweepConfig},
};
use eframe::egui::*;
use vms_compute::{Backend, Budget};
use vms_runner::full::Case;
use vms_runner::full::scenarios::ALL;
use vms_vehicle::{
    Track, VehicleKind,
    catalog::{Design, Driven, Linkage, Power, Ride},
};
mod commands;
mod equipment;
mod pickers;
mod simple;
mod tire;
use simple::*;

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
    response.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, name)
    });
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
        let model_x = io_x + 134.;
        let garage = rect(model_x, mid - 17., 121., 34.);
        if button(
            ui,
            "global-garage",
            garage,
            "    내 차량 보관함",
            false,
            !self.busy(),
        )
        .on_hover_text("차종별로 24대까지 저장하고 불러옵니다.  Ctrl+G")
        .clicked()
        {
            self.open_garage();
        }
        icon(
            &p,
            garage.left_center() + vec2(16., 0.),
            16.,
            MINT,
            Icon::Car,
        );
        let last = r.right() - 18.;
        let is_batch = self.section == Section::Batch;
        let blocked = (is_batch && (self.draft.method != "ros2w" || self.setup.active()))
            || self.studio.named_error.is_some();
        let label_run = if !self.can_request_run() {
            "계산 중"
        } else if is_batch {
            "배치 실행"
        } else {
            "시험 실행"
        };
        let run_box = rect(last - 131., mid - 18., 131., 36.);
        let clr = if !self.can_request_run() || blocked {
            DIM
        } else {
            INK
        };
        if button(
            ui,
            "execute",
            run_box,
            &format!("     {label_run}"),
            true,
            self.can_request_run() && !blocked,
        )
        .on_hover_text(if is_batch {
            "여러 조건을 계산하고 비교합니다.  F5"
        } else {
            "현재 조건으로 처음부터 새로 계산하고 결과를 기록합니다.  F5"
        })
        .clicked()
        {
            self.request_run(&ctx, self.section);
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
        let ok = self.studio.named_error.is_none() && self.rig.problem.is_none();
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
            self.active_scenario()
                .or_else(|| vms_runner::full::scenarios::find(&self.draft.case_id))
                .map_or(self.draft.case_id.as_str(), |t| t.title),
            bold(14.),
            SOFT,
        );
    }
    pub fn sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let w = r.width();
        let row_h = (r.height() * 0.0475).clamp(29., 40.);
        let y0 = r.top();
        let all = rect(11., y0 + 11., w - 22., 36.);
        if button(
            ui,
            "browse-scenarios",
            all,
            &format!("     전체 시나리오  {}", ALL.len()),
            false,
            !self.busy(),
        )
        .on_hover_text("시험을 검색하고 조건별로 살펴봅니다")
        .clicked()
        {
            self.studio.panel = Some(Panel::Scenarios);
        }
        icon(&p, all.left_center() + vec2(19., 0.), 16., MINT, Icon::Grid);
        let mut y = y0 + 69.;
        heading(&p, y, "빠른 선택");
        y += 17.;
        let find = |id| ALL.iter().position(|s| s.id == id).unwrap_or(0);
        let mut quick = [0, 1, find("lane-double"), 3, 4];
        if let Some(i) = self.studio.last_custom
            && !quick.contains(&i)
            && self.selected_preset != Some(1)
        {
            quick[1] = i;
        }
        if let Some(i) = self.selected_preset
            && !quick.contains(&i)
        {
            quick[1] = i;
        }
        for i in quick {
            let test = &ALL[i];
            let area = rect(10., y, w - 20., row_h - 2.);
            let ico = match test.group {
                "승차감" => Icon::Road,
                "가감속" => Icon::Car,
                _ => Icon::Chart,
            };
            let chosen = self.selected_preset == Some(i);
            if side_item(ui, area, ("scenario", i), ico, test.title, chosen, "")
                .on_hover_text(format!("{}\n{}", test.description, test.watch))
                .clicked()
                && !self.busy()
            {
                self.select_scenario(&ctx, i);
            }
            y += row_h;
        }
        y += 10.;
        line(&p, pos2(15., y), pos2(w - 15., y), BORDER);
        y += 21.;
        heading(&p, y, "설정");
        y += 17.;
        for (i, (page, ico, name)) in [
            (Section::Experiment, Icon::Sliders, "시험 조건"),
            (Section::Vehicle, Icon::Car, "차량과 현가장치"),
            (Section::Controls, Icon::Chart, "조향과 가감속"),
            (Section::Batch, Icon::Grid, "여러 조건 비교"),
            (Section::World, Icon::Road, "주행 환경과 센서"),
            (Section::Map, Icon::Road, "지도와 장애물"),
            (Section::Computer, Icon::Cpu, "차량 컴퓨터"),
            (Section::Wheel, Icon::Sliders, "핸들과 페달"),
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
                } else if matches!(
                    page,
                    Section::World | Section::Map | Section::Computer | Section::Wheel
                ) {
                    self.tab = Tab::Lab;
                } else if self.tab == Tab::Batch {
                    self.tab = Tab::Signals;
                }
            }
            y += row_h;
        }
        // Always leave the last settings row clickable at 1060 x 680.
        let available = r.bottom() - y - 21.;
        // Leave space for at least one saved run before the resource summary.
        let available = available
            - if self.history.is_empty() {
                0.
            } else {
                60. + row_h
            };
        let res_h = if available >= 122. {
            122.
        } else if available >= 92. {
            92.
        } else {
            0.
        };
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
            if region.height() >= 60. && !self.history.is_empty() {
                let content = rect(10., y + 35., w - 20., region.height() - 35.);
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
                            let (prefix, id_text) = case
                                .strip_prefix("실험 ")
                                .map_or(("", case.as_str()), |id| ("실험 ", id));
                            let title = vms_runner::full::scenarios::find(id_text)
                                .map_or(id_text, |s| s.title);
                            let short = format!("{prefix}{title}")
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
                    self.remember_scenario();
                    self.tab = Tab::Signals;
                    self.start(&ctx, Request::Load(id));
                }
            }
        }
        if res_h == 0. {
            return;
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
        self.refresh_validation();
        let title = match self.section {
            Section::Experiment => "시험 조건",
            Section::Vehicle => "차량 제원",
            Section::Controls => "조향과 가감속",
            Section::Batch => "여러 조건 비교",
            Section::World => "주행 환경",
            Section::Map => "지도와 장애물",
            Section::Computer => "차량 컴퓨터",
            Section::Wheel => "핸들과 페달",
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
        let enabled = !self.busy();
        if self.section == Section::Map {
            if button(
                ui,
                "large-map",
                rect(r.right() - 129., pos.y + 10., 80., 29.),
                "지도 편집",
                false,
                enabled && !self.paused(),
            )
            .clicked()
            {
                self.map_editor.open_editor();
            }
        } else {
            let advanced = match self.section as usize {
                index @ 0..=3 => &mut self.studio.detail[index],
                index => &mut self.rig.details[index - 4],
            };
            if button(
                ui,
                "detail-top",
                rect(r.right() - 129., pos.y + 10., 80., 29.),
                if *advanced {
                    "간편 설정"
                } else {
                    "세부 설정"
                },
                false,
                enabled,
            )
            .clicked()
            {
                *advanced = !*advanced;
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        Id::new("focus-details"),
                        *advanced && (self.section as usize) < 4,
                    )
                });
            }
        }
        if icon_button(
            ui,
            "restore",
            rect(r.right() - 44., pos.y + 10., 30., 30.),
            Icon::Reset,
            "되돌릴 조건 선택",
            false,
        )
        .clicked()
            && !self.busy()
        {
            self.studio.panel = Some(Panel::Reset);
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
        // ScrollArea normally applies a scroll_to_rect request on the next
        // frame. Remember the actual, laid-out position even while collapsed,
        // so the header button can put the very first frame at the right row.
        let anchor = Id::new(("detail-anchor", self.section as u8));
        let focus = ctx.data(|d| d.get_temp::<bool>(Id::new("focus-details")));
        let mut area = ScrollArea::vertical()
            .id_salt(("inspector", self.section as u8))
            .animated(false)
            .auto_shrink([false; 2]);
        if let Some(request) = focus {
            let offset = if request {
                ctx.data(|d| d.get_temp::<f32>(anchor)).unwrap_or_default()
            } else {
                0.
            };
            area = area.vertical_scroll_offset(offset);
        }
        let drawn = area.show_viewport(&mut child, |ui, viewport| {
            ctx.data_mut(|d| d.insert_temp(Id::new("detail-origin"), (anchor, ui.cursor().min.y)));
            ui.set_width((content.width() - 9.).max(170.));
            if ui
                .ctx()
                .data(|d| d.get_temp::<bool>(Id::new("focus-details")))
                == Some(false)
            {
                ui.scroll_to_rect(
                    Rect::from_min_size(ui.cursor().min, Vec2::splat(1.)),
                    Some(Align::Min),
                );
                ui.ctx()
                    .data_mut(|d| d.remove::<bool>(Id::new("focus-details")));
            }
            if let Some((hint, raw)) = &self.rig.problem {
                ui.label(RichText::new(hint).font(font(13.)).color(BAD))
                    .on_hover_text(raw);
                steady(ui, "repair", |ui| self.repair(ui));
            }
            if let Some(problem) = &self.studio.named_error {
                ui.label(RichText::new(problem).color(BAD));
            }
            steady(ui, "inspector-fields", |ui| match self.section {
                Section::Experiment => self.experiment(ui),
                Section::Vehicle => self.vehicle_setup(ui),
                Section::Controls => self.commands(ui),
                Section::Batch => submit = self.search(ui),
                Section::World => self.environment_controls(ui),
                Section::Map => self.map_controls(ui),
                Section::Computer => self.computer_controls(ui),
                Section::Wheel => self.wheel_controls(ui),
            });
            ui.add_space(14.);
            ctx.data_mut(|d| d.remove::<(Id, f32)>(Id::new("detail-origin")));
            viewport.top()
        });
        // A newly visible validation warning or a short form can change the
        // maximum offset. Resolve it before presenting this click, never in a
        // continuous scroll or drag.
        if focus.is_some() && (drawn.state.offset.y - drawn.inner).abs() > 1. {
            ctx.request_discard("resolve changed inspector height");
        }
        #[cfg(test)]
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new("inspector-drawn"),
                (drawn.inner, drawn.state.offset.y),
            )
        });
        if !self.busy()
            && self
                .rig
                .checked
                .as_ref()
                .is_some_and(|old| self.draft != *old)
        {
            let old = self.rig.checked.take().expect("checked above");
            self.apply_edit(&old);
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
/// Keeps the turn of a number box that is scrolled out of view in the Tab
/// order without building it. `None` asks for the real one: it is being
/// edited or dragged, or must still take over the text it was given.
fn resting(ui: &Ui, r: Rect) -> Option<Response> {
    if ui.is_rect_visible(r) {
        return None;
    }
    let response = ui.interact(r, ui.next_auto_id(), Sense::click_and_drag());
    let in_use = response.has_focus()
        || response.lost_focus()
        || response.is_pointer_button_down_on()
        || response.dragged()
        || response.drag_stopped()
        || response.clicked();
    (!in_use).then_some(response)
}
/// Rows whose automatic ids do not depend on what is above them. A message or
/// button that appears after the first typed digit or dragged point would
/// otherwise take the focus or the drag away. `name` is unique in `ui`.
fn steady<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let builder = UiBuilder::new()
        .layer_id(ui.layer_id())
        .max_rect(ui.available_rect_before_wrap())
        .layout(*ui.layout())
        .style(ui.style().clone());
    let mut child = Ui::new(ui.ctx().clone(), ui.id().with(("steady", name)), builder);
    child.set_clip_rect(ui.clip_rect());
    if !ui.is_enabled() {
        child.disable();
    }
    let result = add(&mut child);
    ui.advance_cursor_after_rect(child.min_rect());
    result
}
/// Scrolls to a control that the Tab key moved to.
fn follow(response: &Response) {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
}
fn pair(ui: &mut Ui, key: &str, value: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    if !ui.is_rect_visible(r) {
        return;
    }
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
    let suffix = if unit.is_empty() {
        0.
    } else if unit.len() > 5 {
        48.
    } else {
        40.
    };
    let input = rect(r.right() - suffix - 79., r.top(), 79., r.height());
    // Detached: the row above already has the space.
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(input)
            .layout(Layout::centered_and_justified(Direction::TopDown)),
    );
    if let Some(response) = resting(&child, input) {
        return response;
    }
    let response = child.add(DragValue::new(value).speed(speed).fixed_decimals(dec));
    follow(&response);
    let p = ui.painter();
    label(
        p,
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        font(13.),
        SOFT,
    );
    label(
        p,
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
    let visible = ui.is_rect_visible(r);
    for (i, (v, s)) in values.iter().enumerate() {
        let a = rect(r.left() + i as f32 * w, r.top(), w - 3., r.height());
        let selected = *current == *v;
        let response = click(ui, (id, i), a);
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, *s)
        });
        if response.clicked() {
            *current = *v;
        }
        follow(&response);
        if !visible {
            continue;
        }
        ui.painter().rect_filled(
            a,
            4.,
            if selected {
                ACTIVE
            } else if response.hovered() || response.has_focus() {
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
    }
}
fn bump(ui: &mut Ui, c: &mut Case) {
    steady(ui, "bump", |ui| bump_rows(ui, c));
}
fn bump_rows(ui: &mut Ui, c: &mut Case) {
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
fn vehicle(ui: &mut Ui, c: &mut Case) {
    steady(ui, "vehicle", |ui| vehicle_rows(ui, c));
}
fn vehicle_rows(ui: &mut Ui, c: &mut Case) {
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
        note(ui, "바퀴 기준 수치입니다. 앞뒤 축을 따로 바꿀 수 있습니다.");
    } else {
        field(ui, "스프링 강성", &mut p.spring_n_per_m, 100., "N/m", 0);
        field(ui, "감쇠계수", &mut p.damper_n_s_per_m, 25., "N s/m", 0);
    }
    field(ui, "수직 강성", &mut p.tire_n_per_m, 1000., "N/m", 0);
    field(ui, "노면 마찰계수", &mut p.mu, 0.01, "", 3);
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
    if let Some(axles) = &mut p.tire {
        group(ui, "타이어 접지 모델");
        tire::editor(ui, axles, p.mu);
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
