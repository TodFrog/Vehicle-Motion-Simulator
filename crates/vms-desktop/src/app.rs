//! Native workbench shell. An edited draft never relabels a completed trace.
use crate::charts::Signal;
use crate::{
    Args,
    scene::{Scene, View},
    theme::*,
    work::{self, Job, Output, Request, Run, Search, SweepConfig},
};
use eframe::egui::*;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use vms_compute::Backend;
use vms_runner::{
    self as runner,
    full::{self, Case},
};
use vms_vehicle::Track;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Signals,
    Wheels,
    Batch,
    Log,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Experiment,
    Vehicle,
    Controls,
    Batch,
}
pub struct Workbench {
    pub draft: Case,
    pub initial: Case,
    pub run: Run,
    pub config: SweepConfig,
    pub results: Option<Box<Search>>,
    pub root: PathBuf,
    pub tab: Tab,
    pub section: Section,
    pub signals: [Signal; 2],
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
    scene: Scene,
    view: View,
    last_frame: Instant,
    first_frame: bool,
    closing: bool,
    message: String,
    dragging_since: Option<Instant>,
}

pub const PRESETS: [&str; 5] = [
    "양쪽 방지턱",
    "왼쪽 방지턱",
    "오른쪽 방지턱",
    "4륜 조향 선회",
    "직선 제동",
];
pub fn preset(i: usize) -> Case {
    // Embed the exact CLI examples so that opening a preset also works offline
    // from an arbitrary directory without shipping a separate case database.
    const CASES: [&[u8]; PRESETS.len()] = [
        include_bytes!("../../../examples/full/bump.json"),
        include_bytes!("../../../examples/full/left.json"),
        include_bytes!("../../../examples/full/right.json"),
        include_bytes!("../../../examples/full/steer.json"),
        include_bytes!("../../../examples/full/brake.json"),
    ];
    full::parse(CASES[i]).expect("verified built-in full vehicle input")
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
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let root = std::path::absolute(&args.runs_dir)?;
        let loaded = (|| -> runner::Result<Run> {
            if let Some(id) = &args.run_id {
                return Run::load(&root, id);
            }
            let case = if let Some(path) = args.case.as_ref().or(args.case_path.as_ref()) {
                work::read_case(path)?
            } else {
                preset(0)
            };
            Run::preview(case)
        })();
        let (run, error) = match loaded {
            Ok(r) => (r, None),
            // Automated callers must never record a fallback case under the
            // requested file's name, even if they also asked to run a job.
            Err(e) if args.capture.is_some() || args.exercise.is_some() => return Err(e.into()),
            Err(e) => {
                let case = Case::default();
                (
                    Run::preview(case)?,
                    Some(format!("입력을 열지 못해 기본 시험을 표시합니다. {e}")),
                )
            }
        };
        let mut scene = Scene::new(cc);
        scene.prepare(&run.case, &run.samples);
        let view = match args.view.as_str() {
            "side" => View::Side,
            "top" => View::Top,
            "chase" => View::Chase,
            _ => View::Orbit,
        };
        scene.set_view(view);
        let tab = match args.tab.as_str() {
            "wheels" => Tab::Wheels,
            "log" => Tab::Log,
            "batch" => Tab::Batch,
            _ => Tab::Signals,
        };
        let adapter = cc
            .wgpu_render_state
            .as_ref()
            .map(|s| s.adapter.get_info().name)
            .unwrap_or_else(|| "GPU".to_owned());
        let draft = run.case.clone();
        let selected_preset = (0..PRESETS.len()).find(|&n| preset(n) == draft);
        let mut app = Self {
            adapter,
            scene,
            run,
            initial: draft.clone(),
            draft,
            root: root.clone(),
            error,
            tab,
            view,
            log: VecDeque::new(),
            config: Default::default(),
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
            closing: false,
            last_frame: Instant::now(),
            dragging_since: None,
            message: String::new(),
            selected_preset,
            show_help: false,
            load_files: args.capture.is_none(),
            history: if args.capture.is_none() || args.run_id.is_some() {
                work::recent(&root)
            } else {
                Vec::new()
            },
            signals: [Signal::Vertical, Signal::Pitch],
            job: None,
        };
        app.time = if args.time.is_finite() {
            args.time.clamp(0., app.duration())
        } else {
            0.
        };
        app.default_signals();
        app.note(if app.run.run_id.is_some() {
            "실행 기록 검증 완료"
        } else {
            "CPU f64 미리 계산 완료"
        });
        app.warn_refinement(app.run.refinement_limited);
        if let Some(ex) = &args.exercise {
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
    pub fn start(&mut self, ctx: &Context, request: Request) {
        if self.busy() {
            return;
        }
        self.error = None;
        if !matches!(request, Request::Load(_))
            && let Err(e) = self.draft.validate()
        {
            self.fail(e);
            return;
        }
        self.playing = false;
        self.dragging_since = None;
        if matches!(request, Request::Sweep(_)) {
            if self.draft.params.suspension.is_some() {
                self.fail(work::NO_LINEAR_SWEEP);
                return;
            }
            self.tab = Tab::Batch;
        }
        match Job::start(ctx, &self.root, self.draft.clone(), request) {
            Ok(job) => self.job = Some(job),
            Err(e) => self.fail(e),
        }
        ctx.request_repaint();
    }
    pub fn default_signals(&mut self) {
        let c = &self.run.case.input;
        self.signals = if c.controls.brake_nm > 0. {
            [Signal::Longitudinal, Signal::Pitch]
        } else if c.controls.front_steer_deg != 0. || c.controls.rear_steer_deg != 0. {
            [Signal::Lateral, Signal::YawRate]
        } else if c.road.track == Track::Both {
            [Signal::Vertical, Signal::Pitch]
        } else {
            [Signal::Vertical, Signal::Roll]
        };
    }
    pub fn set_draft(&mut self, ctx: &Context, new: Case, preset_id: Option<usize>) {
        if self.busy() {
            return;
        }
        self.initial = new.clone();
        self.draft = new;
        self.selected_preset = preset_id;
        let flat = self.draft.profile().is_none() && self.draft.input.road.height_m == 0.;
        self.time = if flat { 0.85 } else { 0.48 };
        self.tab = Tab::Signals;
        self.section = if flat {
            Section::Controls
        } else {
            Section::Experiment
        };
        self.start(ctx, Request::Preview);
    }
    pub fn edited(&mut self) {
        self.selected_preset = None;
        self.playing = false;
        self.error = None;
        // Short debounce. Keep showing the old result, including its true inputs,
        // until the new preview has completed successfully.
        self.dragging_since = Some(Instant::now());
    }
    pub fn open(&mut self, ctx: &Context) {
        if self.busy() || !self.load_files {
            return;
        }
        if let Some(p) = work::pick_case() {
            match work::read_case(&p) {
                Ok(c) => self.set_draft(ctx, c, None),
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn save(&mut self) {
        if let Err(e) = self.draft.validate() {
            self.fail(e);
            return;
        }
        if let Some(p) = work::pick_output(&format!("{}.vms.json", self.draft.case_id), "json") {
            match work::save_case(&self.draft, &p) {
                Ok(()) => self.note(format!("입력 저장 완료  {}", p.display())),
                Err(e) => self.fail(e),
            }
        }
    }
    pub fn current_search(&self) -> Option<&Search> {
        self.results
            .as_deref()
            .filter(|result| result.case_input == self.draft && result.config == self.config)
    }
    pub fn restore_search(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        if let Some(search) = &self.results {
            let case = search.case_input.clone();
            self.config = search.config.clone();
            if self.run.case != case || self.draft != case {
                let preset_id = (0..PRESETS.len()).find(|&n| preset(n) == case);
                self.set_draft(ctx, case, preset_id);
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
            if let Some(p) = work::pick_output("sweep.json", "json") {
                let saved = result
                    .grid
                    .response(&result.report, None)
                    .and_then(|v| runner::write_new(&p, v.to_string().as_bytes()));
                match saved {
                    Ok(()) => self.note(format!("배치 결과 저장 완료  {}", p.display())),
                    Err(e) => self.fail(e),
                }
            }
        } else if self.draft != self.run.case {
            self.note("입력이 바뀌었습니다. 새 조건으로 시험을 실행한 뒤 CSV를 내보내세요.");
        } else if let Some(id) = self.run.run_id.as_ref() {
            if let Some(p) = work::pick_output(&format!("{}.csv", self.run.case.case_id), "csv") {
                match runner::export(&self.root, id, &p) {
                    Ok(_) => self.note(format!("원본 신호 저장 완료  {}", p.display())),
                    Err(e) => self.fail(e),
                }
            }
        } else {
            self.fail("미리 계산한 결과입니다. 시험 실행으로 기록을 만든 뒤 CSV를 내보내세요.");
        }
    }
    pub fn copy_cli(&mut self, ctx: &Context) {
        if let Err(e) = self.draft.validate() {
            self.fail(e);
            return;
        }
        let command = if self.section == Section::Batch {
            if self.draft.params.suspension.is_some() {
                self.fail(work::NO_LINEAR_SWEEP);
                return;
            }
            self.config.cli()
        } else {
            "run -".into()
        };
        let exe = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(|d| d.join("vms.exe")))
            .unwrap_or_else(|| PathBuf::from("vms.exe"));
        let shell_quote = |s: &str| format!("'{}'", s.replace(char::from(39), "''"));
        let arg = shell_quote(&self.draft.to_json().to_string());
        let root = shell_quote(&self.root.to_string_lossy());
        let exe = shell_quote(&exe.to_string_lossy());
        ctx.copy_text(format!(
            "{arg} | & {exe} {command} --runs-dir {root} --json"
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
                self.job = None;
                match out {
                    Err(e) if e.starts_with("CANCELLED") => self.note("배치 시험을 취소했습니다."),
                    Err(e) => self.fail(e),
                    Ok(Output::Simulation(run)) => {
                        let change = self.run.case.input.road.track != run.case.input.road.track
                            || self.run.case.input.controls != run.case.input.controls;
                        self.run = *run;
                        self.scene.prepare(&self.run.case, &self.run.samples);
                        self.draft = self.run.case.clone();
                        if self.run.run_id.is_some() {
                            self.initial = self.run.case.clone();
                        }
                        self.time = self.time.min(self.duration());
                        if change {
                            self.default_signals();
                        }
                        if let Some(id) = &self.run.run_id {
                            self.history = work::recent(&self.root);
                            self.note(format!("실행 기록  {id}"));
                        } else {
                            self.note(format!(
                                "미리 계산 완료    {}    {}개 표본",
                                self.run.case.case_id,
                                self.run.samples.len()
                            ));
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
                        self.results = Some(result);
                        self.tab = Tab::Batch;
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(25));
        }
        if let Some(start) = self.dragging_since {
            if !self.busy()
                && !ctx.wants_keyboard_input()
                && !ctx.input(|i| i.pointer.any_down())
                && start.elapsed() > Duration::from_millis(180)
            {
                self.dragging_since = None;
                if self.run.case != self.draft {
                    self.start(ctx, Request::Preview);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }
        self.first_frame = false;
        if !ctx.wants_keyboard_input() {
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
            if ctx.input(|i| i.key_pressed(Key::End)) {
                self.playing = false;
                self.time = self.duration();
            }
            if ctx.input(|i| i.key_pressed(Key::F5)) {
                self.start(
                    ctx,
                    if self.section == Section::Batch {
                        Request::Sweep(self.config.clone())
                    } else {
                        Request::Persist
                    },
                );
            }
            if ctx.input(|i| i.key_pressed(Key::S) && i.modifiers.command) {
                self.save();
            }
            if ctx.input(|i| i.key_pressed(Key::O) && i.modifiers.command) {
                self.open(ctx);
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
        if ctx.input(|i| i.viewport().close_requested())
            && let Some(job) = &self.job
        {
            self.closing = true;
            job.stop();
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.note("현재 작업을 정리한 뒤 창을 닫습니다.");
        } else if self.closing && !self.busy() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
    pub fn toggle_play(&mut self) {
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
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let s = ui.max_rect();
                let (w, h) = (s.width(), s.height());
                let left = (w * 0.158).clamp(176., 250.);
                let right = (w * 0.207).clamp(252., 332.);
                let top = 58.;
                let foot = 29.;
                let body = h - top - foot;
                let signals = (body * 0.353).clamp(214., 370.);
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
                    ui.label("최근 정상 결과와 저장된 원본은 유지됩니다.");
                });
            if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.error = None;
            }
        }
        if self.show_help {
            Window::new("사용 안내").open(&mut self.show_help).collapsible(false).resizable(false)
                .default_width(470.).show(ctx,|ui|{
                    for s in ["왼쪽에서 시험을 고르고 오른쪽에서 값을 조정하세요.","수치 위에서 드래그하거나 클릭해 입력할 수 있습니다.","장면을 드래그하면 회전하고 마우스 휠로 거리를 바꿉니다.","그래프나 시간 막대를 드래그하면 같은 시각으로 이동합니다.",
                    "Space 재생/정지    ← → 한 단계    Home / End 처음과 끝","Ctrl+O 입력 열기    Ctrl+S 새 이름으로 저장    F5 시험 실행",
                    "단일 시험은 CPU f64로 기록합니다. 배치에서는 GPU 후보를 CPU로 재검산합니다.",
                    "합성 세단의 소각도 모델입니다. 실차 또는 상용 솔버와의 일치는 검증하지 않았습니다."]{ui.label(s);}
                });
        }
    }
    fn viewport(&mut self, ui: &mut Ui, r: Rect) {
        if self.run.case.profile().is_some() {
            self.road_graphs(ui, r);
            return;
        }
        let s = self.run.samples[self.tick()];
        let mut child = ui.new_child(UiBuilder::new().id_salt("scene").max_rect(r));
        child.set_clip_rect(r);
        self.scene.show(
            &mut child,
            r,
            &self.run.case.params,
            &self.run.case.input,
            s.time_s,
            &s.state,
        );
        let p = ui.painter_at(r);
        let dark = Color32::from_black_alpha(166);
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
                self.view = v;
                self.scene.set_view(v);
            }
        }
        let a = rect(r.right() - 46., r.top() + 14., 31., 31.);
        p.rect_filled(a, 5., dark);
        if icon_button(ui, "camera-reset", a, Icon::Reset, "카메라 초기화", false).clicked() {
            self.scene.set_view(self.view);
        }
        let strip = rect(r.left(), r.bottom() - 80., r.width(), 80.);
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
        let detail = if road.height_m == 0. {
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
            r.right_bottom() - vec2(21., 24.),
            Align2::RIGHT_CENTER,
            detail,
            bold(14.),
            WHITE,
        );
        if self.scene.schematic_road {
            let a = rect(r.left() + 16., r.top() + 86., 235., 26.);
            p.rect_filled(a, 4., dark);
            label(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                "궤적 중첩으로 노면 폭은 참고용",
                bold(13.),
                WHITE,
            );
        }
        if self.draft != self.run.case {
            let a = rect(r.left() + 16., r.top() + 54., 178., 26.);
            p.rect_filled(a, 4., dark);
            label(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                "변경 전 계산 결과 표시 중",
                bold(13.),
                WHITE,
            );
        }
    }
    fn footer(&self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let clean = self.run.case == self.draft;
        let status = if !clean {
            "입력 편집"
        } else if self.run.run_id.is_some() {
            "기록 재생"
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
            self.run.case.method.to_uppercase(),
            self.run.case.step_us as f64 / 1000.,
            self.run.case.ticks(),
            runner::APP_VERSION
        );
        label(
            &p,
            r.right_center() - vec2(16., 0.),
            Align2::RIGHT_CENTER,
            detail,
            mono(12.),
            SOFT,
        );
    }
}
