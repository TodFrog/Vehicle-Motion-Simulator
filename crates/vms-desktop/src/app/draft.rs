//! Every change of the input as a whole: another test, vehicle, file or experiment. The pages edit
//! single values of the draft, which the inspector notices by itself. The setup is private to
//! `app`: outside of it only `change_lab` and the two editors change it.
use super::{sidebar::QUICK, *};
use crate::{
    map_editor,
    workspace::messages::{issue, lab_issue},
    world_editor,
};
use vms_lab::experiment::Lab;
use vms_runner::full::{MAX_TICKS, scenarios::Scenario};
use vms_vehicle::{
    Controls, Input, Params, Road,
    catalog::{self, Design},
};

/// Only settings saved by an earlier version hold both. The map page stays open for them.
const MAP_BESIDE_PAUSED: &str = "잠시 꺼 둔 실험 설정과 별도로 만든 지도가 함께 있습니다. ‘지도와 장애물’에서 필요한 지도를 저장하고 ‘지도 제거’를 누른 뒤 다시 켜세요.";

#[cfg(test)]
mod tests;

/// What the road and the commands of a built-in test are made from.
fn basis(case: &Case) -> (&Params, f64, u32, u32, u64) {
    // Every field by name, so that a new one cannot be left out.
    let Case {
        params,
        input:
            Input {
                speed_kmh,
                road: _,
                controls: _,
            },
        step_us,
        duration_us,
        seed,
        case_id: _,
        method: _,
        terrain: _,
    } = case;
    (params, *speed_kmh, *step_us, *duration_us, *seed)
}

