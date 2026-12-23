//! What the connected steering wheel reports in every frame, also while its page is closed.
use super::*;
use crate::wheel::Event;

impl Workbench {
    pub(crate) fn handle_wheel(&mut self, event: Option<Event>) {
        match event {
            Some(Event::SettingsChanged) => {
                let settings = self.equipment.wheel.settings().clone();
                if !self.equipment.recordings.is_local() {
                    self.note("보정값을 이번 실행에만 적용했습니다.");
                } else {
                    match self.equipment.recordings.save_calibration(&settings) {
                        Ok(()) => self.note("장치의 축과 보정값을 저장했습니다."),
                        Err(e) => self.fail(format!(
                            "보정값을 적용했지만 저장하지 못했습니다. 앱을 끄면 사라집니다.\n{e}"
                        )),
                    }
                }
            }
            Some(Event::Recorded(r, keep)) => match self.equipment.recordings.record(r, keep) {
                Ok(message) => self.note(message),
                Err(e) => self.fail(format!("운전 기록을 저장하지 못했습니다.\n{e}")),
            },
            None => {}
        }
    }

    pub(crate) fn finalize_wheel(&mut self) {
        let event = self.equipment.wheel.finish();
        self.handle_wheel(event);
    }

    pub(super) fn poll_wheel(&mut self, ctx: &Context) {
        let event = self.equipment.wheel.poll(ctx);
        self.handle_wheel(event);
    }
}
