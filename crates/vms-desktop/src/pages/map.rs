//! Roads, route and obstacles. The editor itself knows nothing of the workbench.
use crate::{app::Workbench, ui::theme::*};
use eframe::egui::*;
use std::sync::Arc;

impl Workbench {
    pub(super) fn map_controls(&mut self, ui: &mut Ui) {
        if self.paused() {
            self.map_editor.hide_editor();
            self.paused_experiment(ui);
            return;
        }
        let lab = &mut Arc::make_mut(&mut self.setup).lab;
        let action = self
            .map_editor
            .show(ui, &mut lab.map, &mut lab.follow_route);
        if self.map_editor.changed {
            self.lab_changed();
        }
        if self.setup.lab.follow_route.is_some() {
            ui.label(RichText::new("도로 중심선을 향해 자동으로 조향합니다. 속도는 가감속 설정을 따릅니다. 도로 끝에서는 조향을 풉니다.").color(SOFT));
        }
        if self
            .setup
            .lab
            .map
            .as_ref()
            .is_some_and(|m| !m.obstacles.is_empty())
        {
            ui.label(
                RichText::new("장애물의 감지와 차체 겹침을 계산합니다. 충돌 반력은 없습니다.")
                    .color(SOFT),
            );
        }
        if let Some(action) = action
            && !self.busy()
        {
            self.playing = false;
            if let Err(e) = self.map_dialog(action) {
                self.fail(e);
            }
        }
    }
}
