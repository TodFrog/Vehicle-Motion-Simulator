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

const SIZES: [Vec2; 2] = [vec2(1060., 680.), vec2(1500., 900.)];

#[test]
fn every_page_can_be_clicked_and_the_chosen_test_is_always_shown() {
    for size in SIZES {
        let mut app = App::sized(&["vms", "--fresh"], size, crate::testkit::Part::Everything);
        // A saved run must not push a page away.
        save(&app.work.root);
        app.work.history = History::read(&app.work.root);
        for page in PAGES {
            app.click_text(page.menu);
            assert_eq!(app.work.section, page.id, "{size:?}");
        }
        for title in ["시험 설정", "환경과 장비", "빠른 선택", "최근 실행"] {
            assert!(app.sees(title), "{title} {size:?}");
        }
        for id in QUICK.into_iter().chain(["wave-roll"]) {
            let index = PRESETS.iter().position(|test| test.id == id).unwrap();
            let ctx = app.window.ctx.clone();
            app.work.select_scenario(&ctx, index);
            app.finish();
            let left = size.x * 0.2;
            let title = PRESETS[index].title;
            let texts = app.texts();
            let shown = texts
                .iter()
                .any(|(text, r)| text == title && r.right() < left && r.top() > 140.);
            assert!(shown, "{title} {size:?}");
        }
    }
}

#[test]
fn a_long_list_of_runs_scrolls_to_its_end_in_the_smallest_window() {
    let mut app = App::sized(
        &["vms", "--fresh"],
        SIZES[0],
        crate::testkit::Part::Everything,
    );
    let first = save(&app.work.root);
    for _ in 0..7 {
        save(&app.work.root);
    }
    app.work.history = History::read(&app.work.root);
    app.settle();
    let list = |app: &mut App| {
        let out = app.frame(vec![]);
        let texts: Vec<_> = crate::testkit::texts(&out).collect();
        let (_, heading, _) = texts.iter().find(|(t, ..)| *t == "최근 실행").unwrap();
        let rows = texts
            .iter()
            .filter(|(_, r, clip)| {
                r.right() < 176. && r.top() > heading.bottom() && clip.contains_rect(*r)
            })
            .filter(|(_, r, _)| r.bottom() < 651.)
            .map(|(_, r, _)| r.center());
        rows.collect::<Vec<_>>()
    };
    let rows = list(&mut app);
    assert!(rows.len() >= 2, "{rows:?}");
    app.frame(vec![
        Event::PointerMoved(rows[0]),
        crate::testkit::scroll(-2000.),
    ]);
    for _ in 0..30 {
        app.frame(vec![]);
    }
    let last = *list(&mut app).last().unwrap();
    app.click(last);
    app.finish();
    assert!(app.work.from_history);
    assert_eq!(app.work.run.run_id, Some(first));
}
