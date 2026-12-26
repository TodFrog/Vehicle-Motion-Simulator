//! Files, the garage, the state of the input and the button that runs it.
use super::*;

impl Workbench {
    pub(super) fn header(&mut self, ui: &mut Ui, r: Rect) {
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
        .on_hover_text(format!(
            "차종별로 {}대까지 저장하고 불러옵니다.  Ctrl+G",
            crate::garage::MOST
        ))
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
        let reason = if is_batch && self.setup.active() {
            Some("주행 환경을 끄거나 단일 시험을 실행하세요.")
        } else if is_batch && self.draft.method != Method::Ros2w {
            Some("배치를 실행하려면 계산 방법을 ‘빠른 계산’으로 바꾸세요.")
        } else {
            self.choices
                .named_error
                .as_ref()
                .map(|_| "입력 오류를 먼저 수정하세요.")
        };
        let blocked = reason.is_some();
        let label_run = if !self.can_request_run() {
            "계산 중"
        } else if is_batch {
            "배치 실행  F5"
        } else {
            "시험 실행  F5"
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
        .on_hover_text(
            reason
                .or_else(|| self.input_issue())
                .unwrap_or(if is_batch {
                    "여러 조건을 계산하고 비교합니다.  F5"
                } else {
                    "현재 조건으로 처음부터 새로 계산하고 결과를 기록합니다.  F5"
                }),
        )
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
        let cli = rect(run_box.left() - 92., mid - 18., 80., 36.);
        if button(ui, "cli-copy", cli, "      CLI", false, !blocked)
            .on_hover_text(
                reason
                    .unwrap_or("CLI 명령 복사\nPowerShell에 붙여 넣으면 같은 입력으로 실행합니다."),
            )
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
        let ok = self.choices.named_error.is_none() && self.equipment.problem.is_none();
        // Only a problem takes space. The name of the test has it otherwise.
        let chk = rect(cli.left() - 106., mid - 17., 96., 34.);
        if !ok {
            icon(&p, chk.left_center() + vec2(13., 0.), 15., BAD, Icon::Close);
            label(
                &p,
                chk.left_center() + vec2(27., 0.),
                Align2::LEFT_CENTER,
                "입력 확인",
                font(13.),
                BAD,
            );
            ui.interact(chk, ui.id().with("input-problem"), Sense::hover())
                .on_hover_text(self.input_issue().unwrap_or_default());
        }
        let title_end = if ok { cli.left() } else { chk.left() };
        let clip = ui.painter_at(rect(
            model_x + 125.,
            0.,
            title_end - model_x - 134.,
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
}
