//! Equipment that can be edited without replacing a driving scenario.
use crate::{Args, app::Workbench, lab_panel, studio, wheel::WheelPanel, work::Setup};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};
use vms_lab::experiment::Lab;
use vms_runner::full::Case;

#[cfg(test)]
mod tests;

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
    fresh: bool,
    pub details: [bool; 3],
    pub original: Arc<Setup>,
    pub suspended: Option<Lab>,
    pub panel: lab_panel::Panel,
    pub wheel: WheelPanel,
    pub recordings: crate::wheel::Shelf,
}

impl Cockpit {
    pub fn new(saved: &Saved, args: &Args) -> Self {
        let recordings =
            crate::wheel::Shelf::new(garage_path(args).map(|path| path.with_file_name("wheel")));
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
            details: saved.details,
            original: Arc::default(),
            suspended: saved.suspended.clone(),
            panel: lab_panel::Panel::default(),
            wheel,
            recordings,
        }
    }
    pub fn snapshot(&self, setup: &Setup) -> Saved {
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
            details: self.details,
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

pub fn garage_path(args: &Args) -> Option<PathBuf> {
    if args.fresh || args.capture.is_some() || args.exercise.is_some() {
        return None;
    }
    args.user_folder().map(|dir| dir.join("garage"))
}

/// Only settings saved by an earlier version hold both. The map page stays open for them.
const MAP_BESIDE_PAUSED: &str = "잠시 꺼 둔 실험 설정과 별도로 만든 지도가 함께 있습니다. ‘지도와 장애물’에서 필요한 지도를 저장하고 ‘지도 제거’를 누른 뒤 다시 켜세요.";

fn lab_issue(raw: &str) -> &'static str {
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
    /// Call before replacing a session. The current calibration and any
    /// per-session steering and brake scaling are independent of the input file.
    fn return_recordings(&mut self) {
        for lab in std::iter::once(&self.setup.lab).chain(self.rig.suspended.iter()) {
            if let Some(driver) = &lab.driver {
                self.rig.recordings.put_back(driver.clone(), false);
            }
        }
    }

    /// The one way to exchange the whole experiment, for a file, a record or a reset. The page of
    /// resets returns to it later.
    pub(crate) fn replace_setup(&mut self, setup: Arc<Setup>) {
        self.return_recordings();
        self.setup = setup;
        self.rig.original = Arc::clone(&self.setup);
        self.rig
            .reset_for_input(!self.run.matches_setup(&self.setup));
        self.map_editor.reset();
    }

    /// Compare large trajectories once per edit, never per drawing frame.
    pub fn lab_changed(&mut self) {
        self.rig.dirty = !self.run.matches_setup(&self.setup);
        self.edited();
    }
    pub fn refresh_validation(&mut self) {
        if self.rig.fresh && self.rig.checked.as_ref() == Some(&self.draft) {
            return;
        }
        self.rig.problem = if let Err(e) = self.draft.validate() {
            Some((studio::issue(&self.draft, &e), e.to_string()))
        } else if self.setup.active() {
            self.setup
                .lab
                .validate(&self.draft)
                .err()
                .map(|e| (lab_issue(&e).to_owned(), e))
        } else {
            None
        };
        self.rig.checked = Some(self.draft.clone());
        self.rig.fresh = true;
    }
    /// Nothing may be added to the experiment while it is paused, or it could not come back.
    pub(crate) fn paused(&self) -> bool {
        self.rig.suspended.is_some() && !self.setup.active()
    }
    pub fn suspend_lab(&mut self) {
        if self.busy() || !self.setup.active() {
            return;
        }
        if self.rig.suspended.is_some() {
            self.fail(MAP_BESIDE_PAUSED);
        } else {
            self.rig.suspended = Some(std::mem::take(&mut Arc::make_mut(&mut self.setup).lab));
            self.map_editor.reset();
            self.lab_changed();
            self.note("배치용으로 주행 환경, 차량 컴퓨터와 운전 기록을 잠시 껐습니다.");
        }
    }
    pub fn resume_lab(&mut self) {
        if self.busy() || self.rig.suspended.is_none() {
            return;
        }
        if self.setup.active() {
            self.fail(MAP_BESIDE_PAUSED);
        } else if let Some(lab) = self.rig.suspended.take() {
            Arc::make_mut(&mut self.setup).lab = lab;
            self.map_editor.reset();
            self.lab_changed();
            self.note("기존 단일 시험 설정을 복원했습니다.");
        }
    }
    pub fn clear_vehicle_name(&mut self) {
        if self.setup.vehicle_label.is_some() {
            Arc::make_mut(&mut self.setup).vehicle_label = None;
            self.lab_changed();
        }
    }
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
    pub(crate) fn use_vehicle(&mut self, mut params: vms_vehicle::Params, name: String) {
        if self.busy() {
            self.fail("계산이 끝나면 보관함에서 다시 선택해 주세요.");
            return;
        }
        params.mu = self.draft.params.mu;
        let mut next = self.draft.clone();
        next.params = params;
        if let Err(e) = next.validate() {
            self.fail(format!("{}\n{}", studio::issue(&next, &e), e));
            return;
        }
        if let Err(e) = self.setup.lab.validate(&next) {
            self.fail(format!("{}\n{}", lab_issue(&e), e));
            return;
        }
        self.studio.panel = None;
        self.draft = next;
        Arc::make_mut(&mut self.setup).vehicle_label = Some(name);
        self.rebuild();
        self.lab_changed();
    }
}