impl Workbench {
    pub fn active_scenario(&self) -> Option<&'static Scenario> {
        self.selected_preset.map(|i| &PRESETS[i])
    }

    pub(super) fn remember_scenario(&mut self) {
        self.choices
            .edits
            .remember(self.selected_preset, &self.draft, &self.initial);
    }

    pub fn select_scenario(&mut self, ctx: &Context, index: usize) {
        if self.busy() {
            return;
        }
        self.remember_scenario();
        match self.choices.edits.resolve(index, &self.draft) {
            Ok((initial, next)) => {
                self.initial = initial;
                self.draft = next;
                self.selected_preset = Some(index);
                if !QUICK.contains(&PRESETS[index].id) {
                    self.choices.last_custom = Some(index);
                }
                self.choices.panel = None;
                self.choices.named_error = None;
                self.playing = false;
                self.error = None;
                self.time = 0.;
                self.detach_trace();
                if self.draft.validate().is_ok() {
                    self.stage_or_preview(ctx);
                } else {
                    self.note("설정은 유지했습니다. 입력 확인에서 조건을 조정하세요.");
                }
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn set_draft(&mut self, ctx: &Context, new: Case, preset_id: Option<usize>) {
        if self.busy() {
            return;
        }
        let same_name = self.setup.vehicle_label.clone();
        self.apply_batch_case(ctx, new, preset_id, same_name);
    }

    /// An internal batch drill-down must not discard the paused single-run lab.
    fn apply_batch_case(
        &mut self,
        ctx: &Context,
        new: Case,
        preset_id: Option<usize>,
        vehicle_label: Option<String>,
    ) {
        self.replace_input(ctx, new, preset_id, |app| {
            Arc::make_mut(&mut app.setup).vehicle_label = vehicle_label;
            app.equipment.original = Arc::clone(&app.setup);
            app.equipment.dirty = !app.run.matches_setup(&app.setup);
            app.equipment.checked = None;
            app.equipment.invalidate();
            app.map_editor.reset();
        });
    }

    pub(crate) fn apply_input(
        &mut self,
        ctx: &Context,
        new: Case,
        preset_id: Option<usize>,
        setup: Arc<work::Setup>,
    ) {
        self.replace_input(ctx, new, preset_id, |app| app.replace_setup(setup));
    }

    /// `enter_setup` puts the experiment and the name of the vehicle in place.
    fn replace_input(
        &mut self,
        ctx: &Context,
        new: Case,
        preset_id: Option<usize>,
        enter_setup: impl FnOnce(&mut Self),
    ) {
        // Everything that can fail comes before the first change.
        let initial = match preset_id.map(|i| scenarios::apply(&PRESETS[i], &new)) {
            Some(Ok(initial)) => initial,
            Some(Err(e)) => {
                self.fail(e);
                return;
            }
            None => new.clone(),
        };
        self.remember_scenario();
        self.save_preferences();
        enter_setup(self);
        self.choices.named_error = None;
        self.initial = initial;
        self.draft = new;
        self.selected_preset = preset_id;
        let flat = self.draft.profile().is_none() && self.draft.input.road.height_m == 0.;
        self.time = 0.;
        self.tab = Tab::Signals;
        self.section = if flat {
            Section::Controls
        } else {
            Section::Experiment
        };
        self.stage_or_preview(ctx);
    }

    /// Call before replacing a session. The current calibration and any
    /// per-session steering and brake scaling are independent of the input file.
    fn return_recordings(&mut self) {
        for lab in std::iter::once(&self.setup.lab).chain(self.equipment.suspended.iter()) {
            if let Some(driver) = &lab.driver {
                self.equipment.recordings.put_back(driver.clone(), false);
            }
        }
    }

    /// The one way to exchange the whole experiment, for a file, a record or a reset. The page of
    /// resets returns to it later.
    pub(crate) fn replace_setup(&mut self, setup: Arc<work::Setup>) {
        self.return_recordings();
        self.setup = setup;
        self.equipment.original = Arc::clone(&self.setup);
        self.equipment
            .reset_for_input(!self.run.matches_setup(&self.setup));
        self.map_editor.reset();
    }

    /// The test as the file or the record brought it.
    pub(crate) fn reopen_input(&mut self) {
        self.draft = self.initial.clone();
        self.replace_setup(self.equipment.original.clone());
    }

    /// The first test with nothing kept from the edits. Saved files and earlier runs stay.
    pub(crate) fn start_over(&mut self, ctx: &Context) {
        self.choices.reset_edits();
        self.replace_setup(Default::default());
        self.selected_preset = None;
        self.choices.panel = None;
        self.draft = scenario_edits::base();
        self.config = SweepConfig::default();
        self.section = Section::Experiment;
        self.tab = Tab::Signals;
        self.select_scenario(ctx, 0);
    }

    pub fn edited(&mut self) {
        self.playing = false;
        if self.equipment.dirty || self.run.case != self.draft || self.choices.named_error.is_some()
        {
            self.detach_trace();
        }
        self.error = None;
        // Debounce expensive scene rebuilds. Manual edits never integrate the model.
        self.equipment.invalidate();
        self.dragging_since = Some(Instant::now());
    }

    pub(super) fn apply_edit(&mut self, old: &Case) {
        let now = basis(&self.draft);
        if self.choices.named_error.is_none() && now == basis(&self.initial) {
            return;
        }
        if self.selected_preset.is_some() && basis(old) != now {
            // No generator is called with a non-finite speed, invalid geometry or zero step.
            self.rebuild();
        }
    }

    /// Update generated amplitudes only while the commands are automatic.
    pub fn rebuild(&mut self) {
        let Some(i) = self.selected_preset else {
            return;
        };
        self.remember_scenario();
        if !(1..=1_000).contains(&self.draft.step_us)
            || !(1..=MAX_TICKS).contains(&self.draft.ticks())
        {
            return;
        }
        let mut neutral = self.draft.input;
        neutral.road = Road {
            height_m: 0.,
            ..Default::default()
        };
        neutral.controls = Controls::default();
        if vms_vehicle::validate(&self.draft.params, &neutral, self.draft.step_us).is_err() {
            return;
        }
        match self.choices.edits.resolve(i, &self.draft) {
            Ok((initial, next)) => {
                self.initial = initial;
                self.draft = next;
                self.choices.named_error = None;
            }
            Err(e) => self.choices.named_error = Some(e.to_string()),
        }
    }

    pub fn setup(&self) -> &Arc<work::Setup> {
        &self.setup
    }

    /// Edits the experiment. The result, the check of the input and the preview follow.
    pub(crate) fn change_lab<T>(&mut self, change: impl FnOnce(&mut Lab) -> T) -> T {
        self.change_setup(|setup| change(&mut setup.lab))
    }

    fn change_setup<T>(&mut self, change: impl FnOnce(&mut work::Setup) -> T) -> T {
        let out = change(Arc::make_mut(&mut self.setup));
        self.setup_changed();
        out
    }

    /// Compare large trajectories once per edit, never per drawing frame.
    fn setup_changed(&mut self) {
        self.equipment.dirty = !self.run.matches_setup(&self.setup);
        self.edited();
    }

    /// The map page. Its editor changes the experiment while it is drawn.
    pub(crate) fn show_map_editor(&mut self, ui: &mut Ui) -> Option<map_editor::Action> {
        let lab = &mut Arc::make_mut(&mut self.setup).lab;
        let action = self
            .map_editor
            .show(ui, &mut lab.map, &mut lab.follow_route);
        if self.map_editor.changed {
            self.setup_changed();
        }
        action
    }

    /// The page of traffic, ACC and sensors, like `show_map_editor`.
    pub(crate) fn show_world_editor(&mut self, ui: &mut Ui) -> Option<world_editor::Action> {
        let panel = &mut self.equipment.world_editor;
        let action = panel.show(
            ui,
            &self.draft,
            &mut Arc::make_mut(&mut self.setup).lab.world,
            self.choices.open[Section::World],
        );
        if panel.changed {
            self.setup_changed();
        }
        action
    }

    pub(super) fn refresh_validation(&mut self) {
        self.equipment.check(&self.draft, &self.setup);
    }

    pub(crate) fn recommend(&mut self) {
        if let Some(s) = self.active_scenario() {
            self.draft.input.speed_kmh = s.speed_kmh;
            self.draft.duration_us = s.duration_us;
        }
    }

    pub fn choose_design(&mut self, mut next: Design, keep_edits: bool) {
        if self.busy() {
            return;
        }
        if next.variant.is_some() && next.check().is_err() {
            next.variant = None;
        }
        if let Err(e) = next.check() {
            self.fail(e);
            return;
        }
        let mut target = next.params();
        let current = &self.draft.params;
        target.aero = current.aero.map(|_| next.aero());
        let mut params = if let Some(old) = current.design
            && keep_edits
        {
            let mut source = old.params();
            source.aero = current.aero.map(|_| old.aero());
            catalog::rebase(&source, current, &target)
        } else {
            target
        };
        params.mu = current.mu;
        // The name stands for the values of a car, so it does not stay without them.
        let another = |d: Design| d.kind != next.kind || d.variant != next.variant;
        if !keep_edits || current.design.is_none_or(another) {
            self.clear_vehicle_name();
        }
        self.draft.params = params;
        self.choices.panel = None;
        self.rebuild();
        self.edited();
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
            self.fail(format!("{}\n{}", issue(&next, &e), e));
            return;
        }
        if let Err(e) = self.setup.lab.validate(&next) {
            self.fail(format!("{}\n{}", lab_issue(&e), e));
            return;
        }
        self.choices.panel = None;
        self.draft = next;
        self.rebuild();
        self.change_setup(|setup| setup.vehicle_label = Some(name));
    }

    fn clear_vehicle_name(&mut self) {
        if self.setup.vehicle_label.is_some() {
            self.change_setup(|setup| setup.vehicle_label = None);
        }
    }

    /// Nothing may be added to the experiment while it is paused, or it could not come back.
    pub(crate) fn paused(&self) -> bool {
        self.equipment.suspended.is_some() && !self.setup.active()
    }

    pub fn suspend_lab(&mut self) {
        if self.busy() || !self.setup.active() {
            return;
        }
        if self.equipment.suspended.is_some() {
            self.fail(MAP_BESIDE_PAUSED);
        } else {
            self.equipment.suspended = Some(self.change_lab(std::mem::take));
            self.map_editor.reset();
            self.note("배치용으로 주행 환경, 차량 컴퓨터와 운전 기록을 잠시 껐습니다.");
        }
    }

    pub fn resume_lab(&mut self) {
        if self.busy() || self.equipment.suspended.is_none() {
            return;
        }
        if self.setup.active() {
            self.fail(MAP_BESIDE_PAUSED);
        } else if let Some(lab) = self.equipment.suspended.take() {
            self.change_lab(|present| *present = lab);
            self.map_editor.reset();
            self.note("기존 단일 시험 설정을 복원했습니다.");
        }
    }

    pub fn restore_search(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        if let Some(search) = &self.results {
            let case = search.case_input.clone();
            let name = search.vehicle_label.clone();
            if self.setup.active() {
                self.note("주행 환경을 해제한 뒤 이전 배치 조건을 복원하세요.");
                return;
            }
            self.config = search.config.clone();
            if self.run.case != case || self.draft != case || self.setup.vehicle_label != name {
                self.apply_batch_case(ctx, case, self.choices.search_preset, name);
            }
            self.section = Section::Batch;
            self.tab = Tab::Batch;
        }
    }
}
