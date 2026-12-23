//! Many conditions of one test in a grid of speed and damping.
use super::Section;
use crate::{app::Workbench, ui::form::*, work::Request};
use eframe::egui::*;
use vms_compute::{Backend, Budget};
use vms_vehicle::Method;

impl Workbench {
    pub(super) fn search(&mut self, ui: &mut Ui) {
        if self.setup.active() {
            group(ui, "단일 시험 사용 중");
            message(
                ui,
                "주변 차량, 센서, 차량 컴퓨터와 운전 기록은 단일 CPU 시험에서만 계산합니다. 배치로 바꾸려면 먼저 이 조건을 꺼 주세요.",
            );
            if action(ui, "suspend-lab", "실험 설정을 잠시 끄기", true) {
                self.suspend_lab();
            }
            return;
        }
        if self.equipment.suspended.is_some()
            && action(ui, "resume-lab-batch", "실험 설정 다시 켜기", true)
        {
            self.resume_lab();
            return;
        }
        group(ui, "비교할 조건");
        let nonlinear = self.draft.params.suspension.is_some();
        message(
            ui,
            "진입 속도와 현가장치의 움직임을 바꾸며 여러 시험을 한 번에 계산합니다.",
        );
        let s = &mut self.config;
        let mut n = if s.samples[0] == s.samples[1] {
            s.samples[0]
        } else {
            0
        };
        let old = n;
        choice(
            ui,
            "batch-size",
            &[(3, "간단히"), (8, "기본"), (32, "촘촘히")],
            &mut n,
        );
        if old != n {
            s.samples = [n; 2];
        }
        let count = u64::from(s.samples[0]) * u64::from(s.samples[1]);
        pair(
            ui,
            "시험 조합",
            &format!("{} × {} = {}개", s.samples[0], s.samples[1], count),
        );
        pair(
            ui,
            "진입 속도",
            &format!("{:.1} ~ {:.1} km/h", s.speed[0], s.speed[1]),
        );
        let value = if nonlinear { s.scale } else { s.damping };
        if nonlinear {
            pair(
                ui,
                "앞뒤 감쇠",
                &format!("{:.2} ~ {:.2}배", value[0], value[1]),
            );
            note(
                ui,
                "1배가 현재 차량입니다. 배율이 클수록 현가장치가 움직일 때 저항이 큽니다.",
            );
        } else {
            pair(
                ui,
                "감쇠계수",
                &format!("{:.0} ~ {:.0} N s/m", value[0], value[1]),
            );
        }
        note(
            ui,
            "조향과 제동 명령은 고정합니다. 상하 가속도가 작은 순서로 정렬합니다.",
        );
        group(ui, "계산 장치");
        choice(
            ui,
            "backend",
            &[
                (Backend::Auto, "자동"),
                (Backend::Cpu, "CPU"),
                (Backend::Gpu, "GPU"),
            ],
            &mut s.options.backend,
        );
        note(
            ui,
            match s.options.backend {
                Backend::Auto => {
                    "작은 시험은 CPU로, 큰 시험은 두 장치의 처리 시간을 재서 선택합니다."
                }
                Backend::Cpu => "한 번에 여러 조건을 CPU로 계산합니다.",
                Backend::Gpu => "GPU로 후보를 고르고 CPU로 다시 확인합니다.",
            },
        );
        group(ui, "작업 우선순위");
        choice(
            ui,
            "budget",
            &[
                (Budget::Background, "다른 작업"),
                (Budget::Balanced, "균형"),
                (Budget::Throughput, "계산 속도"),
            ],
            &mut s.options.budget,
        );
        if details(ui, &mut self.studio.open[Section::Batch]) {
            for (i, name, vals, unit, step, dec) in [
                (0, "진입 속도", &mut s.speed, "km/h", 0.5, 1),
                if nonlinear {
                    (1, "감쇠 배율", &mut s.scale, "배", 0.01, 3)
                } else {
                    (1, "감쇠계수", &mut s.damping, "N s/m", 10., 1)
                },
            ] {
                group(ui, name);
                field(ui, "최솟값", &mut vals[0], step, unit, dec);
                field(ui, "최댓값", &mut vals[1], step, unit, dec);
                field(ui, "조건 수", &mut s.samples[i], 1., "개", 0);
            }
        }
        if self.draft.solver() != Method::Ros2w {
            note(ui, "여러 조건 비교는 빠른 계산을 사용합니다.");
            if action(ui, "switch-fast", "빠른 계산으로 바꾸기", true) {
                self.draft.method = Method::Ros2w.id().into();
            }
            return;
        }
        let ok = s.samples.iter().all(|&v| v >= 2)
            && count <= 65_536
            && s.speed[0] <= s.speed[1]
            && value[0] <= value[1]
            && count.saturating_mul(u64::from(self.draft.ticks())) <= 500_000_000;
        if !ok {
            note(
                ui,
                "최솟값과 최댓값을 확인하세요. 각 축은 2개 이상, 전체는 65,536개와 5억 계산 단계 이내여야 합니다.",
            );
        }
        if action(ui, "start-sweep", "여러 조건 계산하기", ok) {
            let ctx = ui.ctx().clone();
            self.start(&ctx, Request::Sweep(self.config.clone()));
        }
    }
}
