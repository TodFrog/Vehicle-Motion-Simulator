//! Drive real egui controls with an isolated event stream. The native viewport
//! and its renderer are exercised separately by --capture on the target machine.
use super::*;
use crate::app::{PRESETS, Section, Tab, preset};
use crate::work::Request;
use eframe::egui::{
    Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2,
};
use vms_compute::Backend;
use vms_runner::full;
use vms_vehicle::Track;

struct Harness {
    ctx: Context,
    work: Workbench,
    _dir: tempfile::TempDir,
}

impl Harness {
    fn new() -> Self {
        Self::open(&["VMS-Desktop", "--preview"])
    }
    fn open(argv: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut args = Args::parse_from(argv);
        args.runs_dir = dir.path().join("runs");
        let ctx = Context::default();
        theme::install(&ctx);
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let work = Workbench::new(&cc, &args).unwrap();
        let mut t = Self {
            ctx,
            work,
            _dir: dir,
        };
        t.frame(vec![]);
        t.frame(vec![]);
        t
    }
    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500., 900.))),
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| self.work.show(ctx))
    }
    fn click(&mut self, x: f32, y: f32) -> egui::FullOutput {
        let pos = pos2(x, y);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos), button(true)]);
        self.frame(vec![button(false)])
    }
    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
    fn finish(&mut self) {
        let t = Instant::now();
        while self.work.busy() {
            assert!(t.elapsed() < Duration::from_secs(20), "UI job timed out");
            std::thread::sleep(Duration::from_millis(3));
            self.frame(vec![]);
        }
        assert!(self.work.error.is_none(), "{:?}", self.work.error);
        self.frame(vec![]);
    }
}

#[test]
fn default_setup_waits_for_f5_and_never_persists_the_display_buffer() {
    let mut t = Harness::open(&["VMS-Desktop", "--fresh"]);
    assert!(!t.work.studio.auto_preview && !t.work.calculated());
    assert_eq!(t.work.tick(), 0);
    t.key(Key::Space);
    assert!(!t.work.playing);
    t.click(100., 200.);
    t.finish();
    assert_eq!(t.work.draft.input.road.track, Track::Left);
    assert!(!t.work.has_trace());
    t.work.draft.input.speed_kmh = 32.;
    t.work.edited();
    std::thread::sleep(Duration::from_millis(225));
    t.frame(vec![]);
    assert!(!t.work.busy());
    assert_eq!(t.work.run.samples.len(), 1);
    assert!(!t.work.root.exists());
    t.key(Key::F5);
    t.finish();
    assert!(t.work.calculated() && !t.work.from_history);
    let first = t.work.run.run_id.clone().unwrap();
    let original = t.work.run.samples[600].state;
    t.work.run.samples[600].state[0] = 1234.;
    t.key(Key::F5);
    t.finish();
    assert_ne!(t.work.run.run_id.as_ref().unwrap(), &first);
    assert_eq!(t.work.run.samples[600].state, original);
    t.work.start(&t.ctx, Request::Load(first));
    t.finish();
    assert!(t.work.from_history);
    assert_eq!(t.work.run.samples[600].state, original);
}

#[test]
fn an_optional_auto_preview_is_not_the_solver_input() {
    let mut t = Harness::new();
    assert!(t.work.calculated() && t.work.run.run_id.is_none());
    t.work.run.samples[100].state[0] = 999.;
    t.key(Key::F5);
    t.finish();
    assert!(t.work.run.samples[100].state[0] < 10.);
    assert!(t.work.run.run_id.is_some());
}

