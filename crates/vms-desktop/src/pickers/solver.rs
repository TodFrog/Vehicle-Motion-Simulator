//! The two calculation methods and what sets them apart.
use crate::{
    app::Workbench,
    ui::{form::*, names, theme::*, widgets::*},
};
use eframe::egui::*;
use vms_vehicle::Method;

impl Workbench {
    pub(super) fn solvers(&mut self, ui: &mut Ui, ctx: &Context) {
        message(ui, "같은 차량과 노면을 서로 다른 계산법으로 풉니다.");
        let steps = vms_vehicle::rk4_substeps(self.draft.step_us.max(1));
        let descriptions = [
            (
                Method::Ros2w,
                "평소 시험과 여러 조건을 한꺼번에 비교할 때",
                "한 단계에 힘을 두 번 계산합니다. 타이어 접촉이 급변하면 더 작게 나눕니다.".into(),
            ),
            (
                Method::Rk4,
                "시간이 더 걸려도 계산 차이를 확인하고 싶을 때",
                format!(
                    "현재 간격을 {steps}개로 나눠 각각 힘을 네 번 계산합니다. 한 번에 한 조건만 계산합니다."
                ),
            ),
        ];
        for (method, when, how) in descriptions {
            let name = names::method(method);
            let r = ui.allocate_space(vec2(ui.available_width(), 107.)).1;
            let hit = card_button(ui, method.id(), r, name, self.draft.solver() == method);
            let p = ui.painter_at(r);
            let start = r.left_top() + vec2(14., 19.);
            label(&p, start, Align2::LEFT_CENTER, name, bold(16.), MINT);
            label(
                &p,
                r.right_top() + vec2(-15., 19.),
                Align2::RIGHT_CENTER,
                names::algorithm(method),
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
                self.draft.method = method.id().into();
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
}
