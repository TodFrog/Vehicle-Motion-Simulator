//! Sensors of a session, changed with the CLI alone.
mod common;
use common::*;
use serde_json::{Value, json};

/// Holds s.json: a braking car ahead, one radar, an ACC and a controller
/// clock, so there is much that must survive.
fn sandbox() -> Sandbox {
    let s = Sandbox::new();
    s.ok("create --scenario bump-both --speed-kmh 50 --duration-s 2 --out case.json");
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
    let s = sandbox();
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
    let s = sandbox();
    let (old, text) = (s.json("s.json"), s.bytes("s.json"));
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
    assert_eq!(s.bytes("e.json"), s.bytes("b.json"));
    assert_eq!(sensors(&edited)[0], sensors(&old)[0]);
    assert_eq!(rest(edited), rest(old));
    assert_eq!(s.bytes("s.json"), text);
    s.ok(&["lab", "e.json", "--check"]);
    let shown = s.ok(&["sensors", "inspect", "e.json"]);
    assert_eq!(shown["summary"]["count"], 2);
    assert_eq!(shown["summary"]["acc_sensor"], "front-radar");
    assert_eq!(shown["summary"]["layout"], Value::Null);
}

#[test]
fn a_pipe_carries_the_same_session_as_a_file() {
    let s = sandbox();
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
    let out = s.output(
        &["sensors", "apply", "-", "tesla-model-3"],
        s.bytes("s.json"),
    );
    let (piped, notes) = (parse(&out.stdout), String::from_utf8(out.stderr).unwrap());
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(piped, s.json("a.json"));
    assert!(notes.contains("front-camera"), "{notes}");
    let mut old = rest(s.json("s.json"));
    old["lab"]["world"]["acc"]["sensor"] = json!("front-camera");
    assert_eq!(rest(piped), old);
}

#[test]
fn refused_changes_write_nothing() {
    let s = sandbox();
    let text = s.bytes("s.json");
    let out = ["--out", "x.json"];
    let fail = |args: &[&str], code: &str| {
        let args = [&["sensors"], args, &out[..]].concat();
        let body = s.fail(&args, 2, code);
        assert!(!s.path("x.json").exists(), "{args:?}");
        body["error"]["message"].as_str().unwrap().to_owned()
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
    s.fail(&["sensors", "inspect", "case.json"], 2, "INVALID_INPUT");
    let own = "sensors apply s.json general --out s.json";
    s.fail(own, 3, "ALREADY_EXISTS");
    assert_eq!(s.bytes("s.json"), text);
}