#[test]
fn garage_is_a_global_action_and_editors_block_simulation_shortcuts() {
    let mut t = Harness::open(&["VMS-Desktop", "--fresh"]);
    assert_eq!(t.work.section, Section::Experiment);
    t.click(451., 29.);
    assert!(t.work.garage.is_open());
    for (name, section) in [
        ("map-editor", Section::Map),
        ("sensor-editor", Section::World),
    ] {
        let mut t = Harness::open(&["VMS-Desktop", "--fresh", "--panel", name]);
        assert_eq!(t.work.section, section);
        assert!(
            t.work.map_editor.editor_open() || t.work.rig.panel.editor_open(),
            "{name}"
        );
        t.key(Key::F5);
        assert!(!t.work.busy() && !t.work.has_trace());
        t.work.section = Section::Vehicle;
        t.frame(vec![]);
        assert!(!t.work.map_editor.editor_open() && !t.work.rig.panel.editor_open());
    }
}

#[test]
fn edits_retire_replay_even_if_the_new_map_is_invalid() {
    let mut t = Harness::open(&["VMS-Desktop", "--fresh"]);
    t.key(Key::F5);
    t.finish();
    let id = t.work.run.run_id.clone().unwrap();
    t.work.start(&t.ctx, Request::Load(id.clone()));
    t.finish();
    assert!(t.work.from_history);
    let lab = &mut std::sync::Arc::make_mut(&mut t.work.setup).lab;
    lab.map = Some(vms_lab::map::Map::sample());
    lab.world.sensors = vms_lab::layouts::Layout::HyundaiIoniq5Drive.sensors(&t.work.draft.params);
    lab.world.sensors[0].range_m = -1.;
    t.work.lab_changed();
    t.key(Key::Space);
    assert!(!t.work.from_history && !t.work.has_trace() && !t.work.playing);
    assert!(t.work.pose_pending && t.work.rig.problem.is_some());
    assert!(t.work.run.experiment.is_none() && t.work.run.run_id.is_none());
    assert!(t.work.root.join(&id).is_dir());
    std::sync::Arc::make_mut(&mut t.work.setup)
        .lab
        .world
        .sensors[0]
        .range_m = 100.;
    t.work.lab_changed();
    t.key(Key::F5);
    t.finish();
    assert!(t.work.run.experiment.is_some());
    assert!(t.work.calculated());
    assert_ne!(t.work.run.run_id.as_ref(), Some(&id));
}

#[test]
fn keyboard_or_toolbar_submit_the_number_being_edited() {
    for use_key in [true, false] {
        let mut t = Harness::open(&["VMS-Desktop", "--fresh"]);
        t.click(1399., 360.);
        t.frame(vec![Event::Text("43.5".into())]);
        if use_key {
            t.key(Key::F5);
        } else {
            t.click(1415., 28.);
        }
        t.finish();
        assert_eq!(t.work.run.case.input.speed_kmh, 43.5, "key={use_key}");
        assert!(t.work.run.run_id.is_some());
    }
}

#[test]
fn preview_already_in_flight_yields_to_explicit_run() {
    let mut t = Harness::new();
    t.work.start(&t.ctx, Request::Preview);
    assert!(t.work.busy());
    t.work.request_run(&t.ctx, Section::Experiment);
    t.finish();
    assert!(t.work.calculated() && t.work.run.run_id.is_some());
    assert_eq!(t.work.history.len(), 1);
}

#[test]
fn reference_car_keeps_road_and_simulation_conditions() {
    let mut t = Harness::open(&["VMS-Desktop", "--fresh"]);
    t.work.draft.params.mu = 0.6;
    t.work.draft.input.speed_kmh = 41.;
    t.work.draft.step_us = 500;
    t.work
        .use_vehicle(vms_vehicle::ioniq5(), "Hyundai IONIQ 5".into());
    assert_eq!(t.work.draft.params.mu, 0.6);
    assert_eq!(t.work.draft.step_us, 500);
    assert_eq!(t.work.draft.input.speed_kmh, 41.);
    t.key(Key::F5);
    t.finish();
    let id = t.work.run.run_id.clone().unwrap();
    t.work.start(&t.ctx, Request::Load(id));
    t.finish();
    assert_eq!(
        t.work.setup.vehicle_label.as_deref(),
        Some("Hyundai IONIQ 5")
    );
    assert_eq!(
        t.work.draft.params.design,
        Some(vms_vehicle::catalog::Design::ioniq5())
    );
    assert_eq!(t.work.draft.params.mu, 0.6);
}

