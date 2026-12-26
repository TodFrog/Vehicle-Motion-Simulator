//! The first state of the workbench: from the command line, a file, a record or the last session.
use super::*;
use crate::{args::Args, results, scene::VIEWS, workspace::paths::Paths};
use std::iter;
use vms_compute::Backend;
use vms_lab::experiment::Lab;
use vms_vehicle::catalog::Design;

#[cfg(test)]
mod tests;

/// Everything that `--view` accepts. "road" shows the heights at the wheels instead of the picture.
pub fn views() -> impl Iterator<Item = &'static str> {
    let named = VIEWS.iter().map(|row| row.arg);
    iter::once("auto").chain(named).chain(iter::once("road"))
}

/// The view that suits a test: from behind with other vehicles or a map.
pub(super) fn automatic_view(lab: &Lab) -> View {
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

fn first_test(args: &Args) -> runner::Result<(Case, usize)> {
    let mut c = scenario_edits::base();
    let invalid = |msg| runner::Error::new(2, "INVALID_INPUT", "selection", msg);
    if let Some(id) = &args.vehicle {
        let (_, design) = Design::named()
            .find(|(name, _)| name == id)
            .ok_or_else(|| invalid("차종 ID를 확인하세요. vms catalog --json"))?;
        c.params = design.params();
    }
    let i = if let Some(id) = &args.scenario {
        let i = PRESETS
            .iter()
            .position(|test| test.id == id)
            .ok_or_else(|| invalid("시험 ID를 확인하세요. vms catalog --json"))?;
        c.input.speed_kmh = PRESETS[i].speed_kmh;
        c.duration_us = PRESETS[i].duration_us;
        i
    } else {
        0
    };
    Ok((scenarios::apply(&PRESETS[i], &c)?, i))
}

impl Workbench {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        args: &Args,
        paths: Paths,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let root = std::path::absolute(&args.runs_dir)?;
        let mut choices = Choices::new(paths.settings);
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
            if let Some((case, index, stored)) = choices.load() {
                if let Ok(run) = open_case(
                    case,
                    Arc::new(std::mem::take(&mut choices.stored_equipment.setup)),
                    choices.auto_preview,
                ) {
                    selected_preset = Some(index);
                    config = stored;
                    restored = true;
                    return Ok(run);
                }
                choices.discard_invalid();
            }
            let (case, index) = first_test(args)?;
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
        choices.auto_preview = !args.staged && (args.preview || choices.auto_preview);
        let setup = pending.unwrap_or_else(|| run.setup());
        let listed = args.capture.is_none() || args.run_id.is_some();
        // The runs are listed while the graphics card compiles its programs.
        let (mut scene, history) = std::thread::scope(|scope| {
            let history = scope.spawn(|| listed.then(|| History::read(&root)));
            (Scene::new(cc), history.join().ok().flatten())
        });
        scene.prepare(&run.case, &run.samples);
        scene.set_map(setup.lab.map.as_ref());
        if args.view == "road" {
            if run.case.profile().is_none() {
                return Err("노면 그래프는 좌우 노면 표를 쓰는 시험에서 볼 수 있습니다.".into());
            }
            choices.profile_plot = true;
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
            equipment: crate::workspace::equipment::Equipment::new(
                &choices.stored_equipment,
                paths.wheel,
            ),
            garage: crate::garage::Garage::new(paths.garage),
            replay_map: Default::default(),
            movie: crate::movie::Movie::new(args.movie, args.view == "auto"),
            scene,
            run,
            initial,
            pinned: None,
            choices,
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
            history: history.unwrap_or_default(),
            renewed_history: None,
            job: None,
            graph_export: None,
        };
        app.equipment.original = Arc::clone(&app.setup);
        app.time = if app.has_trace() && args.time.is_finite() {
            args.time.clamp(0., app.duration())
        } else {
            0.
        };
        if let Some(name) = &args.panel {
            app.open_panel(&cc.egui_ctx, name);
        }
        app.note(if app.run.run_id.is_some() {
            "실행 기록 검증 완료 · Space로 재생하세요."
        } else if restored {
            "마지막 시험 조건을 불러왔습니다."
        } else if app.choices.invalid {
            app.choices.recovery_message()
        } else if app.calculated() {
            "미리 계산한 임시 결과입니다. Space로 재생하거나 단일 시험을 실행해 기록하세요."
        } else {
            "조건을 고르고 단일 시험을 실행하면 처음부터 계산하고 기록합니다."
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
}
