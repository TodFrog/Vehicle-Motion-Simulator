//! What can be put back to its first state.
use crate::{
    app::Workbench, pages::Section, results::Tab, ui::form::*, work::SweepConfig,
    workspace::scenario_edits,
};
use eframe::egui::*;
use vms_vehicle::{Method, catalog::Design};

impl Workbench {
    pub(super) fn reset_menu(&mut self, ui: &mut Ui, ctx: &Context) {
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
                self.draft.method = Method::Ros2w.id().into();
                self.draft.step_us = 1000;
                apply = true;
            }
        } else if action(ui, "reset-file", "처음 열었던 시험 조건으로 복원", true) {
            self.draft = self.initial.clone();
            self.replace_setup(self.equipment.original.clone());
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
            self.replace_setup(Default::default());
            self.selected_preset = None;
            self.studio.panel = None;
            self.draft = scenario_edits::base();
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
