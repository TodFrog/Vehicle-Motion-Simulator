//! Equipment that can be edited without replacing a driving scenario.
use super::messages::{issue, lab_issue};
use crate::{wheel::WheelPanel, work::Setup, world_editor};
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
    /// The setup differs from the one of the shown run.
    pub dirty: bool,
    /// The case that was checked last, which is the one before the present edit.
    pub checked: Option<Case>,
    /// Advice and original message for an input that cannot be calculated.
    pub problem: Option<(String, String)>,
    fresh: bool,
    /// The setup of the opened file or record. The page of resets returns to it.
    pub original: Arc<Setup>,
    /// The experiment that is switched off for a sweep.
    pub suspended: Option<Lab>,
    pub world_editor: world_editor::Panel,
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
            world_editor: world_editor::Panel::default(),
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
        self.world_editor = world_editor::Panel::default();
    }
    pub fn invalidate(&mut self) {
        // Retain the pre-edit case until the inspector has detected changed fields.
        self.fresh = false;
    }
    /// Finds out what is wrong with the input, once per edit and not per drawing frame.
    pub fn check(&mut self, draft: &Case, setup: &Setup) {
        if self.fresh && self.checked.as_ref() == Some(draft) {
            return;
        }
        self.problem = if let Err(e) = draft.validate() {
            Some((issue(draft, &e), e.to_string()))
        } else if setup.active() {
            setup
                .lab
                .validate(draft)
                .err()
                .map(|e| (lab_issue(&e).to_owned(), e))
        } else {
            None
        };
        self.checked = Some(draft.clone());
        self.fresh = true;
    }
}
