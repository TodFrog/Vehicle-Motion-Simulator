//! The runs of a batch, sorted, with the way to open one of them.
use crate::{
    app::Workbench,
    ui::{names, theme::*, widgets::*},
    work::{Job, Search},
};
use eframe::egui::*;
use vms_compute::{Backend, Report};
use vms_vehicle::Method;

impl Workbench {
    pub(super) fn batch_table(&mut self, ui: &mut Ui, r: Rect) {
        if let Some(task) = &self.job
            && task.batch
        {
            progress(ui, r, task);
        } else if let Some(search) = self.current_search() {
            let picked = ranking(ui, r, search, self.busy());
            match picked.map(|row| search.case(row)) {
                Some(Ok(case)) => self.set_draft(ui.ctx(), case, None),
                Some(Err(e)) => self.fail(e),
                None => {}
            }
        } else {
            self.batch_start(ui, r);
        }
    }

    /// What stands here before the first batch and after a change of its input.
    fn batch_start(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter_at(r);
        let ctx = ui.ctx().clone();
        let previous = self.results.is_some();
        let blocked = self.draft.method != Method::Ros2w;
        label(
            &p,
            r.center() - vec2(0., 23.),
            Align2::CENTER_CENTER,
            if blocked {
                "빠른 계산에서 여러 조건을 비교할 수 있어요."
            } else if previous {
                "마지막 배치와 입력 또는 계산 설정이 다릅니다."
            } else {
                "속도와 감쇠를 바꿔 차체의 반응을 비교합니다."
            },
            font(14.),
            SOFT,
        );
        if previous
            && button(
                ui,
                "batch-restore",
                rect(r.center().x - 145., r.center().y + 6., 140., 34.),
                "이전 조건 복원",
                false,
                !self.busy(),
            )
            .clicked()
        {
            self.restore_search(&ctx);
        }
        if button(
            ui,
            "batch-begin",
            rect(
                r.center().x + if previous { 5. } else { -70. },
                r.center().y + 6.,
                140.,
                34.,
            ),
            "배치 시험 실행",
            true,
            !self.busy() && !blocked,
        )
        .clicked()
        {
            self.start_sweep(&ctx);
        }
    }
}

/// How far the running batch is, with the button that stops it.
fn progress(ui: &mut Ui, r: Rect, task: &Job) {
    let p = ui.painter_at(r);
    let state = *task.progress.lock().unwrap();
    let ratio = state.done as f32 / state.total.max(1) as f32;
    label(
        &p,
        r.center() - vec2(0., 43.),
        Align2::CENTER_CENTER,
        format!("{}    {:.1}%", names::phase(state.phase), 100. * ratio),
        bold(16.),
        WHITE,
    );
    let bar = rect(
        r.left() + r.width() * 0.15,
        r.center().y - 14.,
        r.width() * 0.7,
        5.,
    );
    p.rect_filled(bar, 3., BORDER);
    p.rect_filled(
        rect(bar.left(), bar.top(), bar.width() * ratio, bar.height()),
        3.,
        MINT,
    );
    if button(
        ui,
        "cancel",
        rect(r.center().x - 56., r.center().y + 13., 112., 32.),
        "시험 취소",
        false,
        true,
    )
    .clicked()
    {
        task.stop();
    }
}

/// The adapter can still be present when auto returned CPU results.
fn batch_info(report: &Report) -> String {
    let mode = match report.requested.backend {
        Backend::Auto => "자동 → ",
        Backend::Cpu | Backend::Gpu => "",
    };
    let detail = match report.rechecks_passed {
        Some(true) if report.cpu_rechecks.len() == report.cases => "전체 조건 CPU 재검산 통과",
        Some(true) => "선정 후보 CPU 재검산 통과",
        Some(false) => "CPU 재검산 오차 초과",
        None => match report.reason.as_str() {
            "small_batch" => "소규모 배치",
            "long_full_car_direct_cpu" => "장시간 시험",
            "pilot_no_clear_speedup" => "GPU 예상 이득 부족",
            "pilot_outside_tolerance" => "예비 계산 오차 초과",
            reason if reason.starts_with("cpu_fallback:") => "CPU로 전환",
            _ => "CPU 기준 계산",
        },
    };
    format!(
        "{mode}{}    {}개    {:.1} ms    {detail}",
        names::backend(report.backend),
        report.cases,
        report.timings.elapsed_ms,
    )
}

