//! From the batch page to its table and back.
use super::preview;
use crate::{
    app::preset,
    pages::Section,
    results::Tab,
    testkit::{App, Part, driver},
    work::Request,
};
use eframe::egui;
use vms_compute::Backend;

#[test]
fn batch_ranking_drills_into_a_real_cpu_trace() {
    let mut t = preview();
    t.click((121., 522.));
    assert_eq!(t.work.section, Section::Batch);
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [3, 2];
    t.click((1420., 30.));
    t.finish();
    assert_eq!(t.work.tab, Tab::Batch);
    let results = t.work.results.as_ref().unwrap();
    assert_eq!(results.report.results.len(), 6);
    let best = results.case(results.order[0]).unwrap();
    let peak = results.report.results[results.order[0]].peak_az_mps2;
    t.click((1110., 604.));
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
fn the_batch_page_starts_its_comparison() {
    let size = egui::vec2(1500., 1600.);
    let mut t = App::sized(&["VMS-Desktop", "--fresh"], size, Part::Everything);
    t.work.section = Section::Batch;
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [2, 2];
    t.settle();
    t.click_text("여러 조건 계산하기");
    assert!(t.work.job.as_ref().is_some_and(|job| job.batch));
    t.finish();
    assert_eq!(t.work.current_search().unwrap().order.len(), 4);
    assert_eq!(t.work.tab, Tab::Batch);
}

#[test]
fn batch_results_are_bound_to_case_axes_and_device_selection() {
    let mut t = preview();
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [2, 2];
    let original = t.work.config.clone();
    t.work
        .start(&t.window.ctx, Request::Sweep(original.clone()));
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
    t.work.set_draft(&t.window.ctx, preset(1), Some(1));
    t.finish();
    assert!(t.work.current_search().is_none());
    t.work.restore_search(&t.window.ctx);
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
    let mut t = preview();
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [64, 64];
    t.work
        .start(&t.window.ctx, Request::Sweep(t.work.config.clone()));
    t.work.job.as_ref().unwrap().stop();
    t.finish();
    assert!(t.work.results.is_none());
    assert!(t.work.log.front().unwrap().contains("취소"));
    t.work.draft.input.road.length_m = 0.;
    t.work.start(&t.window.ctx, Request::Persist);
    assert!(t.work.error.is_some());
    assert_eq!(t.work.run.case, preset(0));
    assert!(!t.work.root.exists());
}

#[test]
fn opening_a_batch_row_and_restoring_it_preserves_paused_equipment() {
    let mut t = preview();
    let lab = &mut std::sync::Arc::make_mut(&mut t.work.setup).lab;
    lab.driver = Some(driver());
    lab.ecu = Some(Default::default());
    let original = lab.clone();
    t.work.lab_changed();
    assert!(
        t.work
            .equipment
            .snapshot(&t.work.setup, [false; 3])
            .setup
            .lab
            .driver
            .is_none()
    );
    t.work.suspend_lab();
    let saved = t
        .work
        .equipment
        .snapshot(&t.work.setup, [false; 3])
        .suspended
        .unwrap();
    assert!(saved.driver.is_none() && saved.ecu.is_some());
    t.work.config.options.backend = Backend::Cpu;
    t.work.config.samples = [3, 2];
    t.work
        .start(&t.window.ctx, Request::Sweep(t.work.config.clone()));
    t.finish();
    let row = t.work.results.as_ref().unwrap().case(0).unwrap();
    t.work.set_draft(&t.window.ctx, row, None);
    t.finish();
    assert_eq!(t.work.equipment.suspended.as_ref(), Some(&original));
    t.work.restore_search(&t.window.ctx);
    t.finish();
    t.work.resume_lab();
    assert_eq!(t.work.setup.lab, original);
    assert!(t.work.selected_preset.is_some());
}
