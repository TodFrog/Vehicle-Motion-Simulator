//! Steering wheel and pedals: calibration, recordings and the one that drives the test.
use super::Section;
use crate::{app::Workbench, results::Tab, ui::form::*, work::dialogs};
use eframe::egui::*;
use vms_lab::{experiment::Driver, session};
use vms_runner::full::MAX_TICKS;

fn recording_limit(driver: &Driver, step: u32) -> u32 {
    if !(1..=1000).contains(&step) || driver.samples.len() < 2 {
        return 0;
    }
    let last = driver.samples.last().unwrap().time_s;
    let ticks = ((last * 1e6 / f64::from(step)).round() as u32).min(MAX_TICKS);
    let mut end = ticks * step;
    if f64::from(end) / 1e6 > last {
        end = end.saturating_sub(step);
    }
    end
}

impl Workbench {
    pub(super) fn wheel_controls(&mut self, ui: &mut Ui) {
        if self.paused_experiment(ui) {
            return;
        }
        message(
            ui,
            "핸들과 페달을 보정한 뒤 운전을 기록하세요. 기록한 입력으로 같은 시험을 반복할 수 있습니다.",
        );
        if self.setup().lab.driver.is_some() {
            self.driver_controls(ui);
        }
        let equipment = &mut self.equipment;
        let before = equipment.recordings.auto();
        let mut keep = before;
        let choice = equipment.recordings.is_local().then_some(&mut keep);
        let event = equipment.wheel.show(ui, choice);
        if keep != before
            && let Err(e) = self.equipment.recordings.set_auto(keep)
        {
            self.fail(format!(
                "보관 설정을 다음 실행까지 저장하지 못했습니다.\n{e}"
            ));
        }
        self.handle_wheel(event);
        group(ui, "운전 기록 목록");
        if let Some(e) = self.equipment.recordings.show(ui) {
            self.fail(format!("운전 기록을 이 PC에 보관하지 못했습니다.\n{e}"));
        }
        if let Some(driver) = self.equipment.recordings.selected() {
            self.record_controls(ui, &driver);
        }
        if action(ui, "load-csv", "CSV 파일 불러오기", self.load_files)
            && let Some(path) = dialogs::open_driver()
            && let Err(e) = self.equipment.recordings.import(&path)
        {
            self.fail(format!("운전 기록의 열, 시간, 범위를 확인하세요.\n{e}"));
        }
        note(
            ui,
            "CSV 열 순서는 time_s, steering, throttle, brake 입니다. 조향은 왼쪽이 양수입니다.",
        );
        note(
            ui,
            "Windows에서 장치 입력을 읽습니다. 핸들에 힘을 보내지 않습니다.",
        );
        note(
            ui,
            "시험을 파일로 저장하거나 실행 기록을 남기면 적용한 운전 기록도 포함됩니다. 앱 시작 설정에는 포함되지 않습니다.",
        );
    }

