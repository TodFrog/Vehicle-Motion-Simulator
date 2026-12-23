//! Sensors of a session, changed with the CLI alone.
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use tempfile::TempDir;

struct Sandbox(TempDir);
impl Sandbox {
    /// Holds s.json: a braking car ahead, one radar, an ACC and a controller
    /// clock, so there is much that must survive.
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
        s.ok(&[
            "lab-init",
            "case.json",
            "--scene",
            "brake",
            "--acc",
            "--ecu-period-us",
            "10000",
            "--vehicle-label",
            "시험차 A",
            "--out",
            "s.json",
        ]);
        s
    }
    fn invoke(&self, args: &[&str], stdin: &[u8]) -> (i32, Value, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vms"))
            .current_dir(self.0.path())
            .args(args)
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
    fn fail(&self, args: &[&str], code: &str) -> String {
        let (exit, body, _) = self.invoke(args, b"");
        assert_ne!(exit, 0, "{args:?}");
        assert_eq!(body["error"]["code"], code, "{args:?}: {body}");
        body["error"]["message"].as_str().unwrap().to_owned()
    }
    fn text(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.path().join(name)).unwrap()
    }
    fn json(&self, name: &str) -> Value {
        serde_json::from_slice(&self.text(name)).unwrap()
    }
}
fn sensors(session: &Value) -> &Vec<Value> {
    session["lab"]["world"]["sensors"].as_array().unwrap()
}
/// The session without its sensors.
fn rest(mut session: Value) -> Value {
    session["lab"]["world"]["sensors"] = json!([]);
    session
}

#[test]
fn the_list_names_everything_the_commands_accept() {
    let s = Sandbox::new();
    let list = s.ok(&["sensors", "list"]);
    assert_eq!(list["max_sensors"], 12);
    for layout in list["layouts"].as_array().unwrap() {
        let id = layout["id"].as_str().unwrap();
        if id != "hyundai-ioniq-5-parking" {
            let made = s.ok(&["sensors", "apply", "s.json", id]);
            assert_eq!(json!(sensors(&made).len()), layout["sensors"]);
        }
        assert!(
            layout["info"]["assumed"]
                .as_str()
                .is_some_and(|t| !t.is_empty())
        );
    }
    // Every spot once with alternating kinds. All pairs are tested in vms-lab.
    let kinds = list["kinds"].as_array().unwrap().iter().cycle();
    for (spot, kind) in list["spots"].as_array().unwrap().iter().zip(kinds) {
        let (kind, spot) = (kind.as_str().unwrap(), spot["id"].as_str().unwrap());
        let made = s.ok(&["sensors", "add", "s.json", kind, spot]);
        assert_eq!(sensors(&made)[1]["kind"], kind);
    }
}

