//! What a script relies on for every command: the exit code, `kind`, `status`
//! and the error fields.
use serde_json::{Value, json};
use std::fs;
use std::process::{Command, Output};
use tempfile::TempDir;

struct Sandbox(TempDir);
impl Sandbox {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        fs::write(self.0.path().join(name), data).unwrap();
    }
    /// An example from the repository with some values replaced.
    fn case(&self, name: &str, source: &str, changes: &[(&str, Value)]) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
        let mut case = parse(&fs::read(format!("{path}/{source}")).unwrap());
        for (pointer, value) in changes {
            let (parent, key) = pointer.rsplit_once('/').unwrap();
            case.pointer_mut(parent).unwrap()[key] = value.clone();
        }
        self.write(name, case.to_string());
    }
    fn output(&self, args: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_vms"))
            .current_dir(self.0.path())
            .args(args.split_whitespace())
            .output()
            .unwrap()
    }
    fn ok(&self, args: &str) -> Value {
        let out = self.output(args);
        let body = parse(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "{args}: {body}");
        body
    }
    fn fail(&self, args: &str, exit: i32, code: &str) -> Value {
        let out = self.output(args);
        let body = parse(&out.stdout);
        assert_eq!(out.status.code(), Some(exit), "{args}: {body}");
        assert_eq!(body["kind"], "error", "{args}");
        assert_eq!(body["schema_version"], "1.0", "{args}");
        assert_eq!(body["error"]["code"], code, "{args}: {body}");
        body
    }
    fn json(&self, path: &str) -> Value {
        parse(&fs::read(self.0.path().join(path)).unwrap())
    }
}

