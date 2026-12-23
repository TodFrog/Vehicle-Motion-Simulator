use super::*;
use crate::{app::preset, pages::Section, testkit::App, workspace::preferences::Panel};
use vms_lab::{
    experiment::{Ecu, Lab},
    map::Map,
};

const RESUME: &str = "실험 설정 다시 켜기";
const SUSPEND: &str = "실험 설정을 잠시 끄기";
const EDIT_MAP: &str = "지도 편집";
const REMOVE_MAP: &str = "지도 제거";

fn app() -> App {
    let mut app = App::open(&["vms", "--fresh"]);
    app.finish();
    app
}
fn turn_to(app: &mut App, section: Section) {
    app.work.section = section;
    app.settle();
}
fn lab(app: &mut App) -> &mut Lab {
    &mut Arc::make_mut(&mut app.work.setup).lab
}
/// With an experiment that is paused for a sweep.
fn paused() -> (App, Lab) {
    let mut app = app();
    lab(&mut app).ecu = Some(Ecu {
        period_us: 20_000,
        delay_us: 1000,
        deadline_us: 20_000,
    });
    let before = app.work.setup.lab.clone();
    app.work.suspend_lab();
    app.finish();
    assert!(!app.work.setup.active() && app.work.equipment.suspended.is_some());
    (app, before)
}

#[test]
fn no_map_can_be_made_while_the_experiment_is_paused() {
    let (mut app, before) = paused();
    turn_to(&mut app, Section::Map);
    app.click_text(EDIT_MAP);
    app.settle();
    assert!(!app.work.setup.active() && !app.work.map_editor.editor_open());
    app.click_text(RESUME);
    assert_eq!(app.work.setup.lab, before);
    assert!(app.work.equipment.suspended.is_none());
    // The page works again.
    app.settle();
    app.click_text(EDIT_MAP);
    app.settle();
    assert!(app.work.setup.lab.map.is_some());
}

/// Earlier versions could save a map beside a paused experiment.
#[test]
fn a_map_beside_a_paused_experiment_can_be_removed() {
    let (mut app, before) = paused();
    lab(&mut app).map = Some(Map::sample());
    app.work.lab_changed();
    let setup = app.work.setup.clone();
    for (section, button) in [
        (Section::World, RESUME),
        (Section::Computer, RESUME),
        (Section::Wheel, RESUME),
        (Section::Batch, SUSPEND),
    ] {
        turn_to(&mut app, section);
        app.click_text(button);
        let reason = app.work.error.take().expect("a reason");
        assert!(reason.contains(REMOVE_MAP), "{reason}");
        assert_eq!(app.work.setup, setup);
        assert_eq!(app.work.equipment.suspended.as_ref(), Some(&before));
    }
    turn_to(&mut app, Section::Map);
    app.click_text(REMOVE_MAP);
    app.settle();
    app.click_text(RESUME);
    assert_eq!(app.work.setup.lab, before);
}

#[test]
fn a_reset_forgets_the_edits_of_the_previous_map() {
    for everything in [false, true] {
        let mut app = app();
        let window = app.window.ctx.clone();
        app.work
            .apply_input(&window, preset(0), None, Default::default());
        app.finish();
        turn_to(&mut app, Section::Map);
        for button in ["빈 지도", "교차로 예제"] {
            app.click_text(button);
            app.work.map_editor.hide_editor();
            app.settle();
        }
        assert!(app.work.setup.lab.map.is_some());
        app.work.studio.panel = Some(Panel::Reset);
        app.settle();
        app.click_text(if everything {
            "모든 시험 설정과 직접 편집한 값 초기화"
        } else {
            "처음 열었던 시험 조건으로 복원"
        });
        app.finish();
        assert!(!app.work.setup.active());
        turn_to(&mut app, Section::Map);
        app.click_text("실행 취소");
        app.settle();
        assert!(!app.work.setup.active(), "{everything}");
    }
}

#[test]
fn an_input_that_is_refused_changes_nothing() {
    let mut app = App::open(&["vms", "--fresh"]);
    app.finish();
    let (case, setup) = (app.work.draft.clone(), Arc::clone(&app.work.setup));
    // The oblique bump of this test starts later on one side, by a share of the track width.
    let index = PRESETS.iter().position(|s| s.id == "bump-oblique").unwrap();
    let mut wrong = case.clone();
    wrong.params.track_m = f64::INFINITY;
    let mut other = work::Setup::default();
    other.lab.map = Some(Map::sample());
    app.work
        .apply_input(&app.window.ctx, wrong, Some(index), Arc::new(other));
    assert!(app.work.error.is_some());
    assert_eq!(app.work.draft, case);
    assert_eq!(app.work.setup, setup);
}

#[test]
fn a_chosen_test_opens_at_its_start() {
    for argv in [["vms", "--fresh"], ["vms", "--preview"]] {
        let mut app = App::open(&argv);
        app.finish();
        for id in ["bump-both", "rough-broken", "lane-double"] {
            let index = PRESETS.iter().position(|s| s.id == id).unwrap();
            app.work.time = 1.;
            app.work.select_scenario(&app.window.ctx, index);
            app.finish();
            assert_eq!(app.work.time, 0., "{id} from the list");
            app.work.time = 1.;
            app.work
                .apply_input(&app.window.ctx, preset(index), None, Default::default());
            app.finish();
            assert_eq!(app.work.time, 0., "{id} from a file");
        }
    }
}