    fn driver_controls(&mut self, ui: &mut Ui) {
        group(ui, "시험에 적용 중인 운전 기록");
        let d = self.setup().lab.driver.as_ref().unwrap();
        let end = recording_limit(d, self.draft.step_us);
        let duration = d.samples.last().map_or(0., |s| s.time_s);
        let old = (d.steer_scale_deg, d.max_brake_nm, d.rear_brake_ratio);
        pair(ui, "기록 길이", &format!("{duration:.3} s"));
        message(
            ui,
            "조향, 가속, 제동은 운전 기록을 따릅니다. 시나리오의 노면은 유지됩니다.",
        );
        if end > 0
            && end != self.draft.duration_us
            && action(
                ui,
                "fit-input",
                &format!("시험 시간을 {:.3}초로 맞추기", end as f64 / 1e6),
                true,
            )
        {
            self.draft.duration_us = end;
        }
        if self.choices.open[Section::Wheel] {
            let (mut steer, mut brake, mut ratio) = old;
            field(ui, "최대 앞바퀴 각", &mut steer, 0.2, "°", 2);
            field(ui, "최대 제동", &mut brake, 10., "N m", 0);
            field(ui, "뒤/앞 제동비", &mut ratio, 0.01, "", 2);
            note(
                ui,
                "바퀴당 제동 토크입니다. 세부 배율은 시험 JSON에 저장합니다.",
            );
            if old != (steer, brake, ratio) {
                self.change_lab(|lab| {
                    let d = lab.driver.as_mut().expect("shown above");
                    (d.steer_scale_deg, d.max_brake_nm, d.rear_brake_ratio) = (steer, brake, ratio);
                });
            }
        }
        if action(
            ui,
            "save-active-driver",
            "적용한 입력을 새 CSV로 저장",
            self.load_files,
        ) && let Some(path) = dialogs::save_driver()
            && let Some(d) = &self.setup().lab.driver
        {
            let result = session::write_driver(&path, d);
            self.report_export(result);
        }
        if action(ui, "clear-driver", "운전 기록 적용 해제", true) {
            if let Some(d) = self.change_lab(|lab| lab.driver.take()) {
                self.equipment.recordings.put_back(d, true);
            }
            self.note("적용을 해제했습니다. 목록에서 다시 적용할 수 있습니다.");
        }
    }

    fn record_controls(&mut self, ui: &mut Ui, d: &Driver) {
        let end = recording_limit(d, self.draft.step_us);
        let valid =
            self.draft.params.design.is_some() && self.setup().lab.world.acc.is_none() && end > 0;
        let limit = end.min(self.draft.duration_us);
        let applied = self.setup().lab.driver.as_ref() == Some(d);
        if applied {
            message(ui, "이 기록을 시험에 적용했습니다.");
        } else if end == 0 {
            message(ui, "계산 간격보다 긴 기록이 필요합니다.");
        } else if self.setup().lab.world.acc.is_some() {
            message(ui, "주행 환경에서 ACC를 끈 뒤에 적용할 수 있습니다.");
        } else if self.draft.params.design.is_none() {
            message(ui, "차량 그림을 눌러 동력원이 있는 차종을 고르세요.");
        } else if end < self.draft.duration_us {
            message(ui, "기록이 더 짧습니다. 적용하면 시험 시간이 줄어듭니다.");
        } else if end > self.draft.duration_us {
            note(
                ui,
                "시험 시간만큼 앞부분을 사용합니다. 전체 기록은 시험에 함께 저장됩니다.",
            );
        }
        if !applied
            && action(
                ui,
                "apply-driver",
                &format!("{:.3}초 시험에 적용", limit as f64 / 1e6),
                valid && limit > 0,
            )
        {
            self.draft.duration_us = limit;
            if let Some(old) = self.change_lab(|lab| lab.driver.replace(d.clone())) {
                self.equipment.recordings.put_back(old, false);
            }
            self.tab = Tab::Lab;
        }
        if action(ui, "export-driver", "새 CSV로 내보내기", self.load_files)
            && let Some(path) = dialogs::save_driver()
        {
            let result = self.equipment.recordings.export(&path);
            self.report_export(result);
        }
    }

    fn report_export(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.note("운전 기록을 새 CSV 파일에 저장했습니다."),
            Err(e) => self.fail(format!(
                "저장하지 못했습니다. 기존 파일과 다른 이름을 선택하세요.\n{e}"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vms_lab::experiment::Pedals;
    #[test]
    fn test_time_never_exceeds_the_recording() {
        let d = Driver {
            samples: [0., 0.004917, 0.009800, 0.015999999]
                .map(|time_s| Pedals {
                    time_s,
                    ..Pedals::default()
                })
                .to_vec(),
            ..Driver::default()
        };
        assert_eq!(recording_limit(&d, 1000), 15000);
        assert_eq!(recording_limit(&d, 250), 15750);
        assert_eq!(recording_limit(&d, 0), 0);
    }
}