#[test]
fn rendered_inputs_start_replay_and_share_cli_artifacts() {
    let mut t = Harness::new();
    assert_eq!(t.work.tick(), 480);
    t.click(100., 200.);
    t.finish();
    assert_eq!(t.work.run.case.input.road.track, Track::Left);
    t.click(380., 492.);
    assert_eq!(t.work.tab, Tab::Wheels);
    t.click(710., 447.);
    assert!((t.work.time - 3.04).abs() < 0.14);
    t.key(Key::Home);
    t.key(Key::ArrowRight);
    assert_eq!(t.work.tick(), 1);
    t.key(Key::End);
    assert_eq!(t.work.tick(), 6000);
    t.key(Key::Space);
    assert!(t.work.playing);
    t.key(Key::Space);
    assert!(!t.work.playing);
    // Choose a different road in the inspector and persist via the toolbar.
    t.click(1432., 465.);
    assert_eq!(t.work.draft.input.road.track, Track::Right);
    t.click(1414., 28.);
    t.finish();
    let id = t
        .work
        .run
        .run_id
        .clone()
        .expect("the toolbar must materialize the trace");
    let receipt = vms_runner::result(&t.work.root, &id).unwrap();
    assert_eq!(receipt["model"], full::DRIVING);
    let (case, replayed) = full::load_trace(&t.work.root, &id).unwrap();
    assert_eq!(case, t.work.draft);
    assert_eq!(case.input.road.track, Track::Right);
    assert_eq!(replayed[680].state, t.work.run.samples[680].state);
    assert_eq!(t.work.history[0].0, id);
    let command = t.click(1270., 28.);
    assert!(command.platform_output.commands.iter().any(|c|matches!(c,egui::OutputCommand::CopyText(s) if s.contains("vms.exe") && s.contains("full-car-14") && s.contains("right"))));
}

#[test]
fn batch_ranking_drills_into_a_real_cpu_trace() {
    let mut t = Harness::new();
    t.click(121., 522.);
    assert_eq!(t.work.section, Section::Batch);
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [3, 2];
    t.click(1420., 30.);
    t.finish();
    assert_eq!(t.work.tab, Tab::Batch);
    let results = t.work.results.as_ref().unwrap();
    assert_eq!(results.report.results.len(), 6);
    let best = results.case(results.order[0]).unwrap();
    let peak = results.report.results[results.order[0]].peak_az_mps2;
    t.click(1110., 604.);
    t.finish();
    assert_eq!(t.work.tab, Tab::Signals);
    assert_eq!(t.work.run.case, best);
    assert_eq!(
        peak,
        t.work
            .run
            .samples
            .iter()
            .map(|s| s.obs.body_az_mps2.abs())
            .fold(0., f64::max)
    );
}

#[test]
fn bad_capture_input_never_starts_or_records_a_fallback_experiment() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx);
    for source in [vec!["missing-input.json"], vec!["--run-id", "missing-id"]] {
        let mut args = Args::parse_from(
            [
                "VMS-Desktop",
                "--capture",
                "unused.png",
                "--exercise",
                "run",
            ]
            .into_iter()
            .chain(source),
        );
        args.runs_dir = dir.path().join("runs");
        assert!(Workbench::new(&cc, &args).is_err());
        assert!(!args.runs_dir.exists());
    }
}

