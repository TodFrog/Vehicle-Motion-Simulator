use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use vms_lab::{
    experiment::{Driver, Ecu, Lab, Pedals, simulate},
    session::{self, Listed, Session},
    world::Example,
};
use vms_runner::{
    digest,
    full::{self, Case},
};

fn example() -> Session {
    let mut case = full::parse(include_bytes!("../../../examples/full/aero.json")).unwrap();
    case.duration_us = 120_000;
    let world = Example::Following.world(&case.params, case.input.speed_kmh, 2, true);
    Session {
        case,
        lab: Lab {
            world,
            ecu: Some(Ecu::default()),
            driver: None,
            ..Default::default()
        },
        vehicle_label: Some("시험 SUV".into()),
    }
}

#[test]
fn full_case_contract_is_preserved_inside_strict_session() {
    let input = example();
    let bytes = input.encode().unwrap();
    assert_eq!(Session::decode(&bytes).unwrap(), input);
    let mut v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["case"], input.case.to_json());
    for (field, bad) in [
        ("schema_version", json!("2.0")),
        ("kind", json!("lab")),
        ("unknown", json!(1)),
        ("vehicle_label", json!("C:/driver.csv")),
        ("vehicle_label", Value::Null),
        ("lab", json!({"driver":{}})),
        ("lab", json!([])),
    ] {
        let mut next = v.clone();
        next[field] = bad;
        assert!(
            Session::decode(next.to_string().as_bytes()).is_err(),
            "{field}"
        );
    }
    v["case"]["model"]["version"] = json!("1.2.0");
    assert!(Session::decode(v.to_string().as_bytes()).is_err());
    let text = String::from_utf8(bytes).unwrap();
    for bad in [
        text.replacen("\"speed_kmh\":", "\"speed_kmh\":10,\"speed_kmh\":", 1),
        text.replacen("\"lab\":", "\"lab\":{},\"lab\":", 1),
        format!("{text}{{}}"),
    ] {
        assert!(Session::decode(bad.as_bytes()).is_err());
    }
}

#[test]
#[ignore = "writes a full 40,001-frame run to temporary storage"]
fn maximum_ticks_streaming_round_trip() {
    let dir = tempdir().unwrap();
    let case = Case {
        duration_us: 40_000_000,
        ..Case::default()
    };
    let world = Example::Following.world(&case.params, case.input.speed_kmh, 12, false);
    let input = Session {
        case,
        lab: Lab {
            world,
            ..Default::default()
        },
        vehicle_label: None,
    };
    let result = simulate(&input.case, &input.lab, || false).unwrap();
    let path = session::save_run(dir.path(), &input, &result).unwrap();
    let count = |name: &str| fs::metadata(path.join(name)).unwrap().len();
    eprintln!(
        "signals={} frames={}",
        count("signals.csv"),
        count("frames.jsonl")
    );
    assert_eq!(session::load_run(&path).unwrap(), input);
}

#[test]
fn driver_csv_is_strict_numeric_unique_and_does_not_replace_existing_files() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("driver.csv");
    let driver = Driver {
        samples: vec![
            Pedals::default(),
            Pedals {
                time_s: 0.12,
                steering: -0.123456789012345,
                throttle: 1.,
                brake: 0.25,
            },
        ],
        ..Driver::default()
    };
    session::write_driver(&path, &driver).unwrap();
    assert!(session::write_driver(&path, &driver).is_err());
    assert_eq!(session::read_driver(&path).unwrap(), driver);
    let mut input = example();
    input.lab.world.acc = None;
    input.lab.driver = Some(Driver {
        steer_scale_deg: 30.,
        ..driver
    });
    assert_eq!(Session::decode(&input.encode().unwrap()).unwrap(), input);
    let header = "time_s,steering,throttle,brake";
    fs::write(
        &path,
        format!("\u{feff}{header}\r\n0,0,0,0\r\n0.12,-1,1,0\r\n"),
    )
    .unwrap();
    assert_eq!(
        session::read_driver(&path).unwrap().samples[1].steering,
        -1.
    );
    for bad in [
        "",
        "1,0,0",
        "1,0,0,0,0",
        "1,0,NaN,0",
        "1,1.01,0,0",
        "1,0,0,-1",
        "0,0,0,0",
        "1,0,0,0\n\n",
        "1,\"0\",0,0",
        "1, 0,0,0",
    ] {
        fs::write(&path, format!("{header}\n0,0,0,0\n{bad}")).unwrap();
        assert!(session::read_driver(&path).is_err(), "{bad}");
    }
    fs::write(&path, "time_s,steer,throttle,brake\n0,0,0,0\n1,0,0,0").unwrap();
    assert!(session::read_driver(&path).is_err());
    assert!(session::write_driver(&dir.path().join("empty.csv"), &Driver::default()).is_err());
}

