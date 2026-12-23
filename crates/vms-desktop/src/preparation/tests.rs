use crate::{
    app::Workbench,
    exit::Exit,
    pages::Section,
    studio::Panel,
    testkit::App,
    work::{Output, Run},
};
use eframe::egui::Key;
use std::{
    sync::{Arc, mpsc::Sender},
    time::Duration,
};
use vms_lab::map::Map;

type Open = fn(&mut Workbench);

fn app() -> App {
    let mut app = App::open(&["vms", "--preview"]);
    app.finish();
    assert!(app.work.studio.auto_preview && app.work.calculated());
    app
}

#[test]
fn no_preview_starts_behind_a_window_that_takes_the_input() {
    let windows: [(&str, Open); 6] = [
        ("vehicles", |w| w.studio.panel = Some(Panel::Vehicles)),
        ("solvers", |w| w.studio.panel = Some(Panel::Solver)),
        ("garage", |w| w.open_garage()),
        ("exit", |w| w.exit = Exit::Asking),
        ("map", |w| {
            w.section = Section::Map;
            w.map_editor.open_editor();
        }),
        ("sensors", |w| {
            w.section = Section::World;
            w.rig.panel.open_editor();
        }),
    ];
    for (name, open) in windows {
        let mut app = app();
        app.work.draft.input.speed_kmh = 41.5;
        app.work.edited();
        open(&mut app.work);
        std::thread::sleep(Duration::from_millis(200));
        for _ in 0..4 {
            app.frame(vec![]);
            assert!(!app.work.busy(), "{name}");
        }
        if name == "map" || name == "sensors" {
            // Another page closes the editor.
            app.work.section = Section::Experiment;
            app.frame(vec![]);
        } else {
            app.key(Key::Escape);
        }
        std::thread::sleep(Duration::from_millis(200));
        app.frame(vec![]);
        app.finish();
        assert!(app.work.calculated(), "{name}");
        assert_eq!(app.work.run.case.input.speed_kmh, 41.5, "{name}");
    }
}

/// Runs the application until a held preview has ended and the one after it as well.
fn end(app: &mut App, end: Sender<Result<Output, String>>, run: Run) {
    end.send(Ok(Output::Simulation(Box::new(run)))).unwrap();
    app.frame(vec![]);
    std::thread::sleep(Duration::from_millis(200));
    app.frame(vec![]);
    app.finish();
}

#[test]
fn a_finished_preview_keeps_what_was_changed_meanwhile() {
    let mut app = app();
    let old = app.work.run.clone();
    app.work.studio.panel = Some(Panel::Solver);
    app.settle();
    let sender = app.hold_job(true);
    app.click_text("RK4");
    assert_eq!(app.work.draft.method, "rk4");
    end(&mut app, sender, old);
    assert_eq!(app.work.draft.method, "rk4");
    assert!(app.work.calculated());

    let old = app.work.run.clone();
    let sender = app.hold_job(true);
    Arc::make_mut(&mut app.work.setup).lab.map = Some(Map::sample());
    app.work.lab_changed();
    end(&mut app, sender, old);
    assert_eq!(app.work.setup.lab.map, Some(Map::sample()));
    assert!(app.work.calculated());
}

#[test]
fn a_map_file_may_start_with_a_byte_order_mark() {
    let mut app = app();
    let file = app.dir.path().join("map.json");
    let text = serde_json::to_string(&Map::sample()).unwrap();
    for mark in ["", "\u{feff}"] {
        std::fs::write(&file, format!("{mark}{text}")).unwrap();
        app.work.load_map(&file, false).unwrap();
        assert_eq!(app.work.setup.lab.map, Some(Map::sample()));
    }
}
