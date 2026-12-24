//! The list of the saved runs and its refresh button.
use super::*;
use crate::testkit::App;
use std::{path::Path, sync::mpsc};

/// Saves a run without the application, as the command line does.
fn save(root: &Path) -> String {
    // The list is sorted by time, and the clock of a file can stand still for 16 ms.
    std::thread::sleep(Duration::from_millis(20));
    let (receipt, _) = runner::full::run_with_trace(root, &Case::default()).unwrap();
    receipt["run_id"].as_str().unwrap().to_owned()
}

fn ids(app: &App) -> Vec<String> {
    let runs = app.work.history.runs.iter();
    runs.map(|run| run.id.clone()).collect()
}

#[test]
fn the_refresh_button_reads_the_list_beside_the_frames() {
    let dir = tempfile::tempdir().unwrap();
    let first = save(&dir.path().join("runs"));
    let mut app = App::with_files(&["vms", "--fresh"], dir);
    let second = save(&app.work.root);
    let texts = app.texts();
    let (_, title) = texts.iter().find(|(t, _)| t == "최근 실행").unwrap();
    app.click((209., title.center().y));
    // Not read in the frame of the click.
    assert_eq!(ids(&app), [first.as_str()]);
    let start = Instant::now();
    while ids(&app).len() == 1 {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(3));
        app.frame(vec![]);
    }
    assert_eq!(ids(&app), [second, first]);
    assert!(app.work.renewed_history.is_none() && app.work.error.is_none());
}

#[test]
fn a_late_list_does_not_replace_a_newer_one() {
    let mut app = App::open(&["vms", "--preview"]);
    app.finish();
    let read = |app: &App| History::read(&app.work.root);
    // The button is clicked first, then a job ends that saved a run.
    let late = read(&app);
    let first = save(&app.work.root);
    let run = app.work.run.clone();
    let end_job = |app: &mut App, history| {
        let job = app.hold_job(false);
        let (run, history) = (Box::new(run.clone()), Some(history));
        job.send(Ok(Output::Simulation { run, history })).unwrap();
        app.finish();
    };
    let list = read(&app);
    end_job(&mut app, list);
    assert_eq!(ids(&app), [first.as_str()]);
    let renew = |app: &mut App, list| {
        let (send, receive) = mpsc::channel();
        app.work.renewed_history = Some(receive);
        send.send(list).unwrap();
        app.frame(vec![]);
    };
    renew(&mut app, late);
    assert_eq!(ids(&app), [first.as_str()]);

    // The other way round, the list of the job is the late one.
    let late = read(&app);
    let second = save(&app.work.root);
    let list = read(&app);
    renew(&mut app, list);
    assert_eq!(ids(&app), [second.as_str(), &first]);
    end_job(&mut app, late);
    assert_eq!(ids(&app), [second, first]);
}
