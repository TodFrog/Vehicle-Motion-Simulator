//! What is accepted, and what is refused before anything runs.
mod common;
use common::*;
use serde_json::json;

#[test]
fn discovery_schema_and_stdin_are_non_mutating() {
    let s = Sandbox::quarter();
    assert_eq!(
        s.ok(&["schema", "mapping"]),
        parse(include_str!(
            "../../../examples/quarter/mapping.schema.json"
        ))
    );
    let cols = s.ok(&[
        "columns",
        "source.dat",
        "--delimiter",
        "whitespace",
        "--skip-rows",
        "1",
    ]);
    assert_eq!(cols["status"], "header_only");
    assert_eq!(cols["columns"][1]["name"], "height[mm]");
    assert_eq!(s.ok(&["version"])["schema_version"], "1.0");
    let devices = s.ok(&["devices"]);
    assert_eq!(devices["qualified"], json!(["cpu/f64"]));
    assert_eq!(devices["hardware_probe"], true);
    assert!(devices["gpu"]["available"].is_boolean());
    let profiles = s.ok(&["models", "list"]);
    assert_eq!(profiles["models"][1]["id"], "full-car-14");
    assert_eq!(
        profiles["models"][0]["signals"],
        json!(HEADER.split(',').collect::<Vec<_>>())
    );
    let schema = s.ok(&["schema", "request", "--model", "quarter-car-2@0.1.0"]);
    assert_eq!(
        schema,
        parse(include_str!(
            "../../../examples/quarter/request.schema.json"
        ))
    );
    s.fail(
        &["schema", "request", "--model", "full-car-14"],
        2,
        "UNSUPPORTED_MODEL",
    );
    assert_eq!(
        s.invoke(&["validate", "-"], format!("\u{feff}{BUMP}"), 0)["status"],
        "valid"
    );
    let plan = s.ok(&["plan", "bump.json"]);
    assert_eq!(plan["samples"], 2401);
    assert_eq!(plan["ticks"], 2400);
    assert_eq!(plan, s.invoke(&["plan", "-"], parse(BUMP).to_string(), 0));
    assert!(!s.path("결과 폴더").exists());
    assert!(!s.path("runs").exists());
}

#[test]
fn rejects_malformed_or_unsupported_requests_before_run() {
    let s = Sandbox::quarter();
    let mut incompatible = parse(include_str!(
        "../../../docs/architecture/examples/bump.json"
    ));
    incompatible["model"]["version"] = json!("99.0.0");
    s.invoke(&["run", "-"], incompatible.to_string(), 2);
    for text in [
        format!("{BUMP}{{}}"),
        "{".to_string(),
        BUMP.replacen('{', "{\"case_id\":\"shadow\",", 1),
    ] {
        assert_eq!(
            s.invoke(&["run", "-"], &text, 2)["error"]["code"],
            "INVALID_INPUT"
        );
    }
    for (pointer, value) in [
        ("/solver/step_us", json!(0)),
        ("/solver/duration_us", json!(1001)),
        ("/solver/duration_us", json!(200001000)),
        ("/vehicle/sprung_mass_kg", json!(-1)),
        ("/road/length_m", json!(0.0001)),
        ("/case_id", json!("../bad")),
        ("/compute/precision", json!("f32")),
        ("/schema_version", json!("9.9")),
    ] {
        let mut case = parse(BUMP);
        *case.pointer_mut(pointer).unwrap() = value;
        let response = s.invoke(&["run", "-"], case.to_string(), 2);
        assert_eq!(response["error"]["code"], "INVALID_INPUT", "{pointer}");
    }
    let mut case = parse(BUMP);
    case["model"]["id"] = json!("full-car-14");
    s.invoke(&["run", "-"], case.to_string(), 2);
    let mut case = parse(BUMP);
    case["vehicle"]["mass_typo"] = json!(123);
    s.invoke(&["validate", "-"], case.to_string(), 2);
    s.fail(
        &["run", "bump.json", "--request-id", " "],
        2,
        "INVALID_INPUT",
    );
    s.fail(&["run", "replay.json"], 2, "INVALID_INPUT");
    s.fail(
        &["run", "replay.json", "--source", "source.dat"],
        2,
        "INVALID_ARGUMENT",
    );
    s.fail(
        &[
            "run",
            "replay.json",
            "--source",
            "source.dat",
            "--map",
            "text.json",
        ],
        2,
        "TIME_GRID_MISMATCH",
    );
    s.fail(
        &[
            "validate",
            "bump.json",
            "--source",
            "source.dat",
            "--map",
            "text.json",
        ],
        2,
        "INVALID_INPUT",
    );
    s.write("large.json", vec![b' '; 1024 * 1024 + 1]);
    s.fail(&["run", "large.json"], 2, "INPUT_TOO_LARGE");
    assert!(!s.path("결과 폴더").exists());
}

#[test]
fn explicit_gpu_never_silently_falls_back() {
    let s = Sandbox::quarter();
    let mut case = parse(BUMP);
    case["compute"] = json!({"backend":"gpu","precision":"f32"});
    let response = s.invoke(&["run", "-"], case.to_string(), 4);
    assert_eq!(response["error"]["code"], "BACKEND_UNAVAILABLE");
    assert!(!s.path("결과 폴더").exists());
    case["compute"] = json!({"backend":"auto","precision":"auto"});
    let plan = s.invoke(&["plan", "-"], case.to_string(), 0);
    assert_eq!(plan["backend"], "cpu");
    assert_eq!(plan["precision"], "f64");
    assert_eq!(plan["reason"], "only_qualified_backend");
}