/// The variants, best first. Returns the one that is opened.
fn ranking(ui: &mut Ui, r: Rect, search: &Search, busy: bool) -> Option<usize> {
    let p = ui.painter_at(r);
    let report = &search.report;
    label(
        &p,
        r.left_top() + vec2(5., 13.),
        Align2::LEFT_CENTER,
        batch_info(report),
        bold(13.),
        MINT,
    );
    // The order is a single measure, not a verdict on the vehicle.
    let road = &search.case_input;
    let flat = road.profile().is_none() && road.input.road.height_m == 0.;
    label(
        &p,
        r.left_top() + vec2(5., 32.),
        Align2::LEFT_CENTER,
        if flat {
            "최대 상하가속도가 작은 순서. 평탄로에서는 주행 성능의 순위가 아닙니다."
        } else {
            "최대 상하가속도가 작은 순서. 다른 성능의 우열을 뜻하지 않습니다."
        },
        font(12.),
        SOFT,
    );
    let scaled = road.params.suspension.is_some();
    let start = r.top() + 43.;
    let x = |k: usize| r.left() + [0.01, 0.22, 0.41, 0.62, 0.79, 0.97][k] * r.width();
    for (j, text) in [
        "번호",
        "속도 [km/h]",
        if scaled {
            "감쇠 [배]"
        } else {
            "감쇠 [N s/m]"
        },
        "상하 최대 [m/s²]",
        "최소 하중 [N]",
        "CPU로 열기",
    ]
    .into_iter()
    .enumerate()
    {
        label(
            &p,
            pos2(x(j), start + 13.),
            if j == 0 {
                Align2::LEFT_CENTER
            } else {
                Align2::RIGHT_CENTER
            },
            text,
            font(12.),
            DIM,
        );
    }
    let list = rect(r.left(), start + 28., r.width(), r.bottom() - start - 28.);
    let mut child = ui.new_child(UiBuilder::new().id_salt("ranking").max_rect(list));
    child.set_clip_rect(list);
    let mut selected = None;
    let sep = ui.spacing().item_spacing.y;
    ScrollArea::vertical()
        .id_salt("ranking-scroll")
        .auto_shrink([false; 2])
        .show_rows(&mut child, 26., report.results.len(), |ui, rows| {
            for i in rows {
                let (a, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
                let row = search.order[i];
                let index = search.grid.axes[1].values.len();
                let speed = search.grid.axes[0].values[row / index];
                let damper = search.grid.axes[1].values[row % index];
                let metric = &report.results[row];
                let y = a.center().y;
                let pp = ui.painter();
                if i == 0 && !flat {
                    pp.rect_filled(a.expand2(vec2(0., sep * 0.25)), 3., ACTIVE);
                }
                for (j, text) in [
                    (i + 1).to_string(),
                    format!("{speed:.1}"),
                    if scaled {
                        format!("{damper:.2}")
                    } else {
                        format!("{damper:.1}")
                    },
                    format!("{:.4}", metric.peak_az_mps2),
                    format!("{:.1}", metric.min_fz_n),
                ]
                .into_iter()
                .enumerate()
                {
                    label(
                        pp,
                        pos2(x(j), y),
                        if j == 0 {
                            Align2::LEFT_CENTER
                        } else {
                            Align2::RIGHT_CENTER
                        },
                        text,
                        mono(12.),
                        if i == 0 && !flat { MINT } else { WHITE },
                    );
                }
                if button(
                    ui,
                    ("pick", row),
                    rect(x(5) - 60., y - 12., 60., 24.),
                    "열기",
                    false,
                    !busy,
                )
                .clicked()
                {
                    selected = Some(row);
                }
            }
        });
    selected
}
