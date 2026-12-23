//! Equipment that can be edited without replacing a driving scenario.
use crate::{app::Workbench, lab_panel, wheel::WheelPanel, work::Setup};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};
use vms_lab::experiment::Lab;
use vms_runner::full::Case;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Saved {
    pub setup: Setup,
    pub wheel: vms_wheel::Settings,
    pub details: [bool; 3],
    pub suspended: Option<Lab>,
}

pub struct Cockpit {
    pub dirty: bool,
    pub checked: Option<Case>,
    pub problem: Option<(String, String)>,
    pub fresh: bool,
    pub original: Arc<Setup>,
    pub suspended: Option<Lab>,
    pub panel: lab_panel::Panel,
    pub wheel: WheelPanel,
    pub recordings: crate::wheel::Shelf,
}

impl Cockpit {
    pub fn new(saved: &Saved, folder: Option<PathBuf>) -> Self {
        let recordings = crate::wheel::Shelf::new(folder);
        let wheel = WheelPanel::new(
            recordings
                .calibration()
                .unwrap_or_else(|| saved.wheel.clone()),
        );
        Self {
            dirty: false,
            checked: None,
            problem: None,
            fresh: false,
            original: Arc::default(),
            suspended: saved.suspended.clone(),
            panel: lab_panel::Panel::default(),
            wheel,
            recordings,
        }
    }
    pub fn snapshot(&self, setup: &Setup, details: [bool; 3]) -> Saved {
        // An explicit session save includes the driver, automatic preferences
        // never duplicate a recording (including one paused for a sweep).
        let mut setup = setup.clone();
        setup.lab.driver = None;
        let mut suspended = self.suspended.clone();
        if let Some(lab) = suspended.as_mut() {
            lab.driver = None;
        }
        Saved {
            setup,
            wheel: self.wheel.settings().clone(),
            details,
            suspended: suspended.filter(|lab| lab != &Lab::default()),
        }
    }
    pub fn reset_for_input(&mut self, dirty: bool) {
        self.dirty = dirty;
        self.checked = None;
        self.fresh = false;
        self.problem = None;
        self.suspended = None;
        self.panel = lab_panel::Panel::default();
    }
    pub fn invalidate(&mut self) {
        // Retain the pre-edit case until the inspector has detected changed fields.
        self.fresh = false;
    }
}

pub fn lab_issue(raw: &str) -> &'static str {
    if raw.starts_with("follow_route and") {
        "운전 기록과 도로 따라가기 중 한 가지 조향만 사용하세요."
    } else if raw.starts_with("follow_route") || raw.starts_with("map/") {
        "지도와 장애물에서 도로, 출발점과 진행 방향을 확인하세요."
    } else if raw.starts_with("ecu/") {
        "차량 컴퓨터에서 주기와 지연을 계산 간격의 배수로 맞추세요. 마감 시간은 주기 이하여야 합니다."
    } else if raw.starts_with("driver and") {
        "ACC와 운전 기록 중 하나만 켜세요. 두 입력 모두 가속과 제동을 제어합니다."
    } else if raw.contains("ends before") {
        "시험 시간이 운전 기록보다 깁니다. 핸들과 페달에서 기록 길이에 맞출 수 있습니다."
    } else if raw.contains("vehicle/design") {
        "운전 기록을 쓰려면 차량 그림을 눌러 동력원이 있는 차종을 선택하세요."
    } else if raw.starts_with("driver") {
        "운전 기록의 시간, 조향과 제동 범위를 확인하세요."
    } else if raw.contains("memory") || raw.contains("bytes") {
        "기록이 너무 큽니다. 센서 수나 시험 시간을 줄여 주세요."
    } else {
        "주행 환경에서 센서와 주변 차량 설정을 확인하세요."
    }
}

impl Workbench {
    pub fn open_garage(&mut self) {
        if !self.busy() {
            self.playing = false;
            self.garage
                .open(&self.draft.params, self.setup.vehicle_label.as_deref());
        }
    }
    pub fn garage_window(&mut self, ctx: &Context) {
        if let Some((params, name)) = self.garage.show(ctx) {
            self.use_vehicle(params, name);
        }
    }
}
