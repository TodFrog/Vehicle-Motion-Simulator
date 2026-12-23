//! Settings for the CPU experiment and for optional vehicle drag.
use super::*;
use crate::{lab_panel::Action, wheel::Event};
use std::sync::Arc;
use vms_lab::{
    experiment::{Driver, Ecu},
    import, session,
};

fn aligned(target_us: u32, step: u32) -> u32 {
    let step = step.clamp(1, 1000);
    ((target_us + step / 2) / step).max(1) * step
}

fn recording_limit(driver: &Driver, step: u32) -> u32 {
    if !(1..=1000).contains(&step) || driver.samples.len() < 2 {
        return 0;
    }
    let last = driver.samples.last().unwrap().time_s;
    let ticks = ((last * 1e6 / f64::from(step)).round() as u32).min(40_000);
    let mut end = ticks * step;
    if f64::from(end) / 1e6 > last {
        end = end.saturating_sub(step);
    }
    end
}

impl Workbench {
    fn paused_experiment(&mut self, ui: &mut Ui) -> bool {
        if self.rig.suspended.is_none() {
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
    pub(super) fn environment_controls(&mut self, ui: &mut Ui) {
        if self.paused_experiment(ui) {
            return;
        }
        if self.draft.step_us == 0 {
            note(ui, "시험 조건에서 계산 간격을 먼저 정하세요.");
            return;
        }
        let panel = &mut self.rig.panel;
        let event = panel.show(
            ui,
            &self.draft,
            &mut Arc::make_mut(&mut self.setup).lab.world,
            self.rig.details[0],
        );
        if panel.changed {
            self.lab_changed();
        }
        match event {
            Some(Action::ImportTraffic) if self.load_files => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("VMS 교통 기록", &["csv", "json"])
                    .pick_file()
                {
                    match import::load_traffic(&path) {
                        Ok(traffic) => {
                            let n = traffic.len();
                            Arc::make_mut(&mut self.setup).lab.world.traffic = traffic;
                            self.rig.panel = Default::default();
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

    pub(super) fn computer_controls(&mut self, ui: &mut Ui) {
        if self.paused_experiment(ui) {
            return;
        }
        group(ui, "제어 명령을 보내는 방식");
        let current = self.setup.lab.ecu;
        let mut enabled = current.is_some();
        choice(
            ui,
            "use-ecu",
            &[(false, "바로 적용"), (true, "주기와 지연 설정")],
            &mut enabled,
        );
        let step = self.draft.step_us;
        let mut ecu = current.unwrap_or_else(|| Ecu {
            period_us: aligned(20_000, step),
            delay_us: aligned(1000, step),
            deadline_us: aligned(20_000, step),
        });
        if enabled {
            group(ui, "명령을 갱신하는 간격");
            let mut preset = ecu.period_us;
            let targets = [10_000, 20_000, 50_000].map(|t| aligned(t, step));
            choice(
                ui,
                "ecu-period",
                &[
                    (targets[0], "10 ms"),
                    (targets[1], "20 ms"),
                    (targets[2], "50 ms"),
                ],
                &mut preset,
            );
            if ecu.period_us != preset {
                if ecu.deadline_us == ecu.period_us || ecu.deadline_us > preset {
                    ecu.deadline_us = preset;
                }
                ecu.period_us = preset;
            }
            pair(
                ui,
                "제어 주기",
                &format!("{:.3} ms", f64::from(ecu.period_us) / 1000.),
            );
            pair(
                ui,
                "명령 전달 지연",
                &format!("{:.3} ms", f64::from(ecu.delay_us) / 1000.),
            );
            message(
                ui,
                "매 주기마다 제어 명령을 읽고 지연이 지난 뒤 바퀴에 적용합니다. 새 명령이 오기 전에는 직전 값을 유지합니다.",
            );
            if self.rig.details[1] {
                group(ui, "주기와 지연 직접 입력");
                let grid = f64::from(step.max(1));
                field(ui, "제어 주기", &mut ecu.period_us, grid, "µs", 0);
                field(ui, "전달 지연", &mut ecu.delay_us, grid, "µs", 0);
                field(ui, "마감 시간", &mut ecu.deadline_us, grid, "µs", 0);
                note(
                    ui,
                    &format!(
                        "1 ms = 1,000 µs. 주기와 지연을 계산 간격 {step} µs의 배수로 입력하세요. 설정한 전달 지연이 마감 시간을 넘는지 실험 탭에서 봅니다."
                    ),
                );
            }
            if action(ui, "restore-ecu", "기본 주기와 지연으로", true) {
                ecu = Ecu {
                    period_us: targets[1],
                    delay_us: aligned(1000, step),
                    deadline_us: targets[1],
                };
            }
        } else {
            message(
                ui,
                "차량 계산 시점에 맞춰 제어 명령을 적용합니다. 간격을 바꾸려면 시험 조건에서 계산 방법을 선택하세요.",
            );
        }
        note(
            ui,
            "가상 제어기 시험입니다. 실제 AutoBox 연결과 실시간 마감 보장은 지원하지 않습니다.",
        );
        if enabled.then_some(ecu) != current {
            Arc::make_mut(&mut self.setup).lab.ecu = enabled.then_some(ecu);
            self.lab_changed();
        }
    }

    pub(super) fn aero_choice(&mut self, ui: &mut Ui) {
        let p = &mut self.draft.params;
        group(ui, "공기 저항");
        let mut on = p.aero.is_some();
        choice(
            ui,
            "aero-toggle",
            &[(false, "끄기"), (true, "켜기")],
            &mut on,
        );
        if on != p.aero.is_some() {
            p.aero = on.then(|| p.suggested_aero());
        }
        if let Some(a) = p.aero {
            pair(
                ui,
                "진입 시 저항",
                &format!(
                    "{:.1} N",
                    a.drag_force_n(self.draft.input.speed_kmh / 3.6).abs()
                ),
            );
            note(
                ui,
                "앞뒤 방향의 속도에 따라 저항이 달라집니다. 차종 기본값은 합성값입니다.",
            );
        } else {
            note(
                ui,
                "켜면 차종에 맞춘 계수로 공기가 차를 늦추는 힘을 계산합니다.",
            );
        }
    }
    pub(super) fn aero_fields(&mut self, ui: &mut Ui) {
        if ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(Id::new("focus-aero")))
            == Some(true)
        {
            ui.scroll_to_rect(
                Rect::from_min_size(ui.cursor().min, Vec2::splat(1.)),
                Some(Align::Min),
            );
        }
        let p = &mut self.draft.params;
        let default_aero = p.suggested_aero();
        if let Some(a) = &mut p.aero {
            group(ui, "공기 저항 직접 입력");
            field(ui, "저항 계수 Cd", &mut a.cd, 0.001, "", 3);
            field(ui, "전면 면적", &mut a.front_area_m2, 0.01, "m²", 3);
            field(ui, "공기 밀도", &mut a.density_kg_m3, 0.001, "kg/m³", 3);
            if action(ui, "aero-restore", "차종 기본 공기 저항 적용", true) {
                *a = default_aero;
            }
            note(
                ui,
                "범위는 계수 0~2, 면적 0.1~10 m², 밀도 0.1~2 kg/m³입니다. 옆바람과 양력은 제외합니다.",
            );
        }
    }

    pub(super) fn wheel_controls(&mut self, ui: &mut Ui) {
        if self.paused_experiment(ui) {
            return;
        }
        message(
            ui,
            "핸들과 페달을 보정한 뒤 운전을 기록하세요. 기록한 입력으로 같은 시험을 반복할 수 있습니다.",
        );
        if self.setup.lab.driver.is_some() {
            self.driver_controls(ui);
        }
        let rig = &mut self.rig;
        let before = rig.recordings.auto();
        let mut keep = before;
        let choice = rig.recordings.is_local().then_some(&mut keep);
        let event = rig.wheel.show(ui, choice);
        if keep != before
            && let Err(e) = self.rig.recordings.set_auto(keep)
        {
            self.fail(format!(
                "보관 설정을 다음 실행까지 저장하지 못했습니다.\n{e}"
            ));
        }
        self.handle_wheel(event);
        group(ui, "운전 기록 목록");
        if let Some(e) = self.rig.recordings.show(ui) {
            self.fail(format!("운전 기록을 이 PC에 보관하지 못했습니다.\n{e}"));
        }
        if let Some(driver) = self.rig.recordings.selected() {
            self.record_controls(ui, &driver);
        }
        if action(ui, "load-csv", "CSV 파일 불러오기", self.load_files)
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .pick_file()
            && let Err(e) = self.rig.recordings.import(&path)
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

    fn handle_wheel(&mut self, event: Option<Event>) {
        match event {
            Some(Event::SettingsChanged) => {
                let settings = self.rig.wheel.settings().clone();
                if !self.rig.recordings.is_local() {
                    self.note("보정값을 이번 실행에만 적용했습니다.");
                } else {
                    match self.rig.recordings.save_calibration(&settings) {
                        Ok(()) => self.note("장치의 축과 보정값을 저장했습니다."),
                        Err(e) => self.fail(format!(
                            "보정값을 적용했지만 저장하지 못했습니다. 앱을 끄면 사라집니다.\n{e}"
                        )),
                    }
                }
            }
            Some(Event::Recorded(r, keep)) => match self.rig.recordings.record(r, keep) {
                Ok(message) => self.note(message),
                Err(e) => self.fail(format!("운전 기록을 저장하지 못했습니다.\n{e}")),
            },
            None => {}
        }
    }

    pub(crate) fn finalize_wheel(&mut self) {
        let event = self.rig.wheel.finish();
        self.handle_wheel(event);
    }

    pub(crate) fn poll_wheel(&mut self, ctx: &Context, closing: bool) {
        if closing {
            self.finalize_wheel();
            if !self.rig.exit_confirmed && self.rig.recordings.unsaved() > 0 {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.rig.confirm_close = true;
            }
        } else {
            let event = self.rig.wheel.poll(ctx);
            self.handle_wheel(event);
        }
    }

    pub(crate) fn confirm_wheel_exit(&mut self, ctx: &Context) {
        if !self.rig.confirm_close {
            return;
        }
        Modal::new(Id::new("wheel-exit")).show(ctx, |ui| {
            ui.set_width(386.);
            let n = self.rig.recordings.unsaved();
            ui.heading(format!("파일로 보관하지 않은 운전 기록 {n}개"));
            ui.label("저장 없이 종료하면 목록에서 이 기록들이 사라집니다. CSV에는 시간과 핸들, 페달 입력값이 저장됩니다.");
            ui.add_space(10.);
            let save = self.rig.recordings.is_local() && ui.button("모두 이 PC에 보관하고 종료").clicked();
            let leave = ui.button("저장 없이 종료").clicked();
            if save || leave {
                self.rig.confirm_close = false;
                if save && let Err(e) = self.rig.recordings.keep_all() {
                    self.fail(format!("남은 운전 기록을 저장하지 못해 종료하지 않았습니다.\n{e}"));
                } else {
                    self.rig.exit_confirmed = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            } else if ui.button("돌아가기").clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.rig.confirm_close = false;
            }
        });
    }
    fn driver_controls(&mut self, ui: &mut Ui) {
        group(ui, "시험에 적용 중인 운전 기록");
        let d = self.setup.lab.driver.as_ref().unwrap();
        let end = recording_limit(d, self.draft.step_us);
        let duration = d.samples.last().map_or(0., |s| s.time_s);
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
        if self.rig.details[2] {
            let d = Arc::make_mut(&mut self.setup).lab.driver.as_mut().unwrap();
            let before = (d.steer_scale_deg, d.max_brake_nm, d.rear_brake_ratio);
            field(ui, "최대 앞바퀴 각", &mut d.steer_scale_deg, 0.2, "°", 2);
            field(ui, "최대 제동", &mut d.max_brake_nm, 10., "N m", 0);
            field(ui, "뒤/앞 제동비", &mut d.rear_brake_ratio, 0.01, "", 2);
            note(
                ui,
                "바퀴당 제동 토크입니다. 세부 배율은 시험 JSON에 저장합니다.",
            );
            if before != (d.steer_scale_deg, d.max_brake_nm, d.rear_brake_ratio) {
                self.lab_changed();
            }
        }
        if action(
            ui,
            "save-active-driver",
            "적용한 입력을 새 CSV로 저장",
            self.load_files,
        ) && let Some(path) = new_csv()
            && let Some(d) = &self.setup.lab.driver
        {
            let result = session::write_driver(&path, d);
            self.report_export(result);
        }
        if action(ui, "clear-driver", "운전 기록 적용 해제", true) {
            if let Some(d) = Arc::make_mut(&mut self.setup).lab.driver.take() {
                self.rig.recordings.put_back(d, true);
            }
            self.lab_changed();
            self.note("적용을 해제했습니다. 목록에서 다시 적용할 수 있습니다.");
        }
    }
    fn record_controls(&mut self, ui: &mut Ui, d: &Driver) {
        let end = recording_limit(d, self.draft.step_us);
        let valid =
            self.draft.params.design.is_some() && self.setup.lab.world.acc.is_none() && end > 0;
        let limit = end.min(self.draft.duration_us);
        let applied = self.setup.lab.driver.as_ref() == Some(d);
        if applied {
            message(ui, "이 기록을 시험에 적용했습니다.");
        } else if end == 0 {
            message(ui, "계산 간격보다 긴 기록이 필요합니다.");
        } else if self.setup.lab.world.acc.is_some() {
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
            let old = Arc::make_mut(&mut self.setup).lab.driver.replace(d.clone());
            if let Some(old) = old {
                self.rig.recordings.put_back(old, false);
            }
            self.lab_changed();
            self.tab = Tab::Lab;
        }
        if action(ui, "export-driver", "새 CSV로 내보내기", self.load_files)
            && let Some(path) = new_csv()
        {
            let result = self.rig.recordings.export(&path);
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

fn new_csv() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name("driver.csv")
        .save_file()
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
