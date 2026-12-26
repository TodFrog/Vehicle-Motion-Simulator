//! The left column: tests, settings pages, recent runs and the computing resources.
use super::*;
use crate::pages::PAGES;
use vms_lab::session::{Listed, is_experiment};

#[cfg(test)]
mod tests;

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

/// Text for a run in the list. `test` is the name or the identifier of its test, if it is known.
fn listed(run: &Listed, test: Option<&str>) -> String {
    match test {
        Some(test) if is_experiment(&run.id) => format!("실험 {test}"),
        Some(test) => test.into(),
        None => "실험".into(),
    }
}

/// The tests under "빠른 선택". One that is chosen elsewhere takes the second place.
pub(super) const QUICK: [&str; 5] = [
    "bump-both",
    "bump-left",
    "lane-double",
    "steer-four-wheel",
    "brake-straight",
];

impl Workbench {
    fn quick_tests(&self) -> [usize; QUICK.len()] {
        let place = |id| PRESETS.iter().position(|test| test.id == id);
        let mut quick = QUICK.map(|id| place(id).expect("a built-in test"));
        if let Some(i) = self.choices.last_custom
            && !quick.contains(&i)
            && self.selected_preset != Some(quick[1])
        {
            quick[1] = i;
        }
        if let Some(i) = self.selected_preset
            && !quick.contains(&i)
        {
            quick[1] = i;
        }
        quick
    }

    pub(super) fn sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let w = r.width();
        let row_h = (r.height() * 0.0475).clamp(29., 40.);
        let y = self.test_list(ui, r, row_h);
        let y = self.page_list(ui, w, y, row_h);
        // Always leave the last settings row clickable at 1060 x 680.
        let available = r.bottom() - y - 21.;
        // Leave space for at least one saved run before the resource summary.
        let available = available
            - if self.history.runs.is_empty() {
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
        // With no resource card, use its margins for a full scrolling row at 680 px.
        let (top, bottom) = if res_h == 0. {
            (y + 5., r.bottom() - 5.)
        } else {
            (y + 12., res.top() - 8.)
        };
        let region = rect(0., top, w, bottom - top);
        if region.height() >= 42. {
            self.recent_runs(ui, region, row_h);
        }
        if res_h > 0. {
            self.resources(ui, res);
        }
    }

