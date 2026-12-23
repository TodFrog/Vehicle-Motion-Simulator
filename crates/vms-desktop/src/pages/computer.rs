//! The simulated controller: how often it sends commands and how late they arrive.
use super::Section;
use crate::{app::Workbench, ui::form::*};
use eframe::egui::*;
use std::sync::Arc;
use vms_lab::experiment::Ecu;

fn aligned(target_us: u32, step: u32) -> u32 {
    let step = step.clamp(1, 1000);
    ((target_us + step / 2) / step).max(1) * step
}

impl Workbench {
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
            if self.studio.open[Section::Computer] {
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
}
