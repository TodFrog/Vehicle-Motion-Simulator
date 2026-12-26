//! From the close button to the end of the application. The state is kept here alone, so that every
//! way back leads to `Exit::Open` and no unsaved recording is lost without a question.
use crate::app::Workbench;
use eframe::egui::*;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Exit {
    #[default]
    Open,
    /// The user decides about recordings that are in no file.
    Asking,
    /// The window closes as soon as the present job is over. The user has decided about the first
    /// `decided` recordings of the list; a later one needs a new question.
    Leaving { decided: usize },
}

impl Workbench {
    /// In every frame, after the result of a finished job has been taken over.
    pub(super) fn poll_exit(&mut self, ctx: &Context) {
        let requested = ctx.input(|i| i.viewport().close_requested());
        if requested {
            // A recording that is still running counts as well.
            self.finalize_wheel();
            let decided = match self.exit {
                Exit::Leaving { decided } => decided,
                Exit::Open | Exit::Asking => 0,
            };
            if self.equipment.recordings.unsaved_from(decided) > 0 {
                self.exit = Exit::Asking;
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                return;
            }
            self.exit = Exit::Leaving { decided };
        }
        if !matches!(self.exit, Exit::Leaving { .. }) {
            return;
        }
        if self.stop_graph_export() {
            if requested {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            return;
        }
        match (&self.job, requested) {
            (Some(job), true) => {
                job.stop();
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.note("현재 작업을 정리한 뒤 창을 닫습니다.");
            }
            // Still waiting for the job, or the window closes by itself after this frame.
            (Some(_), false) | (None, true) => {}
            (None, false) => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    pub(super) fn confirm_exit(&mut self, ctx: &Context) {
        if self.exit != Exit::Asking {
            return;
        }
        Modal::new(Id::new("wheel-exit")).show(ctx, |ui| {
            ui.set_width(386.);
            let n = self.equipment.recordings.unsaved();
            ui.heading(format!("파일로 보관하지 않은 운전 기록 {n}개"));
            ui.label("저장 없이 종료하면 목록에서 이 기록들이 사라집니다. CSV에는 시간과 핸들, 페달 입력값이 저장됩니다.");
            ui.add_space(10.);
            let save = self.equipment.recordings.is_local() && ui.button("모두 이 PC에 보관하고 종료").clicked();
            let leave = ui.button("저장 없이 종료").clicked();
            if save || leave {
                if save && let Err(e) = self.equipment.recordings.keep_all() {
                    self.exit = Exit::Open;
                    self.fail(format!("남은 운전 기록을 저장하지 못해 종료하지 않았습니다.\n{e}"));
                } else {
                    self.exit = Exit::Leaving { decided: self.equipment.recordings.len() };
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            } else if ui.button("돌아가기").clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.exit = Exit::Open;
            }
        });
    }
}