#[test]
fn batch_results_are_bound_to_case_axes_and_device_selection() {
    let mut t = Harness::new();
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [2, 2];
    let original = t.work.config.clone();
    t.work.start(&t.ctx, Request::Sweep(original.clone()));
    t.work.export(); // No dialog during a job, even when an earlier run exists.
    assert!(t.work.log.front().unwrap().contains("계산이 끝나면"));
    t.finish();
    assert!(t.work.current_search().is_some());
    t.work.config.speed[0] += 1.;
    assert!(t.work.current_search().is_none());
    t.work.export();
    assert!(
        t.work
            .log
            .front()
            .unwrap()
            .contains("현재 조건의 배치 결과가 없습니다")
    );
    t.work.config = original.clone();
    t.work.config.options.backend = Backend::Auto;
    assert!(t.work.current_search().is_none());
    t.work.config = original.clone();
    t.work.set_draft(&t.ctx, preset(1), Some(1));
    t.finish();
    assert!(t.work.current_search().is_none());
    t.work.restore_search(&t.ctx);
    t.finish();
    let search = t.work.current_search().unwrap();
    assert_eq!(search.report.results.len(), 4);
    assert_eq!(t.work.run.case, preset(0));
    assert_eq!(t.work.selected_preset, Some(0));
    assert_eq!(t.work.tab, Tab::Batch);
    assert_eq!(t.work.section, Section::Batch);
    assert_eq!(t.work.config, original);
}

#[test]
fn cancellation_and_invalid_edits_keep_last_trace() {
    let mut t = Harness::new();
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [64, 64];
    t.work.start(&t.ctx, Request::Sweep(t.work.config.clone()));
    t.work.job.as_ref().unwrap().stop();
    t.finish();
    assert!(t.work.results.is_none());
    assert!(t.work.log.front().unwrap().contains("취소"));
    t.work.draft.input.road.length_m = 0.;
    t.work.start(&t.ctx, Request::Persist);
    assert!(t.work.error.is_some());
    assert_eq!(t.work.run.case, preset(0));
    assert!(!t.work.root.exists());
}

#[test]
fn profile_files_and_history_keep_the_requested_vehicle() {
    let mut t = Harness::new();
    let file = t._dir.path().join("advanced.json");
    let mut source = include_bytes!("../../../examples/full/advanced.json").to_vec();
    source.resize(1_100_000, b' ');
    std::fs::write(&file, &source).unwrap();
    let path = file.to_str().unwrap();
    assert!(Args::try_parse_from(["VMS-Desktop", path, "--case", path]).is_err());
    assert!(Args::try_parse_from(["VMS-Desktop", "--case", path, "--run-id", "run-x"]).is_err());
    for args in [
        vec!["VMS-Desktop", path],
        vec!["VMS-Desktop", "--case", path],
    ] {
        let mut args = Args::parse_from(args);
        args.runs_dir = t.work.root.clone();
        t.work =
            Workbench::new(&eframe::CreationContext::_new_kittest(t.ctx.clone()), &args).unwrap();
        t.frame(vec![]);
        assert_eq!(t.work.draft.model(), full::EXTENDED);
        assert!(!t.work.has_trace());
        t.key(Key::F5);
        t.finish();
        assert!(t.work.run.samples.iter().any(|s| s.obs.road_m != [0.; 4]));
    }
    let case = t.work.draft.clone();
    assert!(work::save_case(&case, &file).is_err());
    assert_eq!(std::fs::read(file).unwrap(), source);
    let copy = t._dir.path().join("copy.json");
    work::save_case(&case, &copy).unwrap();
    assert_eq!(work::read_case(&copy).unwrap(), case);
    t.work.section = Section::Vehicle;
    t.frame(vec![]);
    assert_eq!(t.work.draft, case);
    t.work.start(&t.ctx, Request::Persist);
    t.finish();
    let id = t.work.run.run_id.clone().unwrap();
    assert_eq!(t.work.history[0], (id.clone(), case.case_id.clone()));
    t.work.set_draft(&t.ctx, preset(0), Some(0));
    t.finish();
    t.work.start(&t.ctx, Request::Load(id));
    t.finish();
    assert_eq!(t.work.draft, case);
    assert_eq!(t.work.initial, case);
    t.work.section = Section::Batch;
    t.work.tab = Tab::Batch;
    t.frame(vec![]);
    t.key(Key::F5);
    t.finish();
    let result = t
        .work
        .current_search()
        .expect("nonlinear comparison available");
    assert_eq!(result.grid.axes[1].path, vms_runner::batch::DAMPING_SCALE);
    assert_eq!(result.grid.axes[1].values[0], 0.7);
    assert_eq!(t.work.run.case, case);
}