    /// The tests to start from. Returns where the next part begins.
    fn test_list(&mut self, ui: &mut Ui, r: Rect, row_h: f32) -> f32 {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let w = r.width();
        let y0 = r.top();
        let all = rect(11., y0 + 11., w - 22., 36.);
        if button(
            ui,
            "browse-scenarios",
            all,
            &format!("     전체 시나리오  {}", PRESETS.len()),
            false,
            !self.busy(),
        )
        .on_hover_text("시험을 검색하고 조건별로 살펴봅니다")
        .clicked()
        {
            self.choices.panel = Some(Panel::Scenarios);
        }
        icon(&p, all.left_center() + vec2(19., 0.), 16., MINT, Icon::Grid);
        let mut y = y0 + 69.;
        heading(&p, y, "빠른 선택");
        y += 17.;
        for i in self.quick_tests() {
            let test = &PRESETS[i];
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
        y + 10.
    }

    /// The settings pages from `y` on. Returns where the next part begins.
    fn page_list(&mut self, ui: &mut Ui, w: f32, mut y: f32, row_h: f32) -> f32 {
        let p = ui.painter().clone();
        line(&p, pos2(15., y), pos2(w - 15., y), BORDER);
        y += 21.;
        heading(&p, y, "설정");
        y += 17.;
        for (i, page) in PAGES.iter().enumerate() {
            let suffix = if page.id == Section::Batch && w > 192. {
                names::backend_button(self.config.options.backend)
            } else {
                ""
            };
            if side_item(
                ui,
                rect(10., y, w - 20., row_h - 2.),
                ("section", i),
                page.icon,
                page.menu,
                self.section == page.id,
                suffix,
            )
            .clicked()
            {
                self.turn_to(page);
            }
            y += row_h;
        }
        y
    }

    /// Shows the list that the refresh button asked for.
    pub(super) fn poll_history(&mut self) {
        if let Some(list) = self
            .renewed_history
            .as_ref()
            .and_then(|r| r.try_recv().ok())
        {
            self.history.renew(list);
            self.renewed_history = None;
        }
    }

    fn recent_runs(&mut self, ui: &mut Ui, region: Rect, row_h: f32) {
        let p = ui.painter().clone();
        let (y, w) = (region.top(), region.width());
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
            match History::request(ui.ctx(), &self.root) {
                Ok(list) => self.renewed_history = Some(list),
                Err(e) => self.fail(e),
            }
        }
        if self.history.runs.is_empty() && region.height() > 61. {
            label(
                &p,
                pos2(19., y + 51.),
                Align2::LEFT_CENTER,
                "저장된 기록 없음",
                font(12.5),
                DIM,
            );
        }
        if region.height() >= 60. && !self.history.runs.is_empty() {
            let content = rect(10., y + 35., w - 20., region.height() - 35.);
            let mut child = ui.new_child(UiBuilder::new().id_salt("recent").max_rect(content));
            child.set_clip_rect(content);
            let current = self.run.run_id.as_deref();
            let mut load = None;
            ScrollArea::vertical()
                .id_salt("recent-scroll")
                // The default 64 px minimum would hide the second row below the clip.
                .min_scrolled_height(0.)
                .auto_shrink([false; 2])
                .show(&mut child, |ui| {
                    for (i, run) in self.history.runs.iter().enumerate() {
                        let (row, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), row_h - 4.),
                            Sense::hover(),
                        );
                        let case = run.case_id.as_deref();
                        let test = case.and_then(scenarios::find).map(|test| test.title);
                        let short = listed(run, test.or(case))
                            .chars()
                            .take(if w < 207. { 12 } else { 17 })
                            .collect::<String>();
                        if side_item(
                            ui,
                            row,
                            ("history", i),
                            Icon::History,
                            &short,
                            current == Some(run.id.as_str()),
                            "",
                        )
                        .on_hover_text(format!("{}\n{}", listed(run, case), run.id))
                        .clicked()
                        {
                            load = Some(run.id.clone());
                        }
                    }
                });
            if let Some(id) = load
                && !self.busy()
            {
                self.remember_scenario();
                self.tab = Tab::Signals;
                self.start(ui.ctx(), Request::Load(id));
            }
        }
    }

    /// What computes the tests and what draws them.
    fn resources(&self, ui: &Ui, res: Rect) {
        let p = ui.painter();
        p.rect_filled(res, 6., BG);
        outline(p, res, BORDER);
        icon(p, res.left_top() + vec2(20., 22.), 16., MINT, Icon::Cpu);
        label(
            p,
            res.left_top() + vec2(37., 22.),
            Align2::LEFT_CENTER,
            "연산 자원",
            bold(13.5),
            WHITE,
        );
        let proc = if self.job.as_ref().is_some_and(|j| j.batch) {
            "실행 중"
        } else {
            names::backend(self.config.options.backend)
        };
        for (i, (a, b)) in [("단일 시험", "CPU  f64"), ("배치 시험", proc)]
            .into_iter()
            .enumerate()
        {
            let y = res.top() + 48. + i as f32 * 24.;
            label(
                p,
                pos2(res.left() + 14., y),
                Align2::LEFT_CENTER,
                a,
                font(12.5),
                SOFT,
            );
            label(
                p,
                pos2(res.right() - 13., y),
                Align2::RIGHT_CENTER,
                b,
                bold(12.5),
                if i == 0 { MINT } else { BLUE },
            );
        }
        if res.height() > 95. {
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
}
