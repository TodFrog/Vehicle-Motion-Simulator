use crate::testkit::{App, driver};
use eframe::egui::Key;
use std::fs;

const LEAVE: &str = "저장 없이 종료";
const KEEP: &str = "모두 이 PC에 보관하고 종료";
const BACK: &str = "돌아가기";

/// The application with its own wheel folder and this many recordings that are in no file.
fn app(recordings: usize) -> App {
    let mut app = App::with_files(&["vms"], tempfile::tempdir().unwrap());
    app.finish();
    for i in 0..recordings {
        add(&mut app, i);
    }
    app
}
fn add(app: &mut App, i: usize) {
    let mut driver = driver();
    driver.samples[1].steering = 0.01 * i as f64;
    app.work.equipment.recordings.put_back(driver, false);
}
/// Enough frames for everything that follows by itself.
fn wait(app: &mut App) {
    for _ in 0..6 {
        app.frame(vec![]);
    }
}
fn is_open(app: &mut App) -> bool {
    wait(app);
    !app.window.closed && !app.sees(LEAVE) && app.work.can_request_run()
}

#[test]
fn an_idle_window_closes_at_once() {
    let mut app = app(0);
    app.close();
    assert!(app.window.closed);
}

#[test]
fn a_running_job_ends_before_the_window_closes() {
    let mut app = app(0);
    let end = app.hold_job(false);
    app.close();
    wait(&mut app);
    assert!(app.work.job.as_ref().unwrap().stopped());
    assert!(!app.window.closed && !app.work.can_request_run());
    end.send(Err("CANCELLED".into())).unwrap();
    wait(&mut app);
    assert!(app.window.closed);
}

#[test]
fn going_back_keeps_the_window_open_and_the_application_usable() {
    for running in [false, true] {
        for escape in [false, true] {
            let mut app = app(1);
            let end = running.then(|| app.hold_job(false));
            app.close();
            assert!(!app.window.closed && app.sees(LEAVE));
            if escape {
                app.key(Key::Escape);
            } else {
                app.click_text(BACK);
            }
            if let Some(end) = end {
                end.send(Err("CANCELLED".into())).unwrap();
            }
            assert!(is_open(&mut app), "{running} {escape}");
            assert_eq!(app.work.equipment.recordings.unsaved(), 1);
            // The next request asks again.
            app.close();
            assert!(!app.window.closed && app.sees(LEAVE));
            app.click_text(LEAVE);
            wait(&mut app);
            assert!(app.window.closed);
        }
    }
}

#[test]
fn a_failed_save_keeps_the_window_open() {
    for running in [false, true] {
        let mut app = app(2);
        let folder = app.dir.path().join("user/wheel");
        fs::create_dir_all(&folder).unwrap();
        // A file where the folder of the recordings has to be.
        fs::write(folder.join("recordings"), "").unwrap();
        let end = running.then(|| app.hold_job(false));
        app.close();
        app.click_text(KEEP);
        if let Some(end) = end {
            end.send(Err("CANCELLED".into())).unwrap();
        }
        wait(&mut app);
        let error = app.work.error.take().unwrap();
        assert!(error.contains("종료하지 않았습니다"), "{error}");
        assert!(is_open(&mut app), "{running}");
        assert_eq!(app.work.equipment.recordings.unsaved(), 2);
        // Without the obstacle everything is written before the window closes.
        fs::remove_file(folder.join("recordings")).unwrap();
        app.close();
        app.click_text(KEEP);
        wait(&mut app);
        assert!(app.window.closed);
        assert_eq!(app.work.equipment.recordings.unsaved(), 0);
        assert_eq!(fs::read_dir(folder.join("recordings")).unwrap().count(), 2);
    }
}

#[test]
fn a_recording_made_after_the_answer_is_not_lost() {
    let mut app = app(1);
    let end = app.hold_job(false);
    app.close();
    app.click_text(LEAVE);
    wait(&mut app);
    assert!(!app.window.closed && !app.sees(LEAVE));
    add(&mut app, 7);
    end.send(Err("CANCELLED".into())).unwrap();
    wait(&mut app);
    assert!(!app.window.closed && app.sees(LEAVE));
    app.click_text(LEAVE);
    wait(&mut app);
    assert!(app.window.closed);
}

/// Changes an input while a job is running, so that a preview waits for the end of that job.
fn edit_during_a_job(
    app: &mut App,
) -> std::sync::mpsc::Sender<Result<crate::work::Output, String>> {
    assert!(app.work.choices.auto_preview && app.work.calculated());
    let end = app.hold_job(true);
    app.work.draft.input.speed_kmh += 5.;
    app.work.edited();
    std::thread::sleep(std::time::Duration::from_millis(200));
    end
}

#[test]
fn a_waiting_preview_does_not_keep_a_closing_window_open() {
    let mut app = App::with_files(&["vms", "--preview"], tempfile::tempdir().unwrap());
    app.finish();
    let end = edit_during_a_job(&mut app);
    app.close();
    end.send(Err("CANCELLED".into())).unwrap();
    app.frame(vec![]);
    assert!(app.work.job.is_none(), "a new preview has started");
    wait(&mut app);
    assert!(app.window.closed);
}

#[test]
fn a_waiting_preview_runs_after_going_back() {
    let mut app = App::with_files(&["vms", "--preview"], tempfile::tempdir().unwrap());
    app.finish();
    add(&mut app, 0);
    let end = edit_during_a_job(&mut app);
    app.close();
    app.click_text(LEAVE);
    // One more recording, so that the end of the job brings a second question.
    add(&mut app, 1);
    end.send(Err("CANCELLED".into())).unwrap();
    wait(&mut app);
    assert!(!app.window.closed && app.sees(LEAVE));
    assert!(app.work.job.is_none(), "a new preview has started");
    app.click_text(BACK);
    wait(&mut app);
    app.finish();
    assert!(!app.window.closed && app.work.calculated());
}
