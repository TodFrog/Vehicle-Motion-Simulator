//! From a case to a stored experiment, with the CLI alone.
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::TempDir;

struct Sandbox(TempDir);
impl Sandbox {
    /// Holds case.json: a sedan at 50 km/h for 2 s.
    fn new() -> Self {
        let s = Self(tempfile::tempdir().unwrap());
        s.ok(&[
            "create",
            "--scenario",
            "bump-both",
            "--speed-kmh",
            "50",
            "--duration-s",
            "2",
            "--out",
            "case.json",
        ]);
        s
    }
    fn path(&self) -> &Path {
        self.0.path()
    }
    fn invoke(&self, args: &[&str], stdin: &[u8]) -> (i32, Value, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vms"))
            .current_dir(self.path())
            .args(args)
            .arg("--json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A rejected command may close stdin first.
        let _ = child.stdin.take().unwrap().write_all(stdin);
        let out = child.wait_with_output().unwrap();
        (
            out.status.code().unwrap(),
            serde_json::from_slice(&out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }
    fn ok(&self, args: &[&str]) -> Value {
        let (exit, body, _) = self.invoke(args, b"");
        assert_eq!(exit, 0, "{args:?}: {body}");
        body
    }
    fn fail(&self, args: &[&str], code: &str) -> Value {
        let (exit, body, _) = self.invoke(args, b"");
        assert_ne!(exit, 0, "{args:?}");
        assert_eq!(body["error"]["code"], code, "{args:?}: {body}");
        body
    }
    fn json(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.path().join(name)).unwrap()).unwrap()
    }
    /// A lead car 10 m ahead at 50 km/h, recorded for 1 s.
    fn traffic(&self) {
        let mut csv = String::from(
            "time_s,actor_id,kind,x_m,y_m,z_m,yaw_rad,world_vx_mps,world_vy_mps,length_m,width_m,height_m\n",
        );
        let v = 50. / 3.6;
        for i in 0..=10 {
            let t = f64::from(i) / 10.;
            csv += &format!("{t},lead,sedan,{},0,0,0,{v},0,4.7,1.8,1.5\n", 10. + v * t);
        }
        let meta = json!({"schema_version":"1.0","kind":"traffic","format":"vms-traffic@1",
            "csv":"lead.csv","csv_sha256":vms_runner::digest(csv.as_bytes()),"rows":11,
            "step_us":100000,"samples":11,"actors":1,
            "frame":"world_x_forward_y_left_z_up","reference":"box_bottom_center",
            "origin":{"x_m":0,"y_m":0,"z_m":0,"yaw_rad":0},
            "source":{"tool":"test","tool_version":"1","data_origin":"synthetic"}});
        fs::write(self.path().join("lead.csv"), csv).unwrap();
        fs::write(self.path().join("lead.json"), meta.to_string()).unwrap();
    }
}

#[test]
fn map_layout_and_route_are_replayable_without_the_external_map() {
    let s = Sandbox::new();
    s.ok(&["map", "sample", "--out", "road.json"]);
    for (layout, count) in [
        ("tesla-model-3-current", 7),
        ("tesla-model-3-current-bumper", 8),
        ("hyundai-ioniq-5-drive", 6),
    ] {
        let value = s.ok(&[
            "lab-init",
            "case.json",
            "--map",
            "road.json",
            "--route",
            "main",
            "--layout",
            layout,
        ]);
        assert_eq!(
            value["lab"]["world"]["sensors"].as_array().unwrap().len(),
            count
        );
        assert_eq!(value["lab"]["follow_route"]["road_id"], "main");
    }
    s.ok(&[
        "lab-init",
        "case.json",
        "--map",
        "road.json",
        "--route",
        "main",
        "--layout",
        "hyundai-ioniq-5-drive",
        "--out",
        "mapped.json",
    ]);
    fs::remove_file(s.path().join("road.json")).unwrap();
    let run = s.ok(&["lab", "mapped.json", "--runs-dir", "out"]);
    assert_eq!(run["status"], "succeeded");
    let dir = run["run_dir"].as_str().unwrap();
    assert_eq!(s.ok(&["lab", dir, "--check"])["status"], "intact");
}

#[test]
fn scenes_keep_the_case_and_advise_on_duration() {
    let s = Sandbox::new();
    let case = s.json("case.json");
    for scene in ["follow", "brake", "cut-in"] {
        let file = format!("{scene}.json");
        let made = s.ok(&[
            "lab-init",
            "case.json",
            "--scene",
            scene,
            "--acc",
            "--vehicle-label",
            "시험차 A",
            "--out",
            &file,
        ]);
        assert_eq!(made["status"], "created");
        assert!(
            made["notes"][0]
                .as_str()
                .unwrap()
                .contains("2 s and was not changed")
        );
        let session = s.json(&file);
        assert_eq!(session["case"], case);
        assert_eq!(session["vehicle_label"], "시험차 A");
        assert_eq!(session["lab"]["world"]["acc"]["set_speed_kmh"], 50.);
        assert_eq!(
            session["lab"]["world"]["sensors"].as_array().unwrap().len(),
            1
        );
        // The pipe carries the same session as the file.
        let (exit, piped, note) = s.invoke(
            &[
                "lab-init",
                "-",
                "--scene",
                scene,
                "--acc",
                "--vehicle-label",
                "시험차 A",
            ],
            case.to_string().as_bytes(),
        );
        assert_eq!((exit, &piped), (0, &session));
        assert!(note.starts_with("note: "));
        let checked = s.ok(&["lab", &file, "--check"]);
        assert_eq!(checked["status"], "valid");
        assert_eq!(checked["summary"], made["summary"]);
    }
    assert!(!s.path().join("runs").exists());
}

#[test]
fn recorded_traffic_runs_and_stored_results_are_verified() {
    let s = Sandbox::new();
    s.traffic();
    let made = s.ok(&[
        "lab-init",
        "case.json",
        "--traffic",
        "lead.csv",
        "--ecu-period-us",
        "10000",
        "--delay-us",
        "2000",
        "--out",
        "session.json",
    ]);
    assert!(
        made["notes"][0]
            .as_str()
            .unwrap()
            .contains("gone after 1 s")
    );
    let ecu = json!({"period_us":10000,"delay_us":2000,"deadline_us":10000});
    assert_eq!(made["summary"]["ecu"], ecu);
    // The session is self-contained: the recording is no longer needed.
    fs::remove_file(s.path().join("lead.csv")).unwrap();

    let run = |args: &[&str]| s.ok(&[&["lab", "session.json", "--runs-dir", "out"], args].concat());
    let (a, b) = (run(&[]), run(&[]));
    assert_eq!(a["status"], "succeeded");
    assert_eq!(
        (&a["backend"], &a["precision"]),
        (&json!("cpu"), &json!("f64"))
    );
    assert_eq!(a["summary"], made["summary"]);
    assert_eq!(a["stats"], b["stats"]);
    assert_ne!(a["run_dir"], b["run_dir"]);
    assert!(a["timing"]["elapsed_s"].as_f64().unwrap() > 0.);
    assert_eq!(a["stats"]["computations"], 201);
    assert!(a["stats"]["detections"].as_u64().unwrap() > 0);
    // Front overhang differs by body, so only bound the initial bumper gap.
    let gap = a["stats"]["min_gap_m"].as_f64().unwrap();
    assert!((5.0..6.5).contains(&gap), "{gap}");

    let dir = a["run_dir"].as_str().unwrap();
    let intact = s.ok(&["lab", dir, "--check"]);
    assert_eq!(intact["status"], "intact");
    assert_eq!(intact["summary"], made["summary"]);
    s.fail(&["lab", dir], "INVALID_ARGUMENT");

    // Every stored file is covered: a changed byte or a missing file is found.
    let full = s.path().join(dir);
    let names: Vec<_> = fs::read_dir(&full)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(names.len() > 1);
    for path in names {
        let original = fs::read(&path).unwrap();
        let mut edited = original.clone();
        let middle = edited.len() / 2;
        edited[middle] ^= 1;
        fs::write(&path, edited).unwrap();
        s.fail(&["lab", dir, "--check"], "INTEGRITY_ERROR");
        fs::remove_file(&path).unwrap();
        s.fail(&["lab", dir, "--check"], "INTEGRITY_ERROR");
        fs::write(&path, original).unwrap();
    }
    s.ok(&["lab", dir, "--check"]);
}

#[test]
fn recorded_pedals_drive_the_car() {
    let s = Sandbox::new();
    fs::write(
        s.path().join("driver.csv"),
        "time_s,steering,throttle,brake\n0,0,0,0\n0.5,0,0,0.5\n2,0,0,0.5\n",
    )
    .unwrap();
    s.ok(&[
        "lab-init",
        "case.json",
        "--driver",
        "driver.csv",
        "--out",
        "session.json",
    ]);
    let run = s.ok(&["lab", "session.json"]);
    assert_eq!(run["summary"]["driver"], true);
    assert_eq!(run["summary"]["sensors"], json!([]));
    s.fail(
        &["lab-init", "case.json", "--driver", "driver.csv", "--acc"],
        "INVALID_ARGUMENT",
    );
}

#[test]
fn refuses_changes_conflicts_and_unusable_input() {
    let s = Sandbox::new();
    s.traffic();
    let init = |rest: &[&str], code| s.fail(&[&["lab-init", "case.json"], rest].concat(), code);
    init(
        &["--traffic", "lead.csv", "--scene", "follow"],
        "INVALID_ARGUMENT",
    );
    init(&["--scene", "swerve"], "INVALID_ARGUMENT");
    init(&["--acc", "--sensors", "0"], "INVALID_INPUT");
    init(&["--sensors", "13"], "INVALID_INPUT");
    init(&["--ecu-period-us", "1500"], "INVALID_INPUT");
    init(&["--deadline-us", "20001"], "INVALID_INPUT");
    init(&["--traffic", "missing.csv"], "INVALID_INPUT");
    init(&["--vehicle-label", "a/b"], "INVALID_INPUT");

    let before = fs::read(s.path().join("case.json")).unwrap();
    init(&["--out", "case.json"], "ALREADY_EXISTS");
    assert_eq!(fs::read(s.path().join("case.json")).unwrap(), before);

    // A changed recording and an ordinary case are not sessions.
    let mut csv = fs::read(s.path().join("lead.csv")).unwrap();
    csv.push(b'\n');
    fs::write(s.path().join("lead.csv"), csv).unwrap();
    init(&["--traffic", "lead.csv"], "INVALID_INPUT");
    s.fail(&["lab", "case.json"], "INVALID_INPUT");
    s.fail(&["lab", "missing.json"], "IO_ERROR");
    assert!(!s.path().join("runs").exists());
}
