//! Native workbench shell. An edited draft never relabels a completed trace.
use crate::charts::Signal;
use crate::{
    Args,
    exit::Exit,
    scene::{Scene, View},
    studio::{self, Panel, Studio},
    theme::*,
    work::{self, Job, Output, Request, Run, Search, SweepConfig, dialogs},
    workspace::paths::Paths,
};
use eframe::egui::*;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use vms_compute::Backend;
use vms_runner::full::scenarios;
pub use vms_runner::full::scenarios::ALL as PRESETS;
use vms_runner::{self as runner, full::Case};
use vms_vehicle::Track;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Signals,
    Wheels,
    Batch,
    Compare,
    Log,
    Lab,
    Map,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Experiment,
    Vehicle,
    Controls,
    Batch,
    World,
    Computer,
    Wheel,
    Map,
}
pub struct Workbench {
    pub rig: crate::cockpit::Cockpit,
    pub map_editor: crate::map_editor::Editor,
    pub from_history: bool,
    pub garage: crate::garage::Garage,
    pub movie: crate::movie::Movie,
    pub(crate) replay_map: crate::map_editor::Replay,
    pub draft: Case,
    pub setup: Arc<work::Setup>,
    pub initial: Case,
    pub run: Run,
    pub pinned: Option<Box<Run>>,
    pub studio: Studio,
    pub config: SweepConfig,
    pub results: Option<Box<Search>>,
    pub root: PathBuf,
    pub tab: Tab,
    pub section: Section,
    pub time: f64,
    pub rate: f64,
    pub playing: bool,
    pub looping: bool,
    pub error: Option<String>,
    pub log: VecDeque<String>,
    pub job: Option<Job>,
    pub history: Vec<(String, String)>,
    pub adapter: String,
    pub selected_preset: Option<usize>,
    pub load_files: bool,
    pub show_help: bool,
    pub(crate) scene: Scene,
    pub(crate) view: View,
    last_frame: Instant,
    first_frame: bool,
    pub(crate) exit: Exit,
    message: String,
    dragging_since: Option<Instant>,
    pub(crate) pose_pending: bool,
    requested_run: Option<Section>,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub fn preset(i: usize) -> Case {
    scenarios::apply(&PRESETS[i], &studio::base()).expect("verified built-in test")
}
fn view_name(v: View) -> &'static str {
    match v {
        View::Orbit => "사선",
        View::Side => "측면",
        View::Top => "위쪽",
        View::Chase => "추적",
    }
}
pub fn backend_name(v: Backend) -> &'static str {
    match v {
        Backend::Cpu => "CPU  f64",
        Backend::Gpu => "GPU  f32",
        Backend::Auto => "자동",
    }
}
pub fn phase_name(p: &str) -> &str {
    match p {
        "grid" => "입력 조합 검사",
        "pilot_gpu" => "GPU 예비 측정",
        "pilot_cpu" => "CPU 예비 측정",
        "cpu" => "CPU 병렬 계산",
        "gpu" => "GPU 병렬 계산",
        "adapter" => "GPU 준비",
        "recheck" => "CPU 재검산",
        "save" => "실행 및 기록",
        "preview" => "미리 계산",
        "load" => "기록 불러오기",
        _ => p,
    }
}
impl Workbench {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        args: &Args,
        paths: Paths,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let root = std::path::absolute(&args.runs_dir)?;
        let mut studio = Studio::new(paths.settings);
        let mut selected_preset = None;
        let mut restored = false;
        let mut config = SweepConfig::default();
        let mut pending = None;
        let mut open_case =
            |case: Case, setup: Arc<work::Setup>, auto: bool| -> runner::Result<Run> {
                // A capture of a moving scene explicitly requests an unsaved result.
                let capture = args.capture.is_some()
                    && !matches!(args.exercise.as_deref(), Some("run" | "cpu" | "gpu"));
                if !args.staged && (args.preview || auto || capture) {
                    Run::preview_with(case, setup)
                } else {
                    let pose = Run::initial_pose(case, &setup)?;
                    pending = Some(setup);
                    Ok(pose)
                }
            };
        let loaded = (|| -> runner::Result<Run> {
            if let Some(id) = &args.run_id {
                return Run::load(&root, id);
            }
            if let Some(path) = args.case.as_ref().or(args.case_path.as_ref()) {
                let (case, setup) = work::read_input(path)?;
                return open_case(case, setup, false);
            }
            if let Some((case, index, stored)) = studio.load() {
                if let Ok(run) = open_case(
                    case,
                    Arc::new(std::mem::take(&mut studio.preferences.setup)),
                    studio.auto_preview,
                ) {
                    selected_preset = Some(index);
                    config = stored;
                    restored = true;
                    return Ok(run);
                }
                studio.discard_invalid();
            }
            let (case, index) = studio::startup(args)?;
            selected_preset = Some(index);
            open_case(case, Arc::default(), false)
        })();
        let (run, error) = match loaded {
            Ok(r) => (r, None),
            Err(e) if args.capture.is_some() || args.exercise.is_some() => return Err(e.into()),
            Err(e) => {
                selected_preset = None;
                (
                    Run::initial_pose(Case::default(), &work::Setup::default())?,
                    Some(format!("입력을 열지 못해 기본 시험을 표시합니다. {e}")),
                )
            }
        };
        studio.auto_preview = !args.staged && (args.preview || studio.auto_preview);
        let setup = pending.unwrap_or_else(|| run.setup());
        let mut scene = Scene::new(cc);
        scene.prepare(&run.case, &run.samples);
        scene.set_map(setup.lab.map.as_ref());
        if args.view == "road" {
            if run.case.profile().is_none() {
                return Err("노면 그래프는 좌우 노면 표를 쓰는 시험에서 볼 수 있습니다.".into());
            }
            studio.profile_plot = true;
        }
        let view = match args.view.as_str() {
            "side" => View::Side,
            "top" => View::Top,
            "chase" => View::Chase,
            "auto" if setup.lab.target_count() > 0 || setup.lab.map.is_some() => View::Chase,
            _ => View::Orbit,
        };
        scene.set_view(view);
        let tab = match args.tab.as_str() {
            "wheels" => Tab::Wheels,
            "compare" => Tab::Compare,
            "log" => Tab::Log,
            "batch" => Tab::Batch,
            "map" if setup.lab.map.is_some() => Tab::Map,
            "map" => return Err("지도 탭을 보려면 지도를 포함한 시험 세션을 여세요.".into()),
            "lab" => Tab::Lab,
            "auto" if setup.active() => Tab::Lab,
            _ => Tab::Signals,
        };
        let adapter = cc
            .wgpu_render_state
            .as_ref()
            .map(|s| s.adapter.get_info().name)
            .unwrap_or_else(|| "GPU".to_owned());
        let draft = run.case.clone();
        let initial = match selected_preset {
            Some(i) if restored => scenarios::apply(&PRESETS[i], &draft)?,
            _ => draft.clone(),
        };
        let mut app = Self {
            adapter,
            setup,
            from_history: run.run_id.is_some(),
            map_editor: Default::default(),
            rig: crate::cockpit::Cockpit::new(&studio.preferences, paths.wheel),
            garage: crate::garage::Garage::new(paths.garage),
            replay_map: Default::default(),
            movie: crate::movie::Movie::new(args.movie, args.view == "auto"),
            scene,
            run,
            initial,
            pinned: None,
            studio,
            draft,
            root: root.clone(),
            error,
            tab,
            view,
            log: VecDeque::new(),
            config,
            results: None,
            section: if tab == Tab::Batch {
                Section::Batch
            } else {
                Section::Experiment
            },
            time: 0.,
            rate: 1.,
            playing: false,
            looping: false,
            first_frame: true,
            exit: Exit::Open,
            last_frame: Instant::now(),
            dragging_since: None,
            pose_pending: false,
            requested_run: None,
            message: String::new(),
            selected_preset,
            show_help: false,
            load_files: args.capture.is_none(),
            history: if args.capture.is_none() || args.run_id.is_some() {
                work::recent(&root)
            } else {
                Vec::new()
            },
            job: None,
        };
        app.rig.original = Arc::clone(&app.setup);
        app.time = if app.has_trace() && args.time.is_finite() {
            args.time.clamp(0., app.duration())
        } else {
            0.
        };
        match args.panel.as_deref() {
            Some("vehicles") => app.studio.panel = Some(Panel::Vehicles),
            Some("scenarios") => app.studio.panel = Some(Panel::Scenarios),
            Some("details") => app.studio.detail[0] = true,
            Some("vehicle") => app.section = Section::Vehicle,
            Some("tire") => {
                app.section = Section::Vehicle;
                app.studio.detail[Section::Vehicle as usize] = true;
                let focus = if app.draft.params.tire.is_some() {
                    "focus-tire"
                } else {
                    "focus-details"
                };
                cc.egui_ctx
                    .data_mut(|d| d.insert_temp(Id::new(focus), true));
            }
            Some("world" | "sensors") => {
                app.section = Section::World;
                app.rig.details[0] = args.panel.as_deref() == Some("sensors");
            }
            Some("map" | "map-editor") => {
                app.section = Section::Map;
                if args.panel.as_deref() == Some("map-editor") {
                    app.map_editor.open_editor();
                }
            }
            Some("sensor-editor") => {
                app.section = Section::World;
                app.rig.panel.open_editor();
            }
            Some("computer") => app.section = Section::Computer,
            Some("wheel") => app.section = Section::Wheel,
            Some("garage") => app.open_garage(),
            Some("aero") => {
                app.section = Section::Vehicle;
                app.studio.detail[1] = true;
                cc.egui_ctx
                    .data_mut(|d| d.insert_temp(Id::new("focus-aero"), true));
            }
            Some("controls") => app.section = Section::Controls,
            Some("solver") => app.studio.panel = Some(Panel::Solver),
            _ => {}
        }
        if args.panel.as_deref() == Some("details") {
            cc.egui_ctx
                .data_mut(|d| d.insert_temp(Id::new("focus-details"), true));
        }
        app.note(if app.run.run_id.is_some() {
            "실행 기록 검증 완료"
        } else if restored {
            "마지막 시험 조건을 불러왔습니다."
        } else if app.studio.invalid {
            app.studio.recovery_message()
        } else {
            "조건을 고르고 시험 실행(F5)을 누르면 초기 상태부터 계산하고 기록합니다."
        });
        app.warn_refinement(app.run.refinement_limited);
        if args.exercise.as_deref() == Some("compare") {
            app.compare_solver(&cc.egui_ctx);
        } else if let Some(ex) = &args.exercise {
            let request = if ex == "run" {
                Request::Persist
            } else {
                app.config.options.backend = if ex == "gpu" {
                    Backend::Gpu
                } else {
                    Backend::Cpu
                };
                app.section = Section::Batch;
                Request::Sweep(app.config.clone())
            };
            app.start(&cc.egui_ctx, request);
        }
        Ok(app)
    }

    pub fn calculated(&self) -> bool {
        self.has_trace() && !self.rig.dirty && self.draft == self.run.case
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn duration(&self) -> f64 {
        self.run.case.duration_us as f64 * 1e-6
    }
    pub fn tick(&self) -> usize {
        ((self.time * 1e6 / self.run.case.step_us as f64).round() as usize)
            .min(self.run.samples.len() - 1)
    }
    fn warn_refinement(&mut self, limited: bool) {
        if limited {
            self.note(
                "접촉 계산이 분할 한계에 도달했습니다. 시간 간격을 줄여 하중을 다시 확인하세요.",
            );
        }
    }
    pub fn note(&mut self, s: impl Into<String>) {
        self.message = s.into();
        self.log.push_front(self.message.clone());
        self.log.truncate(80);
    }
    pub fn fail(&mut self, e: impl ToString) {
        let message = e.to_string();
        self.note(message.clone());
        self.error = Some(message);
    }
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
    fn submit_run(&mut self, ctx: &Context) {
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
            if self.draft.method != "ros2w" {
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
    fn ready_to_run(&mut self) -> bool {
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
    pub fn recommended_signals(&self) -> [Signal; 2] {
        let case = &self.run.case;
        if let Some(channels) = Signal::for_scenario(case) {
            return channels;
        }
        let c = &case.input;
        if c.controls.brake_nm > 0.
            || c.controls.front_drive_nm != 0.
            || c.controls.rear_drive_nm != 0.
            || c.controls.program.is_some_and(|p| p.pedal > 0.)
        {
            [Signal::Longitudinal, Signal::Speed]
        } else if c.controls.front_steer_deg != 0. || c.controls.rear_steer_deg != 0. {
            [Signal::Lateral, Signal::YawRate]
        } else if c.road.track == Track::Both && self.run.case.terrain.is_none() {
            [Signal::Vertical, Signal::Pitch]
        } else {
            [Signal::Vertical, Signal::Roll]
        }
    }
    pub fn set_draft(&mut self, ctx: &Context, new: Case, preset_id: Option<usize>) {
        if self.busy() {
            return;
        }
        // An internal batch drill-down must not discard the paused single-run lab.
        let same_suite = Arc::clone(&self.setup);
        self.apply_input(ctx, new, preset_id, same_suite);
    }
    pub(crate) fn apply_input(
        &mut self,
        ctx: &Context,
        new: Case,
        preset_id: Option<usize>,
        setup: Arc<work::Setup>,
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
        if Arc::ptr_eq(&self.setup, &setup) {
            self.rig.original = setup;
            self.rig.dirty = !self.run.matches_setup(&self.setup);
            self.rig.checked = None;
            self.rig.invalidate();
            self.map_editor.reset();
        } else {
            self.replace_setup(setup);
        }
        self.studio.named_error = None;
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
    pub fn edited(&mut self) {
        self.playing = false;
        if self.rig.dirty || self.run.case != self.draft || self.studio.named_error.is_some() {
            self.detach_trace();
        }
        self.error = None;
        // Debounce expensive scene rebuilds. Manual edits never integrate the model.
        self.rig.invalidate();
        self.dragging_since = Some(Instant::now());
    }
    pub fn open(&mut self, ctx: &Context) {
        if self.busy() || !self.load_files {
            return;
        }
        if let Some(p) = dialogs::open_json() {
            match work::read_input(&p) {
                Ok((c, setup)) => {
                    self.apply_input(ctx, c, None, setup);
                }
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn save(&mut self) {
        if !self.ready_to_run() {
            return;
        }
        if let Some(p) = dialogs::save_as(&format!("{}.vms.json", self.draft.case_id), "json") {
            match work::save_input(&self.draft, &self.setup, &p) {
                Ok(()) => self.note(format!("입력 저장 완료  {}", p.display())),
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn current_search(&self) -> Option<&Search> {
        self.results.as_deref().filter(|result| {
            !self.setup.active() && result.case_input == self.draft && result.config == self.config
        })
    }
    pub fn restore_search(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        if let Some(search) = &self.results {
            let case = search.case_input.clone();
            if self.setup.active() {
                self.note("주행 환경을 해제한 뒤 이전 배치 조건을 복원하세요.");
                return;
            }
            self.config = search.config.clone();
            if self.run.case != case || self.draft != case {
                self.set_draft(ctx, case, self.studio.search_preset);
            }
            self.section = Section::Batch;
            self.tab = Tab::Batch;
        }
    }
    pub fn export(&mut self) {
        if self.busy() {
            self.note("계산이 끝나면 결과를 내보낼 수 있습니다.");
            return;
        }
        if self.tab == Tab::Batch {
            let Some(result) = self.current_search() else {
                self.note("현재 조건의 배치 결과가 없습니다. 실행하거나 이전 조건을 복원하세요.");
                return;
            };
            if let Some(p) = dialogs::save_as("sweep.json", "json") {
                let saved = result
                    .grid
                    .response(&result.report, None)
                    .and_then(|v| runner::write_new(&p, v.to_string().as_bytes()));
                match saved {
                    Ok(()) => self.note(format!("배치 결과 저장 완료  {}", p.display())),
                    Err(e) => self.fail(e),
                }
            }
        } else if !self.calculated() {
            self.note("입력이 바뀌었습니다. 새 조건으로 시험을 실행한 뒤 CSV를 내보내세요.");
        } else if let Some(id) = self.run.run_id.as_ref() {
            if let Some(p) = dialogs::save_as(&format!("{}.csv", self.run.case.case_id), "csv") {
                match work::export_signals(&self.root, id, &p) {
                    Ok(_) => self.note(format!("원본 신호 저장 완료  {}", p.display())),
                    Err(e) => self.fail(e),
                }
            }
        } else {
            self.fail("미리 계산한 결과입니다. 시험 실행으로 기록을 만든 뒤 CSV를 내보내세요.");
        }
    }
    pub fn copy_cli(&mut self, ctx: &Context) {
        if !self.ready_to_run() {
            return;
        }
        let command = if self.section == Section::Batch {
            if self.setup.active() {
                self.fail("주행 환경을 사용하는 시험에서는 개별 실행 명령을 복사하세요.");
                return;
            }
            if self.draft.method != "ros2w" {
                self.fail("여러 조건을 비교하려면 ‘빠른 계산’으로 변경하세요.");
                return;
            }
            self.config.cli(&self.draft)
        } else if self.setup.is_session() {
            "lab -".into()
        } else {
            "run -".into()
        };
        let exe = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(|d| d.join("vms.exe")))
            .unwrap_or_else(|| PathBuf::from("vms.exe"));
        let shell_quote = |s: &str| format!("'{}'", s.replace(char::from(39), "''"));
        let content = if command == "lab -" {
            let session = vms_lab::session::Session {
                case: self.draft.clone(),
                lab: self.setup.lab.clone(),
                vehicle_label: self.setup.vehicle_label.clone(),
            };
            let data = match session.encode() {
                Ok(data) => data,
                Err(e) => {
                    self.fail(e);
                    return;
                }
            };
            String::from_utf8(data).expect("JSON is UTF-8")
        } else {
            self.draft.to_json().to_string()
        };
        // Preserve non-ASCII labels even in Windows PowerShell 5.1.
        let arg = shell_quote(&content);
        let root = shell_quote(&self.root.to_string_lossy());
        let exe = shell_quote(&exe.to_string_lossy());
        ctx.copy_text(format!(
            "& {{ $OutputEncoding = [Text.UTF8Encoding]::new($false); {arg} | & {exe} {command} --runs-dir {root} --json }}"
        ));
        self.note("현재 설정을 포함한 PowerShell 명령을 복사했습니다.");
    }
    fn process(&mut self, ctx: &Context) {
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
                        let traffic = |r: &Run| {
                            r.experiment.as_ref().is_some_and(|e| {
                                e.setup.lab.target_count() > 0 || e.setup.lab.map.is_some()
                            })
                        };
                        if self.movie.auto_camera && traffic(&self.run) != traffic(&run) {
                            self.view = if traffic(&run) {
                                View::Chase
                            } else {
                                View::Orbit
                            };
                            self.scene.set_view(self.view);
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
                            backend_name(report.backend),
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
    /// A question, a picker or an editor is open. Shortcuts and automatic previews wait for it.
    pub(crate) fn input_taken(&self) -> bool {
        self.exit == Exit::Asking
            || self.studio.panel.is_some()
            || self.garage.is_open()
            || self.map_editor.editor_open()
            || self.rig.panel.editor_open()
    }
    pub fn toggle_play(&mut self) {
        if !self.has_trace() {
            self.note("시험 실행(F5) 후 재생할 수 있습니다.");
            return;
        }
        if self.time >= self.duration() {
            self.time = 0.;
        }
        self.playing = !self.playing;
    }
    pub fn advance(&mut self, direction: i32) {
        self.playing = false;
        let idx = (self.tick() as i32 + direction).clamp(0, self.run.samples.len() as i32 - 1);
        self.time = self.run.samples[idx as usize].time_s;
    }
    pub fn show(&mut self, ctx: &Context) {
        self.process(ctx);
        self.poll_wheel(ctx);
        self.poll_exit(ctx);
        self.refresh_validation();
        self.movie_keys(ctx);
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let s = ui.max_rect();
                let (w, h) = (s.width(), s.height());
                if self.movie.expanded {
                    self.show_movie(ui, s);
                    return;
                }
                let left = (w * 0.158).clamp(176., 250.);
                let right = (w * 0.221).clamp(280., 352.);
                let top = 58.;
                let foot = 29.;
                let body = h - top - foot;
                let signals = (body * 0.491).clamp(244., 626.).min(body - 274.);
                let center = w - left - right;
                let scene_h = body - signals - 49.;
                let p = ui.painter().clone();
                let header = rect(0., 0., w, top);
                let footer = rect(0., h - foot, w, foot);
                let presets = rect(0., top, left, body);
                let settings = rect(w - right, top, right, body);
                let stage = rect(left, top, center, scene_h);
                let timeline = rect(left, stage.bottom(), center, 49.);
                let analysis = rect(left, timeline.bottom(), center, signals);
                for a in [header, presets, settings, timeline] {
                    box_fill(&p, a, PANEL);
                }
                box_fill(&p, footer, RAISED);
                self.header(ui, header);
                self.sidebar(ui, presets);
                if self.section != Section::World {
                    self.rig.panel.hide_editor();
                }
                if self.section != Section::Map {
                    self.map_editor.hide_editor();
                }
                self.inspector(ui, settings);
                self.viewport(ui, stage);
                self.transport(ui, timeline);
                self.analysis(ui, analysis);
                self.footer(ui, footer);
                for x in [left, w - right] {
                    line(&p, pos2(x, top), pos2(x, h - foot), BORDER);
                }
                for y in [top, h - foot] {
                    line(&p, pos2(0., y), pos2(w, y), BORDER);
                }
            });
        self.pickers(ctx);
        self.garage_window(ctx);
        self.confirm_exit(ctx);
        self.submit_run(ctx);
        if let Some(message) = self.error.clone() {
            let mut open = true;
            Window::new("처리할 수 없는 요청")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(480.)
                .show(ctx, |ui| {
                    ui.label(RichText::new(message).color(BAD));
                    ui.label("이미 저장한 시험 기록은 그대로 유지됩니다.");
                });
            if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.error = None;
            }
        }
        if self.show_help {
            Window::new("사용 안내").open(&mut self.show_help).collapsible(false).resizable(false)
                .default_width(470.).show(ctx,|ui|{
                    for s in ["① 전체 시나리오에서 궁금한 시험을 검색하세요. 속도와 시간은 유지됩니다.","② 차량 그림을 눌러 차종을 고르고 승차감을 바꿔 보세요.","③ 시험 실행(F5)으로 새로 계산한 뒤 재생하세요. 내 차량 보관함은 Ctrl+G로 엽니다.","④ 비교 탭에 기준을 남긴 뒤 설정을 바꿔 차이를 확인하세요.","세부 설정에서 수치를 클릭하거나 좌우로 끌어 바꿀 수 있습니다.","장면을 끌어 회전하고 마우스 휠로 거리를 바꿉니다.","영상 확대(F11)에서 시야각, 강수와 센서 표시를 바꿉니다. Esc로 돌아옵니다.","주행 환경에서 주변 차량과 센서를 고른 뒤 실험 탭에서 결과를 확인하세요.","차량 컴퓨터는 제어 주기와 지연을 모사합니다. 핸들과 페달은 보정 후 기록을 적용하세요.","그래프나 시간 막대를 끌면 같은 시각으로 이동합니다.",
                    "Space 재생/정지    ← → 한 단계    Home / End 처음과 끝","Ctrl+O 입력 열기    Ctrl+S 새 이름으로 저장    F5 시험 실행",
                    "단일 시험은 CPU f64로 기록합니다. 배치에서는 GPU 후보를 CPU로 재검산합니다.",
                    "합성 차량과 미리 정한 운전 입력을 사용합니다. 실차 정확도는 검증하지 않았습니다."]{ui.label(s);}
                });
        }
    }
    pub(crate) fn viewport(&mut self, ui: &mut Ui, r: Rect) {
        if self.pose_pending {
            let caption = if self.rig.problem.is_some() || self.studio.named_error.is_some() {
                "입력값을 확인하면 출발 위치를 표시합니다."
            } else {
                "출발 위치를 준비하고 있습니다."
            };
            label(
                &ui.painter_at(r),
                r.center(),
                Align2::CENTER_CENTER,
                caption,
                bold(15.),
                SOFT,
            );
            return;
        }
        self.stage_scene();
        let profile = self.run.case.profile().is_some();
        let can_draw = self.scene.can_show_profile();
        if self.has_trace() && profile && (self.studio.profile_plot || !can_draw) {
            self.road_graphs(ui, r);
            if self.calculated() {
                let area = rect(r.right() - 170., r.top() + 5., 150., 28.);
                if can_draw {
                    if button(ui, "back-to-road", area, "3D 주행 보기", false, true).clicked() {
                        self.studio.profile_plot = false;
                    }
                } else {
                    label(
                        ui.painter(),
                        area.center(),
                        Align2::CENTER_CENTER,
                        "좌우 노면 그래프 전용",
                        bold(12.5),
                        SOFT,
                    );
                    ui.interact(area, Id::new("profile-explanation"), Sense::hover())
                        .on_hover_text("네 바퀴가 밟은 높이를 한 표면으로 그리기 어려워 바퀴별 높이를 표시합니다.");
                }
            }
            return;
        }
        let s = self.run.samples[self.tick()];
        let mut child = ui.new_child(UiBuilder::new().id_salt("scene").max_rect(r));
        child.set_clip_rect(r);
        if self.scene.show(&mut child, r, &self.run.case, &s) && !self.busy() {
            self.studio.panel = Some(Panel::Vehicles);
        }
        let p = ui.painter_at(r);
        let dark = Color32::from_black_alpha(166);
        let map = if self.has_trace() {
            self.run
                .experiment
                .as_ref()
                .and_then(|e| e.setup.lab.map.as_ref())
        } else {
            self.setup.lab.map.as_ref()
        };
        let copyright_height = if map.is_some_and(|m| m.osm.is_some()) {
            19.
        } else {
            0.
        };
        let osm_visible = copyright_height > 0.;
        let strip = rect(r.left() + 15., r.top() + 14., 204., 31.);
        p.rect_filled(strip, 5., dark);
        for (i, v) in [View::Orbit, View::Side, View::Top, View::Chase]
            .into_iter()
            .enumerate()
        {
            let hit = rect(
                strip.left() + 3. + i as f32 * 50.,
                strip.top() + 3.,
                48.,
                25.,
            );
            let response = click(ui, ("view", i), hit);
            if self.view == v || response.hovered() {
                p.rect_filled(hit, 3., if self.view == v { ACTIVE } else { RAISED });
            }
            label(
                &p,
                hit.center(),
                Align2::CENTER_CENTER,
                view_name(v),
                bold(12.5),
                if self.view == v { MINT } else { WHITE },
            );
            if response.clicked() {
                self.movie.auto_camera = false;
                self.view = v;
                self.scene.set_view(v);
            }
        }
        let a = rect(r.right() - 46., r.top() + 14., 31., 31.);
        p.rect_filled(a, 5., dark);
        if icon_button(ui, "camera-reset", a, Icon::Reset, "카메라 초기화", false).clicked() {
            self.scene.set_view(self.view);
        }
        self.movie_button(ui, r, a);
        if self.has_trace()
            && profile
            && (!self.movie.expanded || r.width() > 835.)
            && button(
                ui,
                "plot-road",
                rect(
                    a.left() - if self.movie.expanded { 126. } else { 234. },
                    a.top(),
                    118.,
                    31.,
                ),
                "노면 높이 보기",
                false,
                true,
            )
            .clicked()
        {
            self.studio.profile_plot = true;
        }
        let strip = rect(
            r.left(),
            r.bottom() - 80. - copyright_height,
            r.width(),
            80. + copyright_height,
        );
        let mut mesh = Mesh::default();
        for (pos, c) in [
            (strip.left_top(), Color32::TRANSPARENT),
            (strip.right_top(), Color32::TRANSPARENT),
            (strip.left_bottom(), Color32::from_black_alpha(176)),
            (strip.right_bottom(), Color32::from_black_alpha(176)),
        ] {
            mesh.colored_vertex(pos, c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        p.add(Shape::mesh(mesh));
        if osm_visible {
            let by = rect(r.right() - 202., r.bottom() - 21., 192., 18.);
            p.rect_filled(by, 3., dark);
            label(
                &p,
                by.center(),
                Align2::CENTER_CENTER,
                "© OpenStreetMap contributors",
                font(11.5),
                WHITE,
            );
            if ui
                .interact(by, Id::new("osm-copyright"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(vms_lab::map::OSM_ATTRIBUTION)
                .clicked()
            {
                ui.ctx()
                    .open_url(OpenUrl::new_tab("https://www.openstreetmap.org/copyright"));
            }
        }
        let speed = s.state[14].hypot(s.state[15]) * 3.6;
        let txt = p.text(
            r.left_bottom() + vec2(21., -28.),
            Align2::LEFT_CENTER,
            format!("{speed:.1}"),
            bold(32.),
            WHITE,
        );
        label(
            &p,
            pos2(txt.right() + 7., txt.center().y + 6.),
            Align2::LEFT_CENTER,
            "km/h",
            bold(14.),
            WHITE,
        );
        let road = &self.run.case.input.road;
        let name = if road.height_m == 0. {
            "평탄로"
        } else {
            match road.track {
                Track::Both => "양쪽",
                Track::Left => "왼쪽",
                Track::Right => "오른쪽",
            }
        };
        let detail = if profile {
            format!(
                "앞바퀴 노면    왼쪽 {:.1}    오른쪽 {:.1} mm",
                s.obs.road_m[0] * 1000.,
                s.obs.road_m[1] * 1000.
            )
        } else if road.height_m == 0. {
            format!("{}    |    요각  {:.1}°", name, s.state[5].to_degrees())
        } else {
            format!(
                "{} {}    |    {:.0} mm",
                name,
                if road.height_m > 0. {
                    "방지턱"
                } else {
                    "오목한 노면"
                },
                road.height_m * 1000.
            )
        };
        label(
            &p,
            r.right_bottom() - vec2(21., 24. + copyright_height),
            Align2::RIGHT_CENTER,
            detail,
            bold(14.),
            WHITE,
        );
        self.scene_status(&p, r, copyright_height);
        if self.scene.schematic_road || self.scene.schematic_grip {
            let a = rect(r.left() + 16., r.top() + 86., 235., 26.);
            p.rect_filled(a, 4., dark);
            label(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                "바퀴 궤적이 겹쳐 경계는 참고용",
                bold(13.),
                WHITE,
            );
        }
        if !self.calculated() {
            let a = rect(r.left() + 16., r.top() + 54., 178., 26.);
            p.rect_filled(a, 4., dark);
            label(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                if self.has_trace() {
                    "변경 전 계산 결과 표시 중"
                } else {
                    "출발 전  •  계산 대기"
                },
                bold(13.),
                WHITE,
            );
        }
    }
    fn footer(&self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let clean = self.calculated();
        let status = if !self.has_trace() {
            "계산 대기"
        } else if !clean {
            "입력 편집"
        } else if self.from_history {
            "기록 재생"
        } else if self.run.run_id.is_some() {
            "실행 완료"
        } else {
            "미리 계산"
        };
        p.circle_filled(
            pos2(17., r.center().y),
            3.5,
            if clean { MINT } else { BLUE },
        );
        label(
            &p,
            pos2(29., r.center().y),
            Align2::LEFT_CENTER,
            status,
            bold(12.),
            if clean { MINT } else { BLUE },
        );
        let text = if let Some(task) = &self.job
            && let Ok(a) = task.progress.lock()
        {
            format!(
                "{}    {:.0}%",
                phase_name(a.phase),
                a.done as f64 * 100. / a.total.max(1) as f64
            )
        } else {
            self.message.clone()
        };
        let clip = ui.painter_at(rect(112., r.top(), r.width() - 560., r.height()));
        label(
            &clip,
            pos2(115., r.center().y),
            Align2::LEFT_CENTER,
            text,
            font(12.),
            SOFT,
        );
        let detail = format!(
            "{}    /    {:.3} ms    /    {} steps      |      VMS {}",
            studio::method_name(&self.draft.method),
            self.draft.step_us as f64 / 1000.,
            self.draft.ticks(),
            runner::APP_VERSION
        );
        label(
            &p,
            r.right_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            detail,
            font(12.),
            SOFT,
        );
    }
}