#[test]
fn builtins_are_distinct_replayable_inputs() {
    let mut ids = std::collections::BTreeSet::new();
    assert_eq!(
        preset(0).params.vehicle_kind(),
        vms_vehicle::VehicleKind::Sedan
    );
    // The catalogue sedan is heavier. The same nominal braking acceleration
    // requires proportionally more torque than in the legacy demo.
    let case = preset(4);
    let legacy = full::Case::default();
    let old = full::scenarios::apply(&PRESETS[4], &legacy).unwrap();
    assert_eq!(old.input.controls.brake_nm, 480.);
    let decel = |c: &full::Case| {
        let p = &c.params;
        4. * c.input.controls.brake_nm
            / ((p.sprung_mass_kg + 4. * p.unsprung_mass_kg) * p.wheel_radius_m)
    };
    assert!((decel(&case) - decel(&old)).abs() < 1e-12);
    for i in 0..PRESETS.len() {
        let c = preset(i);
        assert!(ids.insert(c.case_id.clone()));
        let points = full::preview(&c).unwrap();
        assert_eq!(points.len(), c.ticks() as usize + 1);
        assert_eq!(full::parse(c.to_json().to_string().as_bytes()).unwrap(), c);
    }
}

#[test]
fn grip_is_a_shared_road_condition_even_when_resetting_vehicle_edits() {
    use vms_vehicle::{
        VehicleKind,
        catalog::{Design, Power},
    };
    let mut t = Harness::new();
    t.work.draft.params.mu = 0.6;
    let sedan = t.work.draft.params.design.unwrap();
    assert!(studio::vehicle_edits(sedan, &t.work.draft.params).is_empty());
    let mut electric = Design::standard(VehicleKind::Suv);
    electric.power = Power::Electric;
    t.work.draft.params.sprung_mass_kg += 55.;
    let original = t.work.draft.params.sprung_mass_kg;
    t.work.choose_design(electric, true);
    assert_eq!(t.work.draft.params.sprung_mass_kg, original);
    assert_eq!(t.work.draft.params.mu, 0.6);
    assert_eq!(
        studio::vehicle_edits(electric, &t.work.draft.params),
        vec!["sprung_mass_kg"]
    );
    t.work.choose_design(electric, false);
    assert_eq!(t.work.draft.params.mu, 0.6);
    assert_eq!(
        t.work.draft.params.sprung_mass_kg,
        electric.params().sprung_mass_kg
    );
    t.work.select_scenario(&t.ctx, 1);
    t.finish();
    assert_eq!(t.work.draft.params.mu, 0.6);
    assert!(studio::vehicle_edits(electric, &t.work.draft.params).is_empty());
}

#[test]
fn unresolved_road_cannot_run_or_copy_stale_values() {
    let mut t = Harness::new();
    t.work.studio.named_error = Some("road could not be updated".into());
    t.work.start(&t.ctx, Request::Persist);
    assert!(t.work.job.is_none() && t.work.error.is_some() && !t.work.root.exists());
    t.work.copy_cli(&t.ctx);
    let out = t.frame(vec![]);
    assert!(
        !out.platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
    );
    t.work.set_draft(&t.ctx, full::Case::default(), None);
    t.finish();
    assert!(t.work.studio.named_error.is_none());
}