#[test]
fn single_changes_keep_the_rest_of_the_session() {
    let s = Sandbox::new();
    let (old, text) = (s.json("s.json"), s.text("s.json"));
    let made = s.ok(&[
        "sensors",
        "add",
        "s.json",
        "camera",
        "left-mirror",
        "--out",
        "a.json",
    ]);
    assert_eq!(
        (&made["status"], &made["sensor"]),
        (&json!("created"), &json!("left-mirror-camera"))
    );
    s.ok(&[
        "sensors",
        "edit",
        "a.json",
        "left-mirror-camera",
        "--x",
        "-0.35",
        "--y",
        "-0.9",
        "--z",
        "1.25",
        "--yaw",
        "-75.5",
        "--pitch",
        "-2",
        "--hfov",
        "88",
        "--vfov",
        "44",
        "--range",
        "66",
        "--period-us",
        "30000",
        "--delay-us",
        "0",
        "--out",
        "b.json",
    ]);
    let edited = s.json("b.json");
    let camera = &sensors(&edited)[1];
    assert_eq!(camera["position_m"], json!([-0.35, -0.9, 1.25]));
    for (name, value) in [
        ("yaw_deg", -75.5),
        ("pitch_deg", -2.),
        ("horizontal_fov_deg", 88.),
        ("vertical_fov_deg", 44.),
        ("range_m", 66.),
    ] {
        assert_eq!(camera[name], value, "{name}");
    }
    assert_eq!(
        (&camera["period_us"], &camera["delay_us"]),
        (&json!(30000), &json!(0))
    );

    // Another sensor comes and goes without touching this one.
    s.ok(&[
        "sensors", "add", "b.json", "lidar", "roof", "--out", "c.json",
    ]);
    s.ok(&[
        "sensors",
        "place",
        "c.json",
        "roof-lidar",
        "rear",
        "--out",
        "d.json",
    ]);
    assert_eq!(sensors(&s.json("d.json"))[2]["yaw_deg"], 180.);
    s.ok(&[
        "sensors",
        "remove",
        "d.json",
        "roof-lidar",
        "--out",
        "e.json",
    ]);
    assert_eq!(s.text("e.json"), s.text("b.json"));
    assert_eq!(sensors(&edited)[0], sensors(&old)[0]);
    assert_eq!(rest(edited), rest(old));
    assert_eq!(s.text("s.json"), text);
    s.ok(&["lab", "e.json", "--check"]);
    let shown = s.ok(&["sensors", "inspect", "e.json"]);
    assert_eq!(shown["summary"]["count"], 2);
    assert_eq!(shown["summary"]["acc_sensor"], "front-radar");
    assert_eq!(shown["summary"]["layout"], Value::Null);
}

#[test]
fn a_pipe_carries_the_same_session_as_a_file() {
    let s = Sandbox::new();
    let made = s.ok(&[
        "sensors",
        "apply",
        "s.json",
        "tesla-model-3",
        "--out",
        "a.json",
    ]);
    assert_eq!(made["summary"]["layout"], "tesla-model-3");
    assert_eq!(made["notes"][0], "the ACC now follows sensor front-camera");
    let (exit, piped, notes) = s.invoke(
        &["sensors", "apply", "-", "tesla-model-3"],
        &s.text("s.json"),
    );
    assert_eq!((exit, &piped), (0, &s.json("a.json")));
    assert!(notes.contains("front-camera"), "{notes}");
    let mut old = rest(s.json("s.json"));
    old["lab"]["world"]["acc"]["sensor"] = json!("front-camera");
    assert_eq!(rest(piped), old);
}

#[test]
fn refused_changes_write_nothing() {
    let s = Sandbox::new();
    let text = s.text("s.json");
    let out = ["--out", "x.json"];
    let fail = |args: &[&str], code: &str| {
        let args = [&["sensors"], args, &out[..]].concat();
        let message = s.fail(&args, code);
        assert!(!s.0.path().join("x.json").exists(), "{args:?}");
        message
    };
    for args in [
        &["remove", "s.json", "front-radar"][..],
        &["place", "s.json", "front-radar", "rear"],
        &["edit", "s.json", "front-radar", "--yaw", "90"],
        &["edit", "s.json", "front-radar", "--kind", "ultrasonic"],
        &["edit", "s.json", "front-radar", "--range", "0"],
        &["edit", "s.json", "front-radar", "--x", "NaN"],
        &["edit", "s.json", "front-radar", "--period-us", "1500"],
        &["apply", "s.json", "hyundai-ioniq-5-parking"],
    ] {
        fail(args, "INVALID_INPUT");
    }
    let known = fail(&["remove", "s.json", "radar"], "INVALID_INPUT");
    assert!(known.contains("front-radar"), "{known}");
    fail(&["edit", "s.json", "front-radar"], "INVALID_ARGUMENT");
    let known = fail(&["apply", "s.json", "model-3"], "INVALID_ARGUMENT");
    assert!(known.contains("tesla-model-3"), "{known}");
    // Only sessions, and never over a file.
    s.fail(&["sensors", "inspect", "case.json"], "INVALID_INPUT");
    let (exit, ..) = s.invoke(
        &["sensors", "apply", "s.json", "general", "--out", "s.json"],
        b"",
    );
    assert_ne!(exit, 0);
    assert_eq!(s.text("s.json"), text);
}