fn parse(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

fn folder(receipt: &Value) -> String {
    format!("runs/{}", receipt["run_id"].as_str().unwrap())
}

#[test]
fn every_command_names_its_kind_and_status() {
    let s = Sandbox::new();
    s.case("bump.json", "quarter/bump.json", &[]);
    s.case("si.json", "quarter/si.map.json", &[]);
    s.case("car.json", "full/bump.json", &[]);
    let id = s.ok("run bump.json --request-id key")["run_id"].clone();
    let id = id.as_str().unwrap();
    for (args, kind, status) in [
        ("version", "version", None),
        ("models list", "models", None),
        ("catalog", "catalog", None),
        ("devices", "devices", None),
        ("validate car.json", "validate", Some("valid")),
        ("plan car.json", "plan", Some("planned")),
        ("run car.json", "run", Some("succeeded")),
        (&format!("result {id}"), "result", Some("succeeded")),
        (
            &format!("export {id} --out a.csv"),
            "export",
            Some("exported"),
        ),
        ("columns a.csv", "columns", Some("header_only")),
        ("inspect a.csv --map si.json", "inspect", Some("valid")),
        (
            "import a.csv --map si.json --out b.csv",
            "import",
            Some("normalized"),
        ),
        (
            &format!("compare {id} --source a.csv --map si.json"),
            "compare",
            Some("compared"),
        ),
        (
            "export-road bump.json --out a.xodr",
            "export-road",
            Some("exported"),
        ),
        (
            "sweep car.json --axis /speed_kmh=29,30 --dry-run",
            "sweep_plan",
            Some("planned"),
        ),
        (
            "sweep car.json --axis /speed_kmh=29,30 --backend cpu",
            "sweep",
            Some("succeeded"),
        ),
        (
            "create --scenario bump-both --out new.json",
            "create",
            Some("created"),
        ),
    ] {
        let body = s.ok(args);
        assert_eq!(body["schema_version"], "1.0", "{args}");
        assert_eq!(body["kind"], kind, "{args}");
        assert_eq!(body["status"].as_str(), status, "{args}");
    }
}

#[test]
fn listed_models_have_a_schema_and_their_signals() {
    let s = Sandbox::new();
    let list = s.ok("models list");
    let models = list["models"].as_array().unwrap();
    let found: Vec<_> = models
        .iter()
        .map(|m| {
            let text = |key: &str| m[key].as_str().unwrap();
            let model = format!("{}@{}", text("id"), text("version"));
            let schema = s.ok(&format!("schema request --model {model}"));
            assert_eq!(schema["type"], "object", "{model}");
            (model, m["signals"].as_array().unwrap().len())
        })
        .collect();
    let expected = [
        ("quarter-car-2@0.1.0", 10),
        ("full-car-14@1.0.0", 72),
        ("full-car-14@1.1.0", 80),
        ("full-car-14@1.2.0", 80),
        ("full-car-14@1.3.0", 80),
        ("full-car-14@1.4.0", 80),
    ];
    assert_eq!(found, expected.map(|(m, n)| (m.to_owned(), n)));
}

#[test]
fn unavailable_hardware_is_exit_4_before_anything_is_stored() {
    let s = Sandbox::new();
    let gpu = json!({"backend":"gpu","precision":"f32"});
    for source in ["quarter/bump.json", "full/bump.json"] {
        s.case("gpu.json", source, &[("/compute", gpu.clone())]);
        for command in ["validate", "plan", "run"] {
            let args = format!("{command} gpu.json");
            let body = s.fail(&args, 4, "BACKEND_UNAVAILABLE");
            assert_eq!(body["status"], "rejected", "{source}");
            assert_eq!(body["error"]["path"], "/compute", "{source}");
        }
    }
    assert!(!s.0.path().join("runs").exists());
}

#[test]
fn numerical_failure_is_exit_5_and_blocks_its_request_key() {
    let s = Sandbox::new();
    s.case(
        "tall.json",
        "quarter/bump.json",
        &[("/road/height_m", json!(1e305))],
    );
    let run = "run tall.json --request-id key";
    let body = s.fail(run, 5, "NUMERICAL_FAILURE");
    assert_eq!(body["status"], "failed");
    assert_eq!(body["error"]["retryable"], false);
    let id = body["error"]["path"].as_str().unwrap();
    let stored = s.json(&format!("runs/{id}/failure.json"));
    assert_eq!(stored["status"], "failed");
    assert_eq!(stored["error"]["code"], "NUMERICAL_FAILURE");
    s.fail(run, 3, "PRIOR_FAILURE");
    s.fail(&format!("result {id}"), 3, "NO_COMPLETE_RUN");
}

#[test]
fn full_car_outside_its_range_is_exit_5() {
    let s = Sandbox::new();
    let controls = json!({"rear_drive_nm":3000,"ramp_s":0.01});
    s.case(
        "spin.json",
        "full/bump.json",
        &[
            ("/vehicle/mu", json!(0.05)),
            ("/controls", controls.clone()),
        ],
    );
    let body = s.fail("run spin.json", 5, "MODEL_RANGE");
    assert_eq!(body["status"], "failed");
    let id = body["error"]["path"].as_str().unwrap();
    let stored = s.json(&format!("runs/{id}/failure.json"));
    assert_eq!(stored["status"], "failed");
    let sweep = "sweep spin.json --axis /speed_kmh=30 --backend cpu";
    let body = s.fail(sweep, 5, "NUMERICAL_FAILURE");
    assert_eq!(body["status"], "failed");
    s.case(
        "session.json",
        "lab/follow.json",
        &[
            ("/case/vehicle/mu", json!(0.05)),
            ("/case/controls", controls),
            ("/lab/world/acc", Value::Null),
        ],
    );
    let body = s.fail("lab session.json", 5, "MODEL_RANGE");
    assert_eq!(body["status"], "failed");
}

#[test]
fn missing_and_damaged_files_are_exit_6() {
    let s = Sandbox::new();
    let body = s.fail("plan missing.json", 6, "IO_ERROR");
    assert_eq!(body["error"]["path"], "missing.json");
    s.case("car.json", "full/bump.json", &[]);
    let done = s.ok("run car.json --request-id key");
    let signals = s.0.path().join(folder(&done)).join("signals.csv");
    let mut data = fs::read(&signals).unwrap();
    let middle = data.len() / 2;
    data[middle] ^= 1;
    fs::write(&signals, data).unwrap();
    let id = done["run_id"].as_str().unwrap();
    for args in [
        "run car.json --request-id key",
        &format!("result {id}"),
        &format!("export {id} --out a.csv"),
    ] {
        let body = s.fail(args, 6, "INTEGRITY_ERROR");
        assert_eq!(body["status"], "failed", "{args}");
    }
    assert!(!s.0.path().join("a.csv").exists());
}

#[test]
fn progress_lines_go_to_stderr() {
    let s = Sandbox::new();
    s.case("car.json", "full/bump.json", &[]);
    let out =
        s.output("sweep car.json --axis /speed_kmh=29,30 --backend cpu --out grid.json --progress");
    assert_eq!(parse(&out.stdout), s.json("grid.json"));
    let lines: Vec<_> = out.stderr.split(|&b| b == b'\n').collect();
    let (end, lines) = lines.split_last().unwrap();
    assert!(end.is_empty());
    let first = json!({"kind":"progress","phase":"cpu","done":0,"total":4800});
    let last = json!({"kind":"progress","phase":"cpu","done":4800,"total":4800});
    assert_eq!(parse(lines[0]), first);
    assert_eq!(parse(lines[lines.len() - 1]), last);
}

#[test]
fn broken_json_is_named_as_such_for_every_model() {
    let s = Sandbox::new();
    for source in ["quarter/bump.json", "full/bump.json"] {
        s.case("good.json", source, &[]);
        let good = fs::read_to_string(s.0.path().join("good.json")).unwrap();
        let open = good.strip_suffix('}').unwrap();
        let space = " ".repeat(1024 * 1024);
        for (text, message) in [
            (format!("{open},}}"), "trailing comma at line 1 column"),
            (
                format!("{good}{{}}"),
                "trailing characters at line 1 column",
            ),
            (
                format!("{open}{space},}}"),
                "trailing comma at line 1 column",
            ),
        ] {
            s.write("broken.json", text);
            for args in [
                "plan broken.json",
                "sweep broken.json --axis /speed_kmh=20,30",
            ] {
                let body = s.fail(args, 2, "INVALID_INPUT");
                assert_eq!(body["status"], "rejected");
                let found = body["error"]["message"].as_str().unwrap();
                assert!(found.starts_with(message), "{source}: {found}");
            }
        }
    }
    let quarter = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/quarter/bump.json"
    ));
    s.write("large.json", quarter.unwrap() + &" ".repeat(1024 * 1024));
    s.fail("plan large.json", 2, "INPUT_TOO_LARGE");
}

#[test]
fn an_impossible_output_file_stops_a_sweep_before_it_starts() {
    let s = Sandbox::new();
    s.case("car.json", "full/bump.json", &[]);
    let axis = "car.json --axis /speed_kmh=29,30 --progress";
    for command in ["sweep --backend cpu", "benchmark"] {
        let out = s.output(&format!("{command} {axis} --out missing/grid.json"));
        let body = parse(&out.stdout);
        assert_eq!(out.status.code(), Some(6), "{body}");
        assert_eq!(body["error"]["code"], "IO_ERROR");
        assert_eq!(body["error"]["path"], "missing/grid.json");
        assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{command}");
    }
}

#[test]
fn a_failed_sweep_leaves_no_output_file() {
    let s = Sandbox::new();
    s.case(
        "spin.json",
        "full/bump.json",
        &[
            ("/vehicle/mu", json!(0.05)),
            ("/controls", json!({"rear_drive_nm":3000,"ramp_s":0.01})),
        ],
    );
    let sweep = "sweep spin.json --axis /speed_kmh=30 --backend cpu --out grid.json";
    s.fail(sweep, 5, "NUMERICAL_FAILURE");
    assert!(!s.0.path().join("grid.json").exists());
}