#[test]
fn switching_scenarios_preserves_shared_fields_and_per_test_edits() {
    let mut t = Harness::new();
    use vms_vehicle::catalog::{Design, Driven, Linkage, Power, Ride, VehicleKind};
    let mut d = Design::standard(VehicleKind::Suv);
    d.power = Power::Electric;
    d.driven = Driven::All;
    d.ride = Ride::Firm;
    d.linkage[1] = Linkage::TorsionBeam;
    t.work.choose_design(d, true);
    t.work.draft.params.sprung_mass_kg += 79.;
    t.work.draft.input.speed_kmh = 44.;
    t.work.draft.step_us = 500;
    t.work.draft.duration_us = 3_500_000;
    t.work.draft.method = "rk4".into();
    t.work.draft.seed = 804;
    t.work.config.samples = [6, 5];
    t.work.studio.detail = [true, false, true, false];
    t.work.rebuild();
    t.work.draft.input.road.height_m = 0.047;
    let base = t.work.draft.clone();
    let choose = |t: &mut Harness, i: usize| {
        t.work.select_scenario(&t.ctx, i);
        t.finish();
        let c = &t.work.draft;
        assert_eq!(c.params, base.params);
        assert_eq!(c.seed, base.seed);
        assert_eq!(c.method, base.method);
        assert_eq!(c.duration_us, base.duration_us);
        assert_eq!(c.step_us, base.step_us);
        assert_eq!(c.input.speed_kmh, base.input.speed_kmh);
        assert_eq!(t.work.studio.detail, [true, false, true, false]);
        assert_eq!(t.work.config.samples, [6, 5]);
    };
    t.work.section = Section::Controls;
    choose(&mut t, 3);
    t.work.draft.input.controls.front_steer_deg = 1.4;
    choose(&mut t, 1);
    assert_eq!(t.work.section, Section::Controls);
    assert_eq!(t.work.draft.input.road.height_m, 0.05);
    assert_eq!(t.work.draft.input.controls.front_steer_deg, 0.);
    choose(&mut t, 3);
    assert_eq!(t.work.draft.input.controls.front_steer_deg, 1.4);
    choose(&mut t, 0);
    assert_eq!(t.work.draft, base);
}

#[test]
fn real_vehicle_picker_and_compare_solver_bind_to_the_displayed_run() {
    let mut t = Harness::new();
    t.click(1280., 162.);
    t.frame(vec![]);
    t.frame(vec![]);
    assert_eq!(t.work.studio.panel, Some(crate::studio::Panel::Vehicles));
    t.click(746., 350.);
    t.finish();
    assert_eq!(
        t.work.draft.params.vehicle_kind(),
        vms_vehicle::VehicleKind::Suv
    );
    assert!(t.work.studio.panel.is_none());
    // An edit affects the new run. The completed trace is never relabelled.
    let suv = t.work.draft.clone();
    t.click(1224., 269.);
    assert_eq!(
        t.work.draft.params.design.unwrap().ride,
        vms_vehicle::catalog::Ride::Soft
    );
    assert_ne!(t.work.draft.params.suspension, suv.params.suspension);
    t.work.start(&t.ctx, Request::Preview);
    t.finish();
    let before = t.work.run.case.clone();
    t.work.compare_solver(&t.ctx);
    t.finish();
    assert_eq!(t.work.pinned.as_ref().unwrap().case, before);
    let mut expected = before;
    expected.method = "rk4".into();
    assert_eq!(t.work.run.case, expected);
    assert_eq!(t.work.tab, Tab::Compare);
}

#[test]
fn scenario_browser_filters_and_selects_a_test_without_replacing_the_clock() {
    let mut t = Harness::new();
    t.work.draft.duration_us = 5_100_000;
    t.work.draft.step_us = 500;
    t.click(86., 84.);
    t.work.studio.query = "이중 차로".into();
    t.frame(vec![]);
    t.frame(vec![]);
    assert_eq!(t.work.studio.panel, Some(crate::studio::Panel::Scenarios));
    t.click(480., 311.);
    t.finish();
    assert_eq!(t.work.draft.case_id, "lane-double");
    assert_eq!(t.work.draft.duration_us, 5_100_000);
    assert_eq!(t.work.draft.step_us, 500);
    assert_eq!(t.work.draft.input.speed_kmh, 30.);
    assert_eq!(t.work.section, Section::Experiment);
}

