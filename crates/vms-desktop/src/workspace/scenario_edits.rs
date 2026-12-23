//! The common vehicle and clock of the built-in tests, and what the user changed in each of them.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vms_runner::{
    self as runner,
    full::{
        Case,
        scenarios::{self, ALL},
    },
};
use vms_vehicle::{
    Controls, Params, Road, VehicleKind,
    catalog::{self, Design},
};

pub fn base() -> Case {
    Case {
        params: Design::standard(VehicleKind::Sedan).params(),
        duration_us: 6_000_000,
        ..Case::default()
    }
}

/// The kernel stores this multiplier with the tire data. For a driver, grip
/// belongs to the road, so choosing a vehicle must not reset or flag it.
pub fn vehicle_edits(design: Design, current: &Params) -> Vec<&'static str> {
    let mut base = design.params();
    base.mu = current.mu;
    if current.aero.is_some() {
        base.aero = Some(design.aero());
    }
    catalog::edited_fields(&base, current)
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Edits {
    road: Option<Road>,
    controls: Option<Controls>,
}

/// By the id of the test, as in the settings file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScenarioEdits(BTreeMap<String, Edits>);

impl ScenarioEdits {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every edited test is one of the built-in ones.
    pub(super) fn is_known(&self) -> bool {
        self.0.keys().all(|key| scenarios::find(key).is_some())
    }

    pub fn remember(&mut self, selected: Option<usize>, draft: &Case, initial: &Case) {
        let Some(i) = selected else { return };
        let e = Edits {
            road: (draft.terrain.is_none() && draft.input.road != initial.input.road)
                .then_some(draft.input.road),
            controls: (draft.input.controls != initial.input.controls)
                .then_some(draft.input.controls),
        };
        if e == Edits::default() {
            self.0.remove(ALL[i].id);
        } else {
            self.0.insert(ALL[i].id.to_owned(), e);
        }
    }

    /// Returns both the current scenario's untouched baseline and the edited case.
    pub fn resolve(&self, i: usize, common: &Case) -> runner::Result<(Case, Case)> {
        let initial = scenarios::apply(&ALL[i], common)?;
        let mut next = initial.clone();
        if let Some(e) = self.0.get(ALL[i].id) {
            if next.terrain.is_none()
                && let Some(r) = e.road
            {
                next.input.road = r;
            }
            if let Some(c) = e.controls {
                next.input.controls = c;
            }
        }
        Ok((initial, next))
    }
}