#[test]
fn saved_signals_match_the_existing_runner_byte_for_byte() {
    let dir = tempdir().unwrap();
    for mut case in [
        Case::default(),
        full::parse(include_bytes!("../../../examples/full/advanced.json")).unwrap(),
        example().case,
    ] {
        case.duration_us = 120_000;
        let normal = full::run(dir.path(), &case, None, None).unwrap();
        let expected = dir
            .path()
            .join(normal["run_id"].as_str().unwrap())
            .join("signals.csv");
        let input = Session {
            case,
            lab: Lab::default(),
            vehicle_label: None,
        };
        let output = simulate(&input.case, &input.lab, || false).unwrap();
        let path = session::save_run(dir.path(), &input, &output).unwrap();
        assert_eq!(
            fs::read(path.join("signals.csv")).unwrap(),
            fs::read(expected).unwrap()
        );
        assert_eq!(session::load_run(&path).unwrap(), input);
    }
}

#[test]
fn a_list_of_runs_needs_neither_the_session_nor_the_signals() {
    let dir = tempdir().unwrap();
    let mut input = example();
    input.case.case_id = "follow-1".into();
    let result = simulate(&input.case, &input.lab, || false).unwrap();
    let run = session::save_run(dir.path(), &input, &result).unwrap();
    let id = run.file_name().unwrap().to_str().unwrap().to_owned();
    let list = || session::recent(dir.path(), 12);
    let listed = |case_id: Option<&str>| {
        let (id, case_id) = (id.clone(), case_id.map(str::to_owned));
        vec![Listed { id, case_id }]
    };
    assert_eq!(list(), listed(Some("follow-1")));
    let manifest = fs::read(run.join("manifest.json")).unwrap();
    fs::write(run.join("manifest.json"), [&manifest[..], b" "].concat()).unwrap();
    assert_eq!(list(), []);
    fs::write(run.join("manifest.json"), &manifest).unwrap();
    let signals = fs::read(run.join("signals.csv")).unwrap();
    assert_eq!(session::read_signals(&run).unwrap(), signals);

    fs::write(run.join("signals.csv"), &signals[1..]).unwrap();
    assert!(session::read_signals(&run).is_err());
    fs::write(run.join("session.json"), "{}").unwrap();
    assert_eq!(list(), listed(None));
    fs::remove_file(run.join("manifest.sha256")).unwrap();
    assert_eq!(list(), []);
}

#[test]
fn a_list_of_runs_has_the_newest_finished_runs_of_the_runner() {
    let dir = tempdir().unwrap();
    let model = example().case.model();
    let write = |folder: &str, id: &str, status: &str, model: &str| {
        let path = dir.path().join(folder);
        fs::create_dir(&path).unwrap();
        let header = json!({"run_id":id,"status":status,"model":model,"case_id":"plain"});
        fs::write(path.join("manifest.json"), header.to_string()).unwrap();
    };
    write("run-1", "run-1", "succeeded", model);
    write("req-2", "req-2", "succeeded", model);
    write("run-3", "run-1", "succeeded", model);
    write("run-4", "run-4", "failed", model);
    write("run-5", "run-5", "succeeded", "another");
    write("other", "other", "succeeded", model);
    fs::create_dir(dir.path().join("run-6")).unwrap();
    let mut ids: Vec<_> = session::recent(dir.path(), 12)
        .into_iter()
        .map(|run| (run.id, run.case_id.unwrap()))
        .collect();
    ids.sort();
    let plain = |id: &str| (id.to_owned(), "plain".to_owned());
    assert_eq!(ids, [plain("req-2"), plain("run-1")]);
    assert_eq!(session::recent(dir.path(), 1).len(), 1);
    assert_eq!(session::recent(&dir.path().join("missing"), 12), []);
    assert!(session::run_folder(dir.path(), "lab-1/../run-1").is_err());
}

