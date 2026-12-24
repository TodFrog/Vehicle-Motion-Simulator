//! Cases, records and settings on the disk, in the folder of the test.
use super::preview;
use crate::{
    app::{Exit, preset},
    args::Args,
    pages::Section,
    results::Tab,
    testkit::{driver, read_case},
    work::{self, Request},
    workspace::preferences::TEST_PAGES,
};
use clap::Parser;
use eframe::egui::Key;
use vms_runner::full;

#[test]
fn profile_files_and_history_keep_the_requested_vehicle() {
    let mut t = preview();
    let file = t.dir.path().join("advanced.json");
    let mut source = include_bytes!("../../../../examples/full/advanced.json").to_vec();
    source.resize(1_100_000, b' ');
    std::fs::write(&file, &source).unwrap();
    let path = file.to_str().unwrap();
    assert!(Args::try_parse_from(["VMS-Desktop", path, "--case", path]).is_err());
    assert!(Args::try_parse_from(["VMS-Desktop", "--case", path, "--run-id", "run-x"]).is_err());
    for args in [
        vec!["VMS-Desktop", path],
        vec!["VMS-Desktop", "--case", path],
    ] {
        t.restart(&args);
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
    let copy = t.dir.path().join("copy.json");
    work::save_case(&case, &copy).unwrap();
    assert_eq!(read_case(&copy).unwrap(), case);
    t.work.section = Section::Vehicle;
    t.frame(vec![]);
    assert_eq!(t.work.draft, case);
    t.work.start(&t.window.ctx, Request::Persist);
    t.finish();
    let id = t.work.run.run_id.clone().unwrap();
    assert_eq!(t.work.history.runs[0].id, id);
    assert_eq!(t.work.history.runs[0].case_id, Some(case.case_id.clone()));
    t.work.set_draft(&t.window.ctx, preset(0), Some(0));
    t.finish();
    t.work.start(&t.window.ctx, Request::Load(id));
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
fn explicit_files_do_not_inherit_ui_edits_or_change_persistent_settings() {
    let mut t = preview();
    let original = full::Case::default();
    let file = t.dir.path().join("fresh.json");
    work::save_case(&original, &file).unwrap();
    t.restart(&["VMS-Desktop", "--case", file.to_str().unwrap()]);
    for section in [
        Section::Experiment,
        Section::Vehicle,
        Section::Controls,
        Section::Batch,
    ] {
        t.work.section = section;
        t.work.choices.open.set(TEST_PAGES, [true; 4]);
        t.frame(vec![]);
        assert_eq!(t.work.draft, original);
    }
    t.work.save_preferences();
    assert_eq!(read_case(&file).unwrap(), original);
}

#[test]
fn new_files_and_history_return_the_previous_driver_and_protect_unsaved_recordings() {
    let mut t = preview();
    t.work.start(&t.window.ctx, Request::Persist);
    t.finish();
    let id = t.work.run.run_id.clone().unwrap();
    t.work.equipment.recordings.put_back(driver(), true);
    let mut changed = driver();
    changed.steer_scale_deg = 30.;
    t.work.change_lab(|lab| lab.driver = Some(changed.clone()));
    t.work.suspend_lab();
    t.work.start(&t.window.ctx, Request::Load(id));
    t.finish();
    assert_eq!(
        t.work.equipment.recordings.selected().as_deref(),
        Some(&changed)
    );
    assert!(t.work.equipment.suspended.is_none());
    changed.max_brake_nm = 765.;
    t.work.change_lab(|lab| lab.driver = Some(changed.clone()));
    t.work
        .apply_input(&t.window.ctx, preset(0), None, Default::default());
    t.finish();
    assert_eq!(
        t.work.equipment.recordings.selected().as_deref(),
        Some(&changed)
    );
    t.close();
    assert_eq!(t.work.exit, Exit::Asking);
    assert!(!t.window.closed);
    t.key(Key::Escape);
    assert_eq!(t.work.exit, Exit::Open);
    assert_eq!(t.work.equipment.recordings.unsaved(), 1);
}