#[test]
fn an_explicit_graph_choice_survives_new_commands_and_other_tests() {
    use crate::charts::Signal;
    let mut t = Harness::new();
    t.work.studio.channels[0] = Some(Signal::LeftLoad);
    for index in [3, 4, 0] {
        t.work.select_scenario(&t.ctx, index);
        t.finish();
        assert_eq!(t.work.studio.channels, [Some(Signal::LeftLoad), None]);
        assert_eq!(
            t.work.recommended_signals()[1],
            match index {
                3 => Signal::YawRate,
                4 => Signal::Speed,
                _ => Signal::Pitch,
            }
        );
    }
    t.work.studio.reset_edits();
    assert_eq!(t.work.studio.channels, [None; 2]);
}

#[test]
fn road_display_toggles_keep_the_original_run_and_playhead() {
    let mut t = Harness::new();
    let index = PRESETS.iter().position(|s| s.id == "wave-roll").unwrap();
    t.work.select_scenario(&t.ctx, index);
    t.finish();
    let case = t.work.run.case.clone();
    let time = t.work.time;
    assert!(case.profile().is_some());
    t.frame(vec![]);
    t.click(949., 86.);
    assert!(t.work.studio.profile_plot);
    t.frame(vec![]);
    t.click(1060., 80.);
    assert!(!t.work.studio.profile_plot);
    assert_eq!(t.work.run.case, case);
    assert_eq!(t.work.time, time);
}

#[test]
fn explicit_files_do_not_inherit_ui_edits_or_change_persistent_settings() {
    let mut t = Harness::new();
    let original = full::Case::default();
    let file = t._dir.path().join("fresh.json");
    work::save_case(&original, &file).unwrap();
    let mut args = Args::parse_from(["VMS-Desktop", "--case", file.to_str().unwrap()]);
    args.runs_dir = t.work.root.clone();
    t.work = Workbench::new(&eframe::CreationContext::_new_kittest(t.ctx.clone()), &args).unwrap();
    for section in [
        Section::Experiment,
        Section::Vehicle,
        Section::Controls,
        Section::Batch,
    ] {
        t.work.section = section;
        t.work.studio.detail = [true; 4];
        t.frame(vec![]);
        assert_eq!(t.work.draft, original);
    }
    t.work.save_preferences();
    assert_eq!(work::read_case(&file).unwrap(), original);
}

fn configured_driver() -> vms_lab::experiment::Driver {
    use vms_lab::experiment::{Driver, Pedals};
    Driver {
        samples: vec![
            Pedals::default(),
            Pedals {
                time_s: 15.,
                steering: 0.001,
                ..Default::default()
            },
        ],
        steer_scale_deg: 17.,
        max_brake_nm: 1700.,
        ..Driver::default()
    }
}

#[test]
fn movies_and_lab_screens_keep_the_same_trace() {
    let mut t = Harness::new();
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lab/follow.json");
    let mut args = Args::parse_from(["VMS-Desktop", "--case", path.to_str().unwrap()]);
    args.runs_dir = t.work.root.clone();
    t.work = Workbench::new(&eframe::CreationContext::_new_kittest(t.ctx.clone()), &args).unwrap();
    assert!(t.work.setup.active());
    assert_eq!(t.work.tab, Tab::Lab);
    assert!(!t.work.has_trace());
    t.key(Key::F5);
    t.finish();
    assert!(t.work.run.experiment.is_some());
    let before = t.work.setup.clone();
    let samples = t.work.run.samples.as_ptr();
    for section in [Section::World, Section::Computer, Section::Wheel] {
        t.work.section = section;
        t.work.rig.details = [true; 3];
        t.frame(vec![]);
    }
    t.key(Key::F11);
    assert!(t.work.movie.expanded);
    t.key(Key::Escape);
    assert!(!t.work.movie.expanded);
    assert_eq!(before, t.work.setup);
    assert_eq!(samples, t.work.run.samples.as_ptr());
    assert!(!t.work.busy());
}

