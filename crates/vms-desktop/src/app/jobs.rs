//! From an input to a result: requests, the running job and what its end changes on the screen.
//! Nothing outside of `app` starts a job.
use super::*;

#[cfg(test)]
mod tests;

impl Workbench {
    pub(crate) fn can_request_run(&self) -> bool {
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

    pub fn start(&mut self, ctx: &Context, request: Request) {
        if self.busy() {
            return;
        }
        self.error = None;
        if matches!(request, Request::Load(_)) {
            self.save_preferences();
        } else {
            if self.draft != self.run.case || self.rig.dirty || self.studio.named_error.is_some() {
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
            if self.draft.solver() != Method::Ros2w {
                self.fail("여러 조건을 비교하려면 계산 방법을 ‘빠른 계산’으로 변경하세요.");
                return;
            }
            self.tab = Tab::Batch;
        }
        self.map_editor.hide_editor();
        self.rig.panel.hide_editor();
        self.studio.loading_record = matches!(request, Request::Load(_));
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
        if let Some(error) = self.studio.named_error.clone() {
            self.fail(error);
            return false;
        }
        self.refresh_validation();
        if let Some((hint, raw)) = &self.rig.problem {
            self.fail(format!("{hint}\n{raw}"));
            return false;
        }
        true
    }

    pub(super) fn process(&mut self, ctx: &Context) {
        let dt = self.last_frame.elapsed().as_secs_f64();
        self.last_frame = Instant::now();
        if let Some(job) = &self.job {
            if !self.first_frame && job.batch {
                job.pressure.store(
                    dt > 0.055 || ctx.input(|i| i.pointer.any_down()),
                    Ordering::Relaxed,
                );
            }
            if let Some(out) = job.poll() {
                let superseded = job.preview && self.requested_run.is_some();
                let outdated =
                    !self.studio.loading_record && !job.answers(&self.draft, &self.setup);
                self.job = None;
                match out {
                    _ if superseded => self.note("미리보기를 종료하고 새 시험을 시작합니다."),
                    Err(e) if e.starts_with("CANCELLED") => self.note("시험을 취소했습니다."),
                    Err(e) => self.fail(e),
                    Ok(Output::Simulation(run)) if outdated => {
                        if run.run_id.is_some() {
                            self.history = work::recent(&self.root);
                        }
                        self.note("입력이 바뀌어 이전 조건의 결과를 표시하지 않았습니다.");
                        self.edited();
                    }
                    Ok(Output::Simulation(run)) => {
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
                        self.from_history = self.studio.loading_record;
                        self.replay_map = Default::default();
                        self.run = *run;
                        self.pose_pending = false;
                        if self.from_history {
                            self.replace_setup(self.run.setup());
                        } else {
                            self.setup = self.run.setup();
                            self.rig.dirty = false;
                            self.rig.invalidate();
                        }
                        self.scene.prepare(&self.run.case, &self.run.samples);
                        self.scene.set_map(self.setup.lab.map.as_ref());
                        self.draft = self.run.case.clone();
                        if self.studio.loading_record {
                            self.studio.loading_record = false;
                            self.studio.named_error = None;
                            self.selected_preset = None;
                            self.initial = self.run.case.clone();
                        }
                        self.time = self.time.min(self.duration());
                        if let Some(id) = &self.run.run_id {
                            self.history = work::recent(&self.root);
                            let source = if self.from_history {
                                "기록 불러오기"
                            } else {
                                "새 시험 완료"
                            };
                            self.note(format!("{source}   {}단계   {id}", self.run.case.ticks()));
                        } else {
                            self.note(format!(
                                "미리 계산 완료    {}    {}개 표본",
                                self.run.case.case_id,
                                self.run.samples.len()
                            ));
                        }
                        if let Some(exp) = self.run.experiment.as_ref() {
                            for warning in exp.warnings.clone() {
                                self.note(warning);
                            }
                        }
                        self.warn_refinement(self.run.refinement_limited);
                    }
                    Ok(Output::Search(result)) => {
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
                        self.studio.search_preset = self.selected_preset;
                        self.results = Some(result);
                        self.tab = Tab::Batch;
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(25));
        }
        if let Some(start) = self.dragging_since {
            if !self.busy()
                && self.requested_run.is_none()
                && (!self.studio.auto_preview || self.may_preview())
                && !ctx.wants_keyboard_input()
                && !ctx.input(|i| i.pointer.any_down())
                && start.elapsed() > Duration::from_millis(180)
            {
                self.dragging_since = None;
                self.refresh_validation();
                if !self.calculated()
                    && self.rig.problem.is_none()
                    && self.studio.named_error.is_none()
                {
                    self.stage_or_preview(ctx);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
        self.first_frame = false;
        if !self.input_taken() && self.error.is_none() && !self.show_help {
            if ctx.input(|i| i.key_pressed(Key::F5)) {
                self.request_run(ctx, self.section);
            } else if !ctx.wants_keyboard_input() {
                if ctx.input(|i| i.key_pressed(Key::G) && i.modifiers.command) {
                    self.open_garage();
                }
                if ctx.input(|i| i.key_pressed(Key::Space)) {
                    self.toggle_play();
                }
                if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                    self.advance(-1);
                }
                if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                    self.advance(1);
                }
                if ctx.input(|i| i.key_pressed(Key::Home)) {
                    self.playing = false;
                    self.time = 0.;
                }
                if self.has_trace() && ctx.input(|i| i.key_pressed(Key::End)) {
                    self.playing = false;
                    self.time = self.duration();
                }
                if ctx.input(|i| i.key_pressed(Key::S) && i.modifiers.command) {
                    self.save();
                }
                if ctx.input(|i| i.key_pressed(Key::O) && i.modifiers.command) {
                    self.open(ctx);
                }
            }
        }
        if self.playing {
            self.time += dt.min(0.12) * self.rate;
            if self.time >= self.duration() {
                if self.looping {
                    self.time %= self.duration();
                } else {
                    self.time = self.duration();
                    self.playing = false;
                }
            }
            ctx.request_repaint();
        }
    }

    /// A new job would keep a closing window open.
    fn may_preview(&self) -> bool {
        self.exit == Exit::Open && !self.input_taken()
    }

    pub(super) fn warn_refinement(&mut self, limited: bool) {
        if limited {
            self.note(
                "접촉 계산이 분할 한계에 도달했습니다. 시간 간격을 줄여 하중을 다시 확인하세요.",
            );
        }
    }

    pub fn compare_solver(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        if let Some(problem) = self.studio.named_error.clone() {
            self.fail(problem);
            return;
        }
        if !self.calculated() {
            self.note("현재 조건으로 계산을 마친 뒤 비교하세요.");
            return;
        }
        let mut other = self.run.case.clone();
        let method = match other.solver() {
            Method::Ros2w => Method::Rk4,
            Method::Rk4 => Method::Ros2w,
        };
        other.method = method.id().into();
        if let Err(e) = other.validate() {
            self.fail(format!(
                "이 조건에서는 두 계산 방법을 비교할 수 없습니다. {}\n{}",
                studio::issue(&other, &e),
                e
            ));
            return;
        }
        self.pinned = Some(Box::new(self.run.clone()));
        self.draft = other;
        self.tab = Tab::Compare;
        self.section = Section::Experiment;
        self.studio.panel = None;
        self.start(ctx, Request::Preview);
    }

    pub(crate) fn stage_or_preview(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        self.detach_trace();
        self.refresh_validation();
        if self.studio.named_error.is_some() || self.rig.problem.is_some() {
            return;
        }
        if self.studio.auto_preview {
            self.start(ctx, Request::Preview);
        } else {
            self.prepare_pose(ctx);
        }
    }

    pub(crate) fn prepare_pose(&mut self, ctx: &Context) {
        match Run::initial_pose(self.draft.clone(), &self.setup) {
            Ok(pose) => {
                self.run = pose;
                self.pose_pending = false;
                self.time = 0.;
                self.from_history = false;
                self.playing = false;
                self.studio.profile_plot = false;
                self.scene.prepare(&self.run.case, &self.run.samples);
                self.scene.set_map(self.setup.lab.map.as_ref());
                self.note("설정 완료   시험 실행(F5)을 누르면 새로 계산합니다.");
                ctx.request_repaint();
            }
            Err(e) => self.fail(e),
        }
    }

    /// Retire the old display immediately, even if a partial edit is invalid.
    /// Keep saved files and an explicitly pinned comparison independent.
    pub(crate) fn detach_trace(&mut self) {
        self.pose_pending = true;
        self.replay_map = Default::default();
        self.playing = false;
        self.from_history = false;
        self.run.run_id = None;
        self.run.experiment = None;
        self.run.samples.truncate(1);
        self.run.refinement_limited = false;
        self.scene.set_actors(&[]);
        self.scene.set_sensor(None);
        // No scene is drawn while pose_pending. Leave the GPU geometry cached
        // until prepare_pose or the completed trace supplies the updated map.
    }
}
