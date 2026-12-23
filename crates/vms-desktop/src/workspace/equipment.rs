//! Equipment that can be edited without replacing a driving scenario.
use crate::{lab_panel, wheel::WheelPanel, work::Setup};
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

pub struct Equipment {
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

impl Equipment {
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