#[test]
fn the_first_presented_frame_reaches_the_detail_row_and_returns_to_the_top() {
    let mut t = Harness::new();
    let original = t.work.draft.clone();
    for section in [
        Section::Vehicle,
        Section::Experiment,
        Section::Controls,
        Section::Batch,
    ] {
        t.work.section = section;
        t.frame(vec![]);
        for open in [true, false, true, false] {
            let result = t.click(1411., 82.);
            let (drawn, target) = t
                .ctx
                .data(|d| d.get_temp::<(f32, f32)>(egui::Id::new("inspector-drawn")))
                .unwrap();
            assert_eq!(t.work.studio.detail[section as usize], open);
            assert!(
                (drawn - target).abs() <= 1.,
                "{section:?} rendered {drawn}, next {target}, {open}"
            );
            if !open {
                assert!(drawn <= 1.);
            }
            if open && section == Section::Vehicle {
                assert!(drawn > 100.);
            }
            assert!(result.platform_output.num_completed_passes <= 2);
            assert_eq!(t.work.draft, original);
            assert!(!t.work.busy());
        }
    }
}

#[test]
fn opening_a_batch_row_and_restoring_it_preserves_paused_equipment() {
    let mut t = Harness::new();
    let lab = &mut std::sync::Arc::make_mut(&mut t.work.setup).lab;
    lab.driver = Some(configured_driver());
    lab.ecu = Some(Default::default());
    let original = lab.clone();
    t.work.lab_changed();
    assert!(
        t.work
            .rig
            .snapshot(&t.work.setup)
            .setup
            .lab
            .driver
            .is_none()
    );
    t.work.suspend_lab();
    let saved = t.work.rig.snapshot(&t.work.setup).suspended.unwrap();
    assert!(saved.driver.is_none() && saved.ecu.is_some());
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [3, 2];
    t.work.start(&t.ctx, Request::Sweep(t.work.config.clone()));
    t.finish();
    let row = t.work.results.as_ref().unwrap().case(0).unwrap();
    t.work.set_draft(&t.ctx, row, None);
    t.finish();
    assert_eq!(t.work.rig.suspended.as_ref(), Some(&original));
    t.work.restore_search(&t.ctx);
    t.finish();
    t.work.resume_lab();
    assert_eq!(t.work.setup.lab, original);
    assert!(t.work.selected_preset.is_some());
}

#[test]
fn new_files_and_history_return_the_previous_driver_and_protect_unsaved_recordings() {
    let mut t = Harness::new();
    t.work.start(&t.ctx, Request::Persist);
    t.finish();
    let id = t.work.run.run_id.clone().unwrap();
    t.work.rig.recordings.put_back(configured_driver(), true);
    let mut changed = configured_driver();
    changed.steer_scale_deg = 30.;
    std::sync::Arc::make_mut(&mut t.work.setup).lab.driver = Some(changed.clone());
    t.work.suspend_lab();
    t.work.start(&t.ctx, Request::Load(id));
    t.finish();
    assert_eq!(t.work.rig.recordings.selected().as_deref(), Some(&changed));
    assert!(t.work.rig.suspended.is_none());
    changed.max_brake_nm = 765.;
    std::sync::Arc::make_mut(&mut t.work.setup).lab.driver = Some(changed.clone());
    t.work
        .apply_input(&t.ctx, preset(0), None, Default::default());
    t.finish();
    assert_eq!(t.work.rig.recordings.selected().as_deref(), Some(&changed));
    t.work.poll_wheel(&t.ctx, true);
    assert!(t.work.rig.confirm_close && !t.work.rig.exit_confirmed);
    t.key(Key::Escape);
    assert!(!t.work.rig.confirm_close);
    assert_eq!(t.work.rig.recordings.unsaved(), 1);
}
