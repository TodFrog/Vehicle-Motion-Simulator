//! The last line: state, message and size of the calculation.
use super::*;

impl Workbench {
    pub(super) fn footer(&self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let clean = self.calculated();
        let issue = self.input_issue();
        let status = if self.busy() {
            "계산 중"
        } else if issue.is_some() {
            "입력 확인"
        } else if self.tab == Tab::Batch && self.current_search().is_some() {
            "배치 완료"
        } else if self.choices.auto_preview && self.pose_pending {
            "미리 계산 대기"
        } else if !self.has_trace() {
            "계산 대기"
        } else if !clean {
            "입력 편집"
        } else if self.from_history {
            "기록 재생"
        } else if self.run.run_id.is_some() {
            "실행 완료"
        } else {
            "미리 계산"
        };
        let color = if self.busy() {
            BLUE
        } else if issue.is_some() {
            BAD
        } else if clean {
            MINT
        } else {
            BLUE
        };
        p.circle_filled(pos2(17., r.center().y), 3.5, color);
        label(
            &p,
            pos2(29., r.center().y),
            Align2::LEFT_CENTER,
            status,
            bold(12.),
            color,
        );
        let text = if let Some(task) = &self.job
            && let Ok(a) = task.progress.lock()
        {
            format!(
                "{}    {:.0}%",
                names::phase(a.phase),
                a.done as f64 * 100. / a.total.max(1) as f64
            )
        } else if let Some(hint) = issue {
            hint.lines().next().unwrap_or_default().to_owned()
        } else {
            self.message.clone()
        };
        let clip = ui.painter_at(rect(112., r.top(), r.width() - 560., r.height()));
        label(
            &clip,
            pos2(115., r.center().y),
            Align2::LEFT_CENTER,
            text,
            font(12.),
            SOFT,
        );
        let detail = format!(
            "{}    /    {:.3} ms    /    {} steps      |      VMS {}",
            names::method(self.draft.method),
            self.draft.step_us as f64 / 1000.,
            self.draft.ticks(),
            runner::APP_VERSION
        );
        label(
            &p,
            r.right_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            detail,
            font(12.),
            SOFT,
        );
    }
}
