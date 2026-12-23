//! Native workbench shell. An edited draft never relabels a completed trace.
use crate::{
    args::Args,
    exit::Exit,
    pages::Section,
    results::{self, Tab},
    scene::{Scene, VIEWS, View},
    signals::Signal,
    studio::{self, Panel, Studio},
    ui::{icons::*, names, theme::*, widgets::*},
    work::{self, Job, Output, Request, Run, Search, SweepConfig, dialogs},
    workspace::paths::Paths,
};
use eframe::egui::*;
use std::{
    collections::VecDeque,
    iter,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use vms_compute::Backend;
use vms_lab::experiment::Lab;
use vms_runner::full::scenarios;
pub use vms_runner::full::scenarios::ALL as PRESETS;
use vms_runner::{self as runner, full::Case};
use vms_vehicle::{Method, Track};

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

mod draft;
mod files;
mod jobs;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub fn preset(i: usize) -> Case {
    scenarios::apply(&PRESETS[i], &studio::base()).expect("verified built-in test")
}
/// Everything that `--view` accepts. "road" shows the heights at the wheels instead of the picture.
pub fn views() -> impl Iterator<Item = &'static str> {
    let named = VIEWS.iter().map(|row| row.arg);
    iter::once("auto").chain(named).chain(iter::once("road"))
}
/// The view that suits a test: from behind with other vehicles or a map.
fn automatic_view(lab: &Lab) -> View {
    if lab.target_count() > 0 || lab.map.is_some() {
        View::Chase
    } else {
        View::Orbit
    }
}
/// The view for a value of `--view`.
fn first_view(name: &str, lab: &Lab) -> View {
    match VIEWS.iter().find(|row| row.arg == name) {
        Some(row) => row.id,
        None if name == "auto" => automatic_view(lab),
        None => View::Orbit,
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
        let view = first_view(&args.view, &setup.lab);
        scene.set_view(view);
        let tab = results::first_tab(&args.tab, &setup)?;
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
        if let Some(name) = &args.panel {
            app.open_panel(&cc.egui_ctx, name);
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

    pub(crate) fn has_trace(&self) -> bool {
        // A valid run always includes the initial and at least one later sample.
        self.run.samples.len() > 1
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
    pub fn current_search(&self) -> Option<&Search> {
        self.results.as_deref().filter(|result| {
            !self.setup.active() && result.case_input == self.draft && result.config == self.config
        })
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
        let width = VIEWS.len() as f32 * 50. + 4.;
        let strip = rect(r.left() + 15., r.top() + 14., width, 31.);
        p.rect_filled(strip, 5., dark);
        for (i, view) in VIEWS.iter().enumerate() {
            let hit = rect(
                strip.left() + 3. + i as f32 * 50.,
                strip.top() + 3.,
                48.,
                25.,
            );
            let response = click(ui, ("view", i), hit);
            let selected = self.view == view.id;
            if selected || response.hovered() {
                p.rect_filled(hit, 3., if selected { ACTIVE } else { RAISED });
            }
            label(
                &p,
                hit.center(),
                Align2::CENTER_CENTER,
                view.title,
                bold(12.5),
                if selected { MINT } else { WHITE },
            );
            if response.clicked() {
                self.movie.auto_camera = false;
                self.view = view.id;
                self.scene.set_view(view.id);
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
                names::OSM_IN_PICTURE,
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
            names::track(road.track)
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
                    names::BUMP
                } else {
                    names::DIP_IN_PICTURE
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
                names::phase(a.phase),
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
            names::method(self.draft.solver()),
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