#[test]
fn runs_with_the_same_file_time_are_listed_by_their_start() {
    let dir = tempdir().unwrap();
    let input = example();
    let result = simulate(&input.case, &input.lab, || false).unwrap();
    let lab = session::save_run(dir.path(), &input, &result).unwrap();
    let lab = lab.file_name().unwrap().to_str().unwrap().to_owned();
    let model = input.case.model();
    // The last two started at the same moment. The key of a request tells nothing about the time.
    let later = "run-ffffffffffffffff-1";
    let plain = ["req-f", later, "run-10-1", "run-2-1", "run-2-2"];
    for id in plain {
        let path = dir.path().join(id);
        fs::create_dir(&path).unwrap();
        let header = json!({"run_id":id,"status":"succeeded","model":model,"case_id":"plain"});
        fs::write(path.join("manifest.json"), header.to_string()).unwrap();
    }
    let time = |id: &str, seconds: u64| {
        let file = fs::File::options()
            .write(true)
            .open(dir.path().join(id).join("manifest.json"))
            .unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap();
    };
    let list = || -> Vec<_> {
        let runs = session::recent(dir.path(), 12).into_iter();
        runs.map(|run| run.id).collect()
    };
    for id in plain.into_iter().chain([&*lab]) {
        time(id, 1_000_000_000);
    }
    let expected = [later, &lab, "run-10-1", "run-2-2", "run-2-1", "req-f"];
    assert_eq!(list(), expected);
    // The file time comes first.
    time("run-2-1", 1_000_000_001);
    assert_eq!(list()[..2], ["run-2-1", later]);
}

#[test]
fn incomplete_mixed_or_modified_experiments_are_rejected() {
    let dir = tempdir().unwrap();
    let mut input = example();
    let mut result = simulate(&input.case, &input.lab, || false).unwrap();
    input.lab.world.seed += 1;
    assert!(session::save_run(dir.path(), &input, &result).is_err());
    input.lab.world.seed -= 1;
    input.case.input.speed_kmh += 1.;
    assert!(session::save_run(dir.path(), &input, &result).is_err());
    input.case.input.speed_kmh -= 1.;
    let run = session::save_run(dir.path(), &input, &result).unwrap();
    let second = session::save_run(dir.path(), &input, &result).unwrap();
    assert_ne!(run, second);
    result.samples.pop();
    assert!(session::save_run(dir.path(), &input, &result).is_err());
    assert_eq!(session::load_run(&run).unwrap(), input);
    let lines = fs::read_to_string(run.join("frames.jsonl")).unwrap();
    let frames: Vec<Value> = lines
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(frames.len(), 121);
    assert_eq!(frames[60]["sensors"][0]["fresh"], true);
    assert!(frames[61]["sensors"][0].get("detections").is_none());
    assert_eq!(
        frames[60]["commands"]["drive_nm"],
        json!(result.frames[60].commands.drive_nm)
    );
    for name in [
        "session.json",
        "signals.csv",
        "frames.jsonl",
        "stats.json",
        "manifest.json",
        "manifest.sha256",
    ] {
        let path = run.join(name);
        let bytes = fs::read(&path).unwrap();
        let mut bad = bytes.clone();
        bad[0] ^= 1;
        fs::write(&path, bad).unwrap();
        assert!(session::load_run(&run).is_err(), "{name}");
        fs::write(&path, bytes).unwrap();
    }
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(run.join("manifest.json")).unwrap()).unwrap();
    manifest["app_version"] = json!("0.4.0");
    let wrong = serde_json::to_vec(&manifest).unwrap();
    fs::write(run.join("manifest.json"), &wrong).unwrap();
    fs::write(run.join("manifest.sha256"), digest(&wrong)).unwrap();
    assert!(session::load_run(&run).is_err());
    fs::remove_file(second.join("manifest.sha256")).unwrap();
    assert!(session::load_run(&second).is_err());
}
