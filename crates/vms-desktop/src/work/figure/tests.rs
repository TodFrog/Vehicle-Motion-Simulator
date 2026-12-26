use super::*;
use crate::testkit::App;

fn trace() -> Trace {
    let mut app = App::open(&["vms", "--preview"]);
    app.finish();
    Trace::new(&app.work.run, [Signal::Speed, Signal::Pitch])
}

#[test]
fn every_sample_uses_the_display_units_and_time() {
    let mut trace = trace();
    let input: serde_json::Value = serde_json::from_slice(&trace.json().unwrap()).unwrap();
    assert!(input["run_id"].is_null());
    assert_eq!(input["signals"][0]["id"], "speed");
    assert_eq!(input["signals"][0]["unit"], "km/h");
    assert_eq!(input["signals"][1]["unit"], "°");
    let last = trace.samples.len() - 1;
    assert_eq!(input["time_s"].as_array().unwrap().len(), last + 1);
    for i in [0, last / 2, last] {
        assert!((input["time_s"][i].as_f64().unwrap() - trace.samples[i].time_s).abs() < 1e-12);
        for (n, id) in trace.signals.iter().enumerate() {
            let value = input["signals"][n]["values"][i].as_f64().unwrap();
            assert!((value - (id.row().at)(&trace.samples[i])).abs() < 1e-10);
        }
    }
    Arc::make_mut(&mut trace.samples)[1].time_s = 0.;
    assert!(trace.json().is_err());
}

#[test]
fn a_late_result_is_discarded_but_a_write_in_progress_is_reported() {
    for saving in [false, true] {
        let (tx, rx) = mpsc::channel();
        let job = Job {
            rx,
            cancel: Arc::default(),
        };
        if saving {
            job.cancel.set(Decision::Save).unwrap();
        }
        job.stop();
        tx.send(Ok(Output::Saved("figure.png".into()))).unwrap();
        assert_eq!(job.poll().unwrap().is_ok(), saving);
    }
}

#[test]
fn saving_a_preview_never_replaces_a_file_or_writes_after_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let trace = trace();
    let stop = Control::new();
    let path = dir.path().join("선택 & '그래프'.png");
    let save = |data: u8| {
        render::run(
            &trace,
            Task::SavePng(path.clone(), Arc::new(vec![data])),
            &Control::new(),
        )
    };
    assert!(save(1).is_ok());
    assert!(save(2).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), [1]);
    stop.set(Decision::Cancel).unwrap();
    let new = dir.path().join("cancel.png");
    assert!(render::run(&trace, Task::SavePng(new.clone(), Arc::default()), &stop).is_err());
    assert!(!new.exists());
}

#[test]
#[ignore = "requires a local Python with Matplotlib"]
fn python_figures_smoke() {
    let dir = tempfile::tempdir().unwrap();
    let trace = trace();
    let run = |task| render::run(&trace, task, &Control::new()).unwrap();
    let Output::Preview(_, bytes, image) = run(Task::Preview(Engine::Matplotlib)) else {
        panic!()
    };
    assert_eq!(image.size, [1600, 1000]);
    assert!(bytes.starts_with(b"\x89PNG"));
    let sheet = dir.path().join("차트.xlsx");
    run(Task::Excel(sheet.clone()));
    assert!(std::fs::read(sheet).unwrap().starts_with(b"PK"));
    let script = dir.path().join("vms_plot.m");
    run(Task::Script(script.clone()));
    assert!(std::fs::read_to_string(script).unwrap().contains("vms_png"));
}

#[test]
#[ignore = "requires local Python and MATLAB"]
fn matlab_figure_smoke() {
    let result = render::run(&trace(), Task::Preview(Engine::Matlab), &Control::new()).unwrap();
    assert!(matches!(result, Output::Preview(..)));
}
