//! From an input to a result: requests, the running job and what its end changes on the screen.
//! Nothing outside of `app` starts a job.
use super::*;

#[cfg(test)]
mod tests;

impl Workbench {
    pub(super) fn can_request_run(&self) -> bool {
        !matches!(self.exit, Exit::Leaving { .. })
            && self.requested_run.is_none()
            && self.job.as_ref().is_none_or(|job| job.preview)
    }

    // Wait until the inspector has committed its focused numeric field. When an
    // unsaved preview is already running, drain it before starting the real run.
    pub(crate) fn request_run(&mut self, ctx: &Context, section: Section) {
        if !self.can_request_run() {
            return;
        }
        self.requested_run = Some(section);
        self.playing = false;
        if let Some(job) = &self.job {
            job.stop();
        }
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        ctx.request_repaint();
    }

    pub(super) fn submit_run(&mut self, ctx: &Context) {
        match self.exit {
            Exit::Open => {}
            Exit::Asking => return,
            Exit::Leaving { .. } => {
                self.requested_run = None;
                return;
            }
        }
        if !self.busy()
            && let Some(section) = self.requested_run.take()
        {
            self.start(
                ctx,
                if section == Section::Batch {
                    Request::Sweep(self.config.clone())
                } else {
                    Request::Persist
                },
            );
        }
    }

    /// Several conditions at once, with the ranges of the batch page.
    pub(crate) fn start_sweep(&mut self, ctx: &Context) {
        self.start(ctx, Request::Sweep(self.config.clone()));
    }

    /// The one place where a calculation begins. Pages and results call `request_run`,
    /// `start_sweep` or a function that changes the test.
    pub(crate) fn start(&mut self, ctx: &Context, request: Request) {
        if self.busy() {
            return;
        }
        self.error = None;
        if matches!(request, Request::Load(_)) {
            self.save_preferences();
        } else {
            if self.draft != self.run.case
                || self.equipment.dirty
                || self.choices.named_error.is_some()
            {
                self.detach_trace();
            }
            if !self.ready_to_run() {
                return;
            }
            if self.pose_pending {
                self.prepare_pose(ctx);
            }
        }
        self.playing = false;
        self.dragging_since = None;
        if matches!(request, Request::Sweep(_)) {
            if self.setup.active() {
                self.fail("지도, 주변 차량, 센서, 제어기 또는 운전 기록이 있는 시험은 CPU 단일 실행을 사용하세요.");
                return;
            }
            if self.draft.method != Method::Ros2w {
                self.fail("여러 조건을 비교하려면 계산 방법을 ‘빠른 계산’으로 변경하세요.");
                return;
            }
            self.tab = Tab::Batch;
        }
        self.close_editors(None);
        self.choices.loading_record = matches!(request, Request::Load(_));
        match Job::start(
            ctx,
            &self.root,
            self.draft.clone(),
            Arc::clone(&self.setup),
            request,
        ) {
            Ok(job) => self.job = Some(job),
            Err(e) => self.fail(e),
        }
        ctx.request_repaint();
    }

    // A failed procedural road rebuild must not run or export the old road
    // with the new speed, time step or seed.
    pub(super) fn ready_to_run(&mut self) -> bool {
        if let Some(error) = self.choices.named_error.clone() {
            self.fail(error);
            return false;
        }
        self.refresh_validation();
        if let Some((hint, raw)) = &self.equipment.problem {
            self.fail(format!("{hint}\n{raw}"));
            return false;
        }
        true
    }

    /// Takes over the result of a finished job. A sweep gives way to slow frames and to the pointer.
    pub(super) fn poll_job(&mut self, ctx: &Context, dt: f64) {
        let Some(job) = &self.job else {
            return;
        };
        if !self.first_frame && job.batch {
            job.pressure.store(
                dt > 0.055 || ctx.input(|i| i.pointer.any_down()),
                Ordering::Relaxed,
            );
        }
        if let Some(out) = job.poll() {
            let superseded = job.preview && self.requested_run.is_some();
            let outdated = !self.choices.loading_record && !job.answers(&self.draft, &self.setup);
            self.job = None;
            match out {
                _ if superseded => self.note("미리보기를 종료하고 새 시험을 시작합니다."),
                Err(e) if e.starts_with("CANCELLED") => self.note("시험을 취소했습니다."),
                Err(e) => self.fail(e),
                Ok(Output::Simulation { run, history }) => {
                    if let Some(history) = history {
                        self.history.renew(history);
                    }
                    if outdated {
                        self.note("입력이 바뀌어 이전 조건의 결과를 표시하지 않았습니다.");
                        self.edited();
                    } else {
                        self.show_run(*run);
                    }
                }
                Ok(Output::Search(result)) => self.show_search(result),
            }
        }
        ctx.request_repaint_after(Duration::from_millis(25));
    }

