//! Traffic, ACC and sensors. The editor itself knows nothing of the workbench.
use super::Section;
use crate::{app::Workbench, ui::form::*, work::dialogs, world_editor::Action};
use eframe::egui::*;
use std::sync::Arc;
use vms_lab::import;

impl Workbench {
    pub(super) fn environment_controls(&mut self, ui: &mut Ui) {
        if self.paused_experiment(ui) {
            return;
        }
        if self.draft.step_us == 0 {
            note(ui, "시험 조건에서 계산 간격을 먼저 정하세요.");
            return;
        }
        let panel = &mut self.equipment.world_editor;
        let event = panel.show(
            ui,
            &self.draft,
            &mut Arc::make_mut(&mut self.setup).lab.world,
            self.studio.open[Section::World],
        );
        if panel.changed {
            self.lab_changed();
        }
        match event {
            Some(Action::ImportTraffic) if self.load_files => {
                if let Some(path) = dialogs::open_traffic() {
                    match import::load_traffic(&path) {
                        Ok(traffic) => {
                            let n = traffic.len();
                            Arc::make_mut(&mut self.setup).lab.world.traffic = traffic;
                            self.equipment.world_editor = Default::default();
                            self.lab_changed();
                            self.note(format!("주변 차량 {n}대의 기록을 불러왔습니다. 센서와 시험 조건은 유지했습니다."));
                        }
                        Err(e) => {
                            self.fail(format!("같은 이름의 교통 CSV와 JSON을 확인하세요.\n{e}"))
                        }
                    }
                }
            }
            Some(Action::Duration(s)) => self.draft.duration_us = (s * 1e6).round() as u32,
            _ => {}
        }
        if self.setup.lab.driver.is_some() {
            message(
                ui,
                "운전 기록이 조향, 가속, 제동을 맡고 있습니다. ACC를 쓰려면 핸들과 페달에서 기록 적용을 해제하세요.",
            );
        }
        note(
            ui,
            "실험 탭에서 앞차 간격과 센서 측정값을 확인하세요. 접촉 시 겹침만 기록합니다.",
        );
    }

    pub(super) fn paused_experiment(&mut self, ui: &mut Ui) -> bool {
        if self.equipment.suspended.is_none() {
            return false;
        }
        group(ui, "배치용으로 잠시 꺼 둔 설정");
        message(
            ui,
            "주행 환경, 차량 컴퓨터와 운전 기록을 다시 켜면 단일 시험에서 편집할 수 있습니다.",
        );
        if action(ui, "restore-lab", "실험 설정 다시 켜기", true) {
            self.resume_lab();
        }
        true
    }
}
