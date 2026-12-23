use super::*;
use crate::{app::Section, testkit::App};
use vms_lab::{experiment::Ecu, map::Map};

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
    assert!(!app.work.setup.active() && app.work.rig.suspended.is_some());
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
    assert!(app.work.rig.suspended.is_none());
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
        assert_eq!(app.work.rig.suspended.as_ref(), Some(&before));
    }
    turn_to(&mut app, Section::Map);
    app.click_text(REMOVE_MAP);
    app.settle();
    app.click_text(RESUME);
    assert_eq!(app.work.setup.lab, before);
}