    fn show_run(&mut self, run: Run) {
        let suitable = |r: &Run| {
            let trace = r.experiment.as_ref();
            trace.map_or(View::Orbit, |e| startup::automatic_view(&e.setup.lab))
        };
        let view = suitable(&run);
        if self.movie.auto_camera && suitable(&self.run) != view {
            self.view = view;
            self.scene.set_view(view);
        }
        if run.experiment.as_ref().is_some_and(|e| e.setup.active())
            && self
                .run
                .experiment
                .as_ref()
                .is_none_or(|e| !e.setup.active())
            && self.tab == Tab::Signals
        {
            self.tab = Tab::Lab;
        }
        self.from_history = self.choices.loading_record;
        self.replay_map = Default::default();
        self.run = run;
        self.pose_pending = false;
        if self.from_history {
            self.replace_setup(self.run.setup());
        } else {
            self.setup = self.run.setup();
            self.equipment.dirty = false;
            self.equipment.invalidate();
        }
        self.scene.prepare(&self.run.case, &self.run.samples);
        self.scene.set_map(self.setup.lab.map.as_ref());
        self.draft = self.run.case.clone();
        if self.choices.loading_record {
            self.choices.loading_record = false;
            self.choices.named_error = None;
            self.selected_preset = None;
            self.initial = self.run.case.clone();
        }
        self.time = self.time.min(self.duration());
        if let Some(id) = &self.run.run_id {
            let source = if self.from_history {
                "기록 불러오기"
            } else {
                "새 시험 완료"
            };
            self.note(format!(
                "{source} · Space로 재생   {}단계   {id}",
                self.run.case.ticks()
            ));
        } else {
            self.note(format!(
                "미리 계산 완료 · 임시 결과 · Space로 재생    {}    {}개 표본",
                self.run.case.case_id,
                self.run.samples.len()
            ));
        }
        // The refinement limit is one of the warnings of an experiment.
        match self.run.experiment.clone() {
            Some(trace) => {
                for &warning in &trace.warnings {
                    self.note(messages::warning(warning));
                }
            }
            None => self.warn_refinement(self.run.refinement_limited),
        }
    }

    fn show_search(&mut self, result: Box<Search>) {
        let report = &result.report;
        self.note(format!(
            "{}    {}개 조건    {:.1} ms    {}",
            names::backend(report.backend),
            report.cases,
            report.timings.elapsed_ms,
            report.reason
        ));
        self.warn_refinement(
            report.results.iter().any(|m| m.intervals_at_limit != 0)
                || report
                    .cpu_rechecks
                    .iter()
                    .any(|c| c.cpu_f64.intervals_at_limit != 0),
        );
        self.choices.search_preset = self.selected_preset;
        self.results = Some(result);
        self.tab = Tab::Batch;
    }

    /// Prepares or calculates an edited input as soon as the user pauses.
    pub(super) fn follow_edits(&mut self, ctx: &Context) {
        let Some(start) = self.dragging_since else {
            return;
        };
        if !self.busy()
            && self.requested_run.is_none()
            && (!self.choices.auto_preview || self.may_preview())
            && !ctx.wants_keyboard_input()
            && !ctx.input(|i| i.pointer.any_down())
            && start.elapsed() > Duration::from_millis(180)
        {
            self.dragging_since = None;
            self.refresh_validation();
            if !self.calculated()
                && self.equipment.problem.is_none()
                && self.choices.named_error.is_none()
            {
                self.stage_or_preview(ctx);
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    /// A new job would keep a closing window open.
    fn may_preview(&self) -> bool {
        self.exit == Exit::Open && !self.input_taken()
    }

    pub(super) fn warn_refinement(&mut self, limited: bool) {
        if limited {
            self.note(messages::REFINEMENT_LIMIT);
        }
    }

    pub fn compare_solver(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        if let Some(problem) = self.choices.named_error.clone() {
            self.fail(problem);
            return;
        }
        if !self.calculated() {
            self.note("현재 조건으로 계산을 마친 뒤 비교하세요.");
            return;
        }
        let mut other = self.run.case.clone();
        let method = match other.method {
            Method::Ros2w => Method::Rk4,
            Method::Rk4 => Method::Ros2w,
        };
        other.method = method;
        if let Err(e) = other.validate() {
            self.fail(format!(
                "이 조건에서는 두 계산 방법을 비교할 수 없습니다. {}\n{}",
                messages::issue(&other, &e),
                e
            ));
            return;
        }
        self.pinned = Some(Box::new(self.run.clone()));
        self.draft = other;
        self.tab = Tab::Compare;
        self.section = Section::Experiment;
        self.choices.panel = None;
        self.start(ctx, Request::Preview);
    }

    pub(super) fn stage_or_preview(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        self.detach_trace();
        self.refresh_validation();
        if self.choices.named_error.is_some() || self.equipment.problem.is_some() {
            return;
        }
        if self.choices.auto_preview {
            self.start(ctx, Request::Preview);
        } else {
            self.prepare_pose(ctx);
        }
    }

    fn prepare_pose(&mut self, ctx: &Context) {
        match Run::initial_pose(self.draft.clone(), &self.setup) {
            Ok(pose) => {
                self.run = pose;
                self.pose_pending = false;
                self.time = 0.;
                self.from_history = false;
                self.playing = false;
                self.choices.profile_plot = false;
                self.scene.prepare(&self.run.case, &self.run.samples);
                self.scene.set_map(self.setup.lab.map.as_ref());
                self.note("설정 완료 · 단일 시험을 실행하면 새 결과를 기록합니다.");
                ctx.request_repaint();
            }
            Err(e) => self.fail(e),
        }
    }

    /// Retire the old display immediately, even if a partial edit is invalid.
    /// Keep saved files and an explicitly pinned comparison independent.
    pub(super) fn detach_trace(&mut self) {
        self.pose_pending = true;
        self.replay_map = Default::default();
        self.playing = false;
        self.from_history = false;
        self.run.run_id = None;
        self.run.experiment = None;
        self.run.samples = Arc::new(self.run.samples[..1].to_vec());
        self.run.refinement_limited = false;
        self.scene.set_actors(&[]);
        self.scene.set_sensor(None);
        // No scene is drawn while pose_pending. Leave the GPU geometry cached
        // until prepare_pose or the completed trace supplies the updated map.
    }
}
