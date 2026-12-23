use super::*;
use crate::testkit::App;
use vms_lab::map::Map;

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

#[test]
fn every_view_opens_by_its_name_and_traffic_or_a_map_is_seen_from_behind() {
    for (name, view) in [
        ("auto", View::Orbit),
        ("orbit", View::Orbit),
        ("side", View::Side),
        ("top", View::Top),
        ("chase", View::Chase),
    ] {
        let app = App::open(&["vms", "--fresh", "--view", name]);
        assert_eq!(app.work.view, view, "{name}");
    }
    // The sixth name shows the heights at the wheels and needs a road table.
    assert_eq!(views().count(), 6);
    let mut lab = Lab::default();
    assert_eq!(first_view("road", &lab), View::Orbit);
    lab.map = Some(Map::sample());
    assert_eq!(first_view("auto", &lab), View::Chase);
    assert_eq!(first_view("side", &lab), View::Side);
}
