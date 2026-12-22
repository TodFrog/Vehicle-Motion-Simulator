//! Black-box CLI tests. Every child process and artifact lives in its own test's sandbox.
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use tempfile::TempDir;

const BUMP: &str = include_str!("../../../examples/quarter/bump.json");
const REPLAY: &str = include_str!("../../../examples/quarter/replay.json");
const SI: &str = include_str!("../../../examples/quarter/si.map.json");
const DAT: &str = include_str!("../../../examples/quarter/synthetic.dat");
const MAP: &str = include_str!("../../../examples/quarter/text.map.json");
const HEADER: &str = "time_s,road_z_m,body_z_m,body_vz_mps,wheel_z_m,wheel_vz_mps,body_az_mps2,wheel_az_mps2,susp_compression_m,tire_fz_n";

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

struct Sandbox(TempDir);
impl Sandbox {
    fn new() -> Self {
        let s = Self(tempfile::tempdir().unwrap());
        for (file, contents) in [
            ("bump.json", BUMP),
            ("replay.json", REPLAY),
            ("si.json", SI),
            ("source.dat", DAT),
            ("text.json", MAP),
        ] {
            s.write(file, contents);
        }
        s
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.path().join(file)
    }
    fn write(&self, file: &str, data: impl AsRef<[u8]>) {
        fs::write(self.path(file), data).unwrap()
    }
    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).unwrap()
    }

    fn invoke(&self, args: &[&str], stdin: &str, exit: i32) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vms"))
            .current_dir(self.0.path())
            .args(["--json", "--runs-dir", "결과 폴더"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            output.status.code(),
            Some(exit),
            "{args:?}: {stdout} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let response = parse(&stdout);
        assert!(response.is_object());
        if exit != 0 {
            assert_eq!(response["kind"], "error");
            assert!(matches!(
                response["status"].as_str(),
                Some("failed" | "rejected")
            ));
            assert!(
                response["error"]["message"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
        }
        response
    }

    fn ok(&self, args: &[&str]) -> Value {
        self.invoke(args, "", 0)
    }
    fn fail(&self, args: &[&str], exit: i32, code: &str) {
        let response = self.invoke(args, "", exit);
        assert_eq!(response["error"]["code"], code, "{response}");
    }

    fn run_short(&self, mode: &str) -> Value {
        let mut case = parse(REPLAY);
        case["solver"]["duration_us"] = json!(4000);
        case["road"]["interpolation"] = json!(mode);
        self.write("short.json", case.to_string());
        self.ok(&[
            "run",
            "short.json",
            "--source",
            "source.dat",
            "--map",
            "text.json",
        ])
    }
}

#[test]
fn discovery_schema_and_stdin_are_non_mutating() {
    let s = Sandbox::new();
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
        s.invoke(&["validate", "-"], &format!("\u{feff}{BUMP}"), 0)["status"],
        "valid"
    );
    let plan = s.ok(&["plan", "bump.json"]);
    assert_eq!(plan["samples"], 2401);
    assert_eq!(plan["ticks"], 2400);
    assert_eq!(plan, s.invoke(&["plan", "-"], &parse(BUMP).to_string(), 0));
    assert!(!s.path("결과 폴더").exists());
    assert!(!s.path("runs").exists());
}

#[test]
fn rejects_malformed_or_unsupported_requests_before_run() {
    let s = Sandbox::new();
    let mut incompatible = parse(include_str!(
        "../../../docs/architecture/examples/bump.json"
    ));
    incompatible["model"]["version"] = json!("99.0.0");
    s.invoke(&["run", "-"], &incompatible.to_string(), 2);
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
        let response = s.invoke(&["run", "-"], &case.to_string(), 2);
        assert_eq!(response["error"]["code"], "INVALID_INPUT", "{pointer}");
    }
    let mut case = parse(BUMP);
    case["model"]["id"] = json!("full-car-14");
    s.invoke(&["run", "-"], &case.to_string(), 2);
    let mut case = parse(BUMP);
    case["vehicle"]["mass_typo"] = json!(123);
    s.invoke(&["validate", "-"], &case.to_string(), 2);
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
fn architecture_example_executes_as_full_car_not_quarter() {
    let s = Sandbox::new();
    let data = include_str!("../../../docs/architecture/examples/bump.json");
    let p = s.invoke(&["plan", "-"], data, 0);
    assert_eq!(p["model"], "full-car-14@1.0.0");
    assert_eq!(p["method"], "rk4");
    assert_eq!(p["substeps"], 20);
    let r = s.invoke(
        &[
            "run",
            "-",
            "--request-id",
            "full",
            "--plan-hash",
            p["plan_hash"].as_str().unwrap(),
        ],
        data,
        0,
    );
    assert_eq!(r["samples"], 2401);
    assert!(r["summary"]["peak_pitch_rad"].as_f64().unwrap() > 0.);
    let id = r["run_id"].as_str().unwrap();
    assert_eq!(s.ok(&["result", id])["model"], p["model"]);
    s.ok(&["export", id, "--out", "full.csv"]);
    let csv = s.read("full.csv");
    assert_eq!(csv.lines().count(), 2402);
    assert_eq!(csv.lines().next().unwrap().split(',').count(), 72);
}

#[test]
fn scripted_sweeps_bind_the_input_and_preserve_outputs() {
    let s = Sandbox::new();
    let full = include_str!("../../../examples/full/bump.json");
    s.write("car.json", full);
    let cmd = [
        "sweep",
        "car.json",
        "--axis",
        "/speed_kmh=20:40:3",
        "--axis",
        "/vehicle/damper_n_s_per_m=1500,2000",
    ];
    let append = |args: &[&'static str]| [cmd.as_slice(), args].concat();
    let p = s.ok(&append(&["--dry-run"]));
    assert_eq!(p["count"], 6);
    s.fail(&append(&["--grid-hash", "invalid"]), 3, "PLAN_CHANGED");
    s.fail(&append(&["--max-cases", "5"]), 2, "WORK_LIMIT");
    let mut args = append(&["--backend", "cpu", "--top", "2", "--out", "grid.json"]);
    args.extend(["--grid-hash", p["grid_hash"].as_str().unwrap()]);
    let body = s.ok(&args);
    assert_eq!(body["rows"].as_array().unwrap().len(), 2);
    assert_eq!(body["rows"][0]["index"], body["compute"]["selected_index"]);
    let original = s.read("grid.json");
    assert_eq!(parse(&original)["rows"].as_array().unwrap().len(), 6);
    s.fail(&args, 3, "ALREADY_EXISTS");
    assert_eq!(s.read("grid.json"), original);
    let best = s.invoke(&["run", "-"], &body["selected_input"].to_string(), 0);
    assert_eq!(
        best["summary"]["peak_az_mps2"],
        body["rows"][0]["metrics"]["peak_az_mps2"]
    );
    let q = s.ok(&["sweep", "bump.json", "--axis", "/road/speed_kmh=20,30"]);
    assert_eq!(q["compute"]["backend"], "cpu");
    assert_eq!(q["compute"]["reason"], "small_batch");
}

#[test]
fn rebound_dominated_sweep_replays_with_identical_summary() {
    let s = Sandbox::new();
    let mut case = parse(include_str!("../../../examples/full/bump.json"));
    case["solver"]["duration_us"] = json!(700000);
    let sweep = s.invoke(
        &[
            "sweep",
            "-",
            "--axis",
            "/road/height_m=-0.05",
            "--backend",
            "cpu",
        ],
        &case.to_string(),
        0,
    );
    let run = s.invoke(&["run", "-"], &sweep["selected_input"].to_string(), 0);
    let metrics = &sweep["rows"][0]["metrics"];
    // At 700 ms the wheels are in rebound. The positive peak is nearly zero.
    assert!(run["summary"]["max_compression_m"].as_f64().unwrap() > 0.04);
    for key in [
        "max_compression_m",
        "min_fz_n",
        "peak_az_mps2",
        "peak_heave_m",
        "peak_roll_rad",
        "peak_pitch_rad",
    ] {
        assert!(metrics[key].is_number());
        assert_eq!(run["summary"][key], metrics[key], "{key}");
    }
}

#[test]
fn explicit_gpu_never_silently_falls_back() {
    let s = Sandbox::new();
    let mut case = parse(BUMP);
    case["compute"] = json!({"backend":"gpu","precision":"f32"});
    let response = s.invoke(&["run", "-"], &case.to_string(), 4);
    assert_eq!(response["error"]["code"], "BACKEND_UNAVAILABLE");
    assert!(!s.path("결과 폴더").exists());
    case["compute"] = json!({"backend":"auto","precision":"auto"});
    let plan = s.invoke(&["plan", "-"], &case.to_string(), 0);
    assert_eq!(plan["backend"], "cpu");
    assert_eq!(plan["precision"], "f64");
    assert_eq!(plan["reason"], "only_qualified_backend");
}

#[test]
fn request_identity_and_plan_guard() {
    let s = Sandbox::new();
    let plan = s.ok(&["plan", "bump.json"]);
    let hash = plan["plan_hash"].as_str().unwrap();
    assert_eq!(hash.len(), 64);
    let args = [
        "run",
        "bump.json",
        "--request-id",
        "시험 1",
        "--plan-hash",
        hash,
    ];
    let first = s.ok(&args);
    assert_eq!(first["reused"], false);
    assert_eq!(first["plan_hash"], hash);
    let manifest = first["results"].as_str().unwrap();
    let original = s.read(manifest);
    let retry = s.ok(&args);
    assert_eq!(retry["reused"], true);
    assert_eq!(retry["run_id"], first["run_id"]);
    let mut case = parse(BUMP);
    case["road"]["height_m"] = json!(0.03);
    s.write("bump.json", case.to_string());
    assert_ne!(s.ok(&["plan", "bump.json"])["plan_hash"], hash);
    s.fail(&args, 3, "PLAN_CHANGED");
    s.fail(&args[..4], 3, "REQUEST_CONFLICT");
    assert_eq!(s.read(manifest), original);
    assert_eq!(fs::read_dir(s.path("결과 폴더")).unwrap().count(), 1);
}

#[test]
fn result_export_si_compare_and_sampled_replay() {
    let s = Sandbox::new();
    let run = s.ok(&["run", "bump.json"]);
    let id = run["run_id"].as_str().unwrap();
    let result = s.ok(&["result", id]);
    assert_eq!(result["summary"], run["summary"]);
    assert_eq!(result["summary"]["zero_load_samples"], 0);
    assert_eq!(result["samples"], 2401);
    let export = ["export", id, "--format", "csv", "--out", "일반 결과.csv"];
    assert_eq!(s.ok(&export)["signals_sha256"], result["signals_sha256"]);
    s.fail(&export, 3, "ALREADY_EXISTS");
    let data = s.read("일반 결과.csv");
    assert_eq!(data, s.read(&format!("결과 폴더/{id}/signals.csv")));
    assert_eq!(data.lines().next(), Some(HEADER));
    assert_eq!(data.lines().count(), 2402);
    let compared = s.ok(&[
        "compare",
        id,
        "--source",
        "일반 결과.csv",
        "--map",
        "si.json",
    ]);
    assert_eq!(compared["alignment"], "same_grid_no_shift");
    assert_eq!(compared["accuracy_verdict"], "not_assessed");
    for signal in ["body_az_mps2", "tire_fz_n"] {
        let diff = &compared["difference"][signal];
        assert_eq!(diff["count"], 2401);
        assert_eq!(diff["rms"], 0.0);
        assert_eq!(diff["max_abs"], 0.0);
    }
    s.ok(&[
        "import",
        "일반 결과.csv",
        "--map",
        "si.json",
        "--out",
        "si.csv",
    ]);
    let replay = s.ok(&[
        "run",
        "replay.json",
        "--source",
        "si.csv",
        "--map",
        "si.json",
    ]);
    assert_ne!(replay["plan_hash"], run["plan_hash"]);
    let diff = s.ok(&[
        "compare",
        replay["run_id"].as_str().unwrap(),
        "--source",
        "si.csv",
        "--map",
        "si.json",
    ]);
    assert_eq!(diff["difference"]["max_abs_road_error_m"], 0.0);
    // Piecewise-linear samples and a continuous cosine differ between grid points.
    let rms = diff["difference"]["body_az_mps2"]["rms"].as_f64().unwrap();
    assert!(rms > 0.0 && rms < 0.001);
}

#[test]
fn mapped_dat_units_hashes_and_observation_timing() {
    let s = Sandbox::new();
    let source = s.ok(&["inspect", "source.dat", "--map", "text.json"]);
    assert_eq!(source["source"]["samples"], 5);
    let import = [
        "import",
        "source.dat",
        "--map",
        "text.json",
        "--out",
        "si.csv",
    ];
    let normalized = s.ok(&import);
    assert_eq!(normalized["source"], source["source"]);
    s.fail(&import, 3, "ALREADY_EXISTS");
    let csv = s.read("si.csv");
    assert_eq!(
        csv.lines().next(),
        Some("time_s,road_z_m,body_az_mps2,tire_fz_n")
    );
    let row: Vec<f64> = csv
        .lines()
        .nth(2)
        .unwrap()
        .split(',')
        .map(|x| x.parse().unwrap())
        .collect();
    for (actual, expected) in row.iter().zip([0.001, 0.0001, 0.00980665, 3354.0]) {
        assert!((actual - expected).abs() < 1e-10);
    }
    let linear = s.run_short("linear");
    let hold = s.run_short("hold");
    assert_ne!(hold["plan_hash"], linear["plan_hash"]);
    let id = hold["run_id"].as_str().unwrap();
    let csv = s.read(&format!("결과 폴더/{id}/signals.csv"));
    let row: Vec<f64> = csv
        .lines()
        .nth(2)
        .unwrap()
        .split(',')
        .map(|x| x.parse().unwrap())
        .collect();
    assert_eq!(row[1], 0.0001);
    assert_eq!(row[6], 0.);
    assert!((row[9] - 3334.261).abs() < 1e-9);
    let args = [
        "plan",
        "short.json",
        "--source",
        "source.dat",
        "--map",
        "text.json",
    ];
    let plan = s.ok(&args);
    assert_eq!(plan["observation"], "before_input_change");
    let hash = plan["plan_hash"].as_str().unwrap();
    let run = [
        "run",
        "short.json",
        "--source",
        "source.dat",
        "--map",
        "text.json",
        "--plan-hash",
        hash,
    ];
    s.write("source.dat", DAT.replace("3.354000", "3.355000"));
    s.fail(&run, 3, "PLAN_CHANGED");
    s.write("source.dat", DAT);
    s.write("text.json", MAP.replace("Synthetic ASCII", "Other"));
    s.fail(&run, 3, "PLAN_CHANGED");
}

#[test]
fn compare_requires_matching_time_and_road_and_an_output() {
    let s = Sandbox::new();
    let run = s.run_short("linear");
    let id = run["run_id"].as_str().unwrap();
    let args = [
        "compare",
        id,
        "--source",
        "source.dat",
        "--map",
        "text.json",
    ];
    assert_eq!(s.ok(&args)["difference"]["tire_fz_n"]["count"], 5);
    s.write("source.dat", DAT.replace("-0.3 ", "-0.4 "));
    s.fail(&args, 2, "ROAD_MISMATCH");
    s.write("source.dat", DAT.replace("2 -0.3", "1 -0.3"));
    s.fail(&args, 2, "invalid_time");
    s.write(
        "source.dat",
        DAT.lines().take(6).collect::<Vec<_>>().join("\n"),
    );
    s.fail(&args, 2, "TIME_GRID_MISMATCH");
    s.write("source.dat", DAT);
    let mut m = parse(MAP);
    m.as_object_mut().unwrap().remove("tire_fz");
    m.as_object_mut().unwrap().remove("force_observation");
    s.write("text.json", m.to_string());
    let diff = s.ok(&args);
    assert_eq!(diff["difference"]["body_az_mps2"]["count"], 5);
    assert!(diff["difference"]["tire_fz_n"].is_null());
    m.as_object_mut().unwrap().remove("body_az");
    s.write("text.json", m.to_string());
    s.fail(&args, 2, "MISSING_SIGNAL");
}

#[test]
fn modified_summary_and_plan_bytes_fail_integrity_checks() {
    let s = Sandbox::new();
    let run = ["run", "bump.json", "--request-id", "integrity"];
    let receipt = s.ok(&run);
    let id = receipt["run_id"].as_str().unwrap();
    let manifest = receipt["results"].as_str().unwrap();
    let original = s.read(manifest);
    let mut changed = parse(&original);
    changed["summary"]["peak_abs_body_az_mps2"] = json!(123.456);
    s.write(manifest, changed.to_string());
    s.fail(&["result", id], 6, "INTEGRITY_ERROR");
    s.fail(&run, 6, "INTEGRITY_ERROR");
    s.write(manifest, original);
    s.ok(&["result", id]);
    let plan = format!("결과 폴더/{id}/plan.json");
    // Appending whitespace preserves JSON semantics but changes committed bytes.
    s.write(&plan, format!("{} ", s.read(&plan)));
    s.fail(&["result", id], 6, "INTEGRITY_ERROR");
    s.fail(&run, 6, "INTEGRITY_ERROR");
}

#[test]
fn incomplete_and_modified_runs_are_not_reused_or_exported() {
    let s = Sandbox::new();
    s.fail(&["result", "run-absent"], 3, "NO_COMPLETE_RUN");
    s.fail(&["result", "../run-absent"], 2, "INVALID_INPUT");
    let run = ["run", "bump.json", "--request-id", "once"];
    let receipt = s.ok(&run);
    let id = receipt["run_id"].as_str().unwrap();
    let manifest = receipt["results"].as_str().unwrap();
    let original = s.read(manifest);
    fs::rename(s.path(manifest), s.path(manifest).with_extension("tmp")).unwrap();
    s.fail(&["result", id], 3, "NO_COMPLETE_RUN");
    s.fail(&run, 3, "RUN_INTERRUPTED");
    let mut changed = parse(&original);
    changed["status"] = json!("running");
    s.write(manifest, changed.to_string());
    s.fail(&["result", id], 6, "INTEGRITY_ERROR");
    s.write(manifest, original);
    s.write(&format!("결과 폴더/{id}/signals.csv"), "truncated\n");
    for args in [
        &run[..],
        &["result", id],
        &["export", id, "--out", "out.csv"],
        &[
            "compare",
            id,
            "--source",
            "source.dat",
            "--map",
            "text.json",
        ],
    ] {
        s.fail(args, 6, "INTEGRITY_ERROR");
    }
    assert!(!s.path("out.csv").exists());
}

#[test]
fn road_datum_and_force_phase_are_part_of_the_comparison() {
    let s = Sandbox::new();
    let hold = s.run_short("hold");
    let id = hold["run_id"].as_str().unwrap();
    let compare = [
        "compare",
        id,
        "--source",
        "source.dat",
        "--map",
        "text.json",
    ];
    s.fail(&compare, 2, "OBSERVATION_MISMATCH");
    let out = s.ok(&["export", id, "--out", "hold.csv"]);
    assert_eq!(out["observation"], "before_input_change");
    s.write(
        "text.json",
        MAP.replace("at_grid_time", "before_input_change"),
    );
    assert_eq!(s.ok(&compare)["observation"], "before_input_change");
    s.write(
        "source.dat",
        DAT.replace("0 0 0 3.334261", "0 -1000 0 3.334261"),
    );
    s.fail(
        &[
            "plan",
            "short.json",
            "--source",
            "source.dat",
            "--map",
            "text.json",
        ],
        2,
        "ROAD_ORIGIN_MISMATCH",
    );
}

#[test]
fn keyed_job_distinguishes_busy_failed_and_interrupted() {
    let s = Sandbox::new();
    let run = ["run", "bump.json", "--request-id", "shared"];
    let done = s.ok(&run);
    let dir = s
        .path(done["results"].as_str().unwrap())
        .parent()
        .unwrap()
        .to_owned();
    fs::rename(dir.join("manifest.json"), dir.join("manifest.tmp")).unwrap();
    let owner = fs::OpenOptions::new()
        .write(true)
        .read(true)
        .open(dir.join("writer.lock"))
        .unwrap();
    owner.lock().unwrap();
    let err = s.invoke(&run, "", 3);
    assert_eq!(err["error"]["code"], "RUN_IN_PROGRESS");
    assert_eq!(err["error"]["retryable"], true);
    let mut changed = parse(BUMP);
    changed["road"]["height_m"] = json!(0.04);
    s.write("bump.json", changed.to_string());
    s.fail(&run, 3, "REQUEST_CONFLICT");
    s.write("bump.json", BUMP);
    drop(owner);
    s.fail(&run, 3, "RUN_INTERRUPTED");
    fs::write(dir.join("failure.json"), "{}").unwrap();
    s.fail(&run, 3, "PRIOR_FAILURE");
    assert_eq!(fs::read_dir(s.path("결과 폴더")).unwrap().count(), 1);
}

#[test]
fn road_export_keeps_originals_and_rejects_sampled_road() {
    let s = Sandbox::new();
    for rev in ["1.4", "1.6"] {
        let file = format!("test-{rev}.xodr");
        let args = [
            "export-road",
            "bump.json",
            "--revision",
            rev,
            "--out",
            &file,
        ];
        let response = s.ok(&args);
        assert_eq!(response["revision"], rev);
        assert_eq!(response["vendor_import_verified"], false);
        let content = s.read(&file);
        assert_eq!(content.matches("<elevation ").count(), 34);
        s.fail(&args, 3, "ALREADY_EXISTS");
        assert_eq!(s.read(&file), content);
    }
    s.run_short("linear");
    s.fail(
        &[
            "export-road",
            "short.json",
            "--source",
            "source.dat",
            "--map",
            "text.json",
            "--out",
            "fake.xodr",
        ],
        2,
        "ROAD_UNSUPPORTED",
    );
    assert!(!s.path("fake.xodr").exists());
}

const ADVANCED: &str = include_str!("../../../examples/full/advanced.json");

const FORCE_TEST: &str = include_str!("../../../examples/full/tire-test.csv");

#[test]
fn tire_comparison_keeps_directions_axles_and_groups_separate() {
    let s = Sandbox::new();
    s.write("force.csv", FORCE_TEST);
    let args = [
        "tire",
        "compare",
        "-",
        "--axle",
        "front",
        "--source",
        "force.csv",
        "--out",
        "delta.csv",
    ];
    let r = s.invoke(&args, ADVANCED, 0);
    assert_eq!(r["status"], "evaluated");
    assert_eq!(r["overall"]["samples"], 21);
    assert_eq!(r["groups"]["combined"]["samples"], 12);
    for group in ["zero_slip", "pure_x", "pure_y", "combined"] {
        let row = &r["groups"][group];
        assert!((row["fx"]["bias_n"].as_f64().unwrap() + 12.0).abs() < 1e-8);
        assert!((row["fy"]["bias_n"].as_f64().unwrap() - 5.0).abs() < 1e-8);
        assert!((row["vector_rmse_n"].as_f64().unwrap() - 13.0).abs() < 1e-8);
    }
    let csv = s.read("delta.csv");
    assert_eq!(csv.lines().count(), 22);
    assert_eq!(r["output"]["sha256"], vms_runner::digest(csv.as_bytes()));
    assert_eq!(
        r["source_sha256"],
        vms_runner::digest(FORCE_TEST.as_bytes())
    );
    assert_eq!(
        s.invoke(&args, ADVANCED, 3)["error"]["code"],
        "ALREADY_EXISTS"
    );
    assert_eq!(csv, s.read("delta.csv"));
    let mut rear = args;
    rear[4] = "rear";
    let r2 = s.invoke(&rear[..7], ADVANCED, 0);
    assert_eq!(r2["plan_hash"], r["plan_hash"]);
    assert_eq!(r2["source_sha256"], r["source_sha256"]);
    assert!(r2.get("output").is_none());
    assert_ne!(r2["groups"]["combined"], r["groups"]["combined"]);
    assert_eq!(r2["groups"]["pure_x"], r["groups"]["pure_x"]);
}

#[test]
fn tire_comparison_rejects_incomplete_or_unsupported_data_without_writing() {
    let s = Sandbox::new();
    let args = [
        "tire",
        "compare",
        "-",
        "--axle",
        "front",
        "--source",
        "forces.csv",
        "--out",
        "untouched.csv",
    ];
    for malformed in [
        FORCE_TEST.lines().next().unwrap().to_string(),
        FORCE_TEST.replace("fx_n,fy_n", "fy_n,fx_n"),
        format!("{FORCE_TEST}20,3000,0.1,-0.05,NaN,1\n"),
        format!("{FORCE_TEST}20,100,0.1,-0.05,1,1\n"),
        format!("{FORCE_TEST}20,3000,0.1,-3,1,1\n"),
        format!("{FORCE_TEST}20,3000,0.1,-0.05,1\n"),
    ] {
        s.write("forces.csv", malformed);
        assert_eq!(
            s.invoke(&args, ADVANCED, 2)["error"]["code"],
            "INVALID_TIRE_TEST"
        );
        assert!(!s.path("untouched.csv").exists());
    }
    s.write("forces.csv", FORCE_TEST);
    let legacy = include_str!("../../../examples/full/bump.json");
    assert_eq!(
        s.invoke(&args, legacy, 2)["error"]["code"],
        "INVALID_TIRE_TEST"
    );
    assert!(!s.path("untouched.csv").exists());
}
const LEGACY: &str = include_str!("../../../examples/full/bump.json");

#[test]
fn extended_road_round_trip_preserves_profile_and_entire_trace() {
    let s = Sandbox::new();
    s.write("car.json", ADVANCED);
    let generate = ["road", "generate", "car.json", "--out", "nodes.csv"];
    let generated = s.ok(&generate);
    let csv = s.read("nodes.csv");
    assert_eq!(
        csv.lines().next(),
        Some("distance_m,left_m,right_m,left_slope,right_slope")
    );
    assert!(csv.lines().skip(1).any(|row| {
        row.split(',')
            .skip(3)
            .any(|x| x.parse::<f64>().unwrap() != 0.)
    }));
    s.fail(&generate, 3, "ALREADY_EXISTS");
    assert_eq!(s.read("nodes.csv"), csv);
    let import = [
        "road",
        "import",
        "car.json",
        "--source",
        "nodes.csv",
        "--out",
        "table.json",
    ];
    let imported = s.ok(&import);
    assert_eq!(imported["source_sha256"], generated["csv_sha256"]);
    assert_eq!(generated["profile"]["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(imported["profile"], generated["profile"]);
    assert_eq!(imported["template_plan_hash"], generated["plan_hash"]);
    let table = s.read("table.json");
    assert_eq!(parse(&table)["road"]["kind"], "table");
    s.fail(&import, 3, "ALREADY_EXISTS");
    assert_eq!(s.read("table.json"), table);
    // The imported table is self-contained. Both drives use immutable copies.
    fs::remove_file(s.path("nodes.csv")).unwrap();
    for (input, receipt, out) in [
        ("car.json", &generated, "first.csv"),
        ("table.json", &imported, "second.csv"),
    ] {
        let run = s.ok(&[
            "run",
            input,
            "--plan-hash",
            receipt["plan_hash"].as_str().unwrap(),
        ]);
        let id = run["run_id"].as_str().unwrap();
        let manifest = parse(&s.read(run["results"].as_str().unwrap()));
        assert_eq!(manifest["plan"]["profile"], generated["profile"]);
        assert_eq!(s.ok(&["result", id])["model"], "full-car-14@1.1.0");
        s.ok(&["export", id, "--out", out]);
    }
    let trace = s.read("first.csv");
    assert!(trace == s.read("second.csv"), "reimport changed the trace");
    let header = trace.lines().next().unwrap();
    assert_eq!(header.split(',').count(), 80);
    assert!(header.ends_with("fl_tire_ux_m,fr_tire_ux_m,rl_tire_ux_m,rr_tire_ux_m,fl_tire_uy_m,fr_tire_uy_m,rl_tire_uy_m,rr_tire_uy_m"));
}

#[test]
fn extended_mm_tracks_upgrade_only_the_road_and_reject_invalid_grids() {
    let s = Sandbox::new();
    s.write("legacy.json", LEGACY);
    let args = [
        "road",
        "import",
        "legacy.json",
        "--source",
        "input.csv",
        "--out",
        "case.json",
    ];
    for bad in [
        "0,0,0\n0.2,8,-5\n0.41,0,0",
        "0.1,0,0\n0.2,0,0",
        "0,0,0\n0,0,0",
        "0,0,0\n0.2,NaN,0",
    ] {
        s.write("input.csv", format!("distance_m,left_mm,right_mm\n{bad}\n"));
        s.fail(&args, 2, "INVALID_INPUT");
        assert!(!s.path("case.json").exists());
    }
    s.write(
        "input.csv",
        "distance_m,left_mm,right_mm\n0,0,0\n0.2,8,-5\n0.4,0,0\n",
    );
    let result = s.ok(&args);
    assert_eq!(result["height_scale"], 0.001);
    let plan = s.ok(&["plan", "case.json"]);
    assert_eq!(plan["model"], "full-car-14@1.1.0");
    assert_eq!(plan["tire_model"], "brush");
    assert_eq!(plan["suspension_model"], "linear");
    assert_eq!(
        plan["input"]["road"]["heights_m"][1],
        json!([0.008, -0.005])
    );
    assert_eq!(
        s.ok(&["run", "case.json"])["summary"]["profile_end_exceeded"],
        true
    );
    assert_eq!(s.read("legacy.json"), LEGACY);
    let legacy = s.ok(&["plan", "legacy.json"]);
    assert_eq!(legacy["model"], "full-car-14@1.0.0");
    assert!(legacy.get("profile").is_none());
    assert_eq!(plan["input"]["case_id"], legacy["case_id"]);
    assert_eq!(plan["input"]["vehicle"], legacy["input"]["vehicle"]);
}

#[test]
fn extended_profile_corruption_blocks_replay_export_and_id_reuse() {
    let s = Sandbox::new();
    s.write("car.json", ADVANCED);
    let cmd = ["run", "car.json", "--request-id", "profile-check"];
    let run = s.ok(&cmd);
    let id = run["run_id"].as_str().unwrap();
    let manifest = s.path(run["results"].as_str().unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let path = manifest.with_file_name("profile.vmsroad");
    let (case, trace) = vms_runner::full::load_trace(root, id).unwrap();
    assert_eq!(case, vms_runner::full::parse(ADVANCED.as_bytes()).unwrap());
    assert_eq!(trace.len(), case.ticks() as usize + 1);
    assert!(trace.iter().any(|s| s.state[28..].iter().any(|v| *v != 0.)));
    let mut bytes = fs::read(&path).unwrap();
    bytes[16] ^= 1;
    fs::write(&path, &bytes).unwrap();
    for args in [
        &cmd[..],
        &["result", id],
        &["export", id, "--out", "bad.csv"],
    ] {
        s.fail(args, 6, "INTEGRITY_ERROR");
    }
    assert!(!s.path("bad.csv").exists());
    assert!(vms_runner::full::load_trace(root, id).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    bytes[16] ^= 1;
    fs::write(path, bytes).unwrap();
    assert_eq!(s.ok(&cmd)["reused"], true);
}

#[test]
fn extended_noise_seed_identifies_the_resolved_road() {
    let s = Sandbox::new();
    let mut case = parse(include_str!("../../../examples/full/rough.json"));
    let generate = |name: &str, case: &Value| {
        s.invoke(
            &["road", "generate", "-", "--out", name],
            &case.to_string(),
            0,
        )
    };
    let a = generate("a.csv", &case);
    let b = generate("b.csv", &case);
    assert_eq!(a["profile"], b["profile"]);
    assert_eq!(a["plan_hash"], b["plan_hash"]);
    assert!(s.read("a.csv") == s.read("b.csv"));
    case["seed"] = json!(case["seed"].as_u64().unwrap() + 1);
    let c = generate("c.csv", &case);
    assert_ne!(a["plan_hash"], c["plan_hash"]);
    assert_ne!(a["profile"]["sha256"], c["profile"]["sha256"]);
    assert_ne!(a["csv_sha256"], c["csv_sha256"]);
}

#[test]
fn extended_sweeps_share_one_road_and_only_change_active_parameters() {
    let s = Sandbox::new();
    s.write("car.json", ADVANCED);
    for axis in [
        "/road/spacing_m=0.05,0.1",
        "/road/components/0/start_m=3,4",
        "/vehicle/damper_n_s_per_m=1400,1800",
        "/vehicle/spring_n_per_m=30000,31000",
        "/vehicle/longitudinal_stiffness_per_load=19,21",
        "/vehicle/front_cornering_stiffness_per_load=15,17",
        "/vehicle/rear_cornering_stiffness_per_load=14,16",
        "/vehicle/slip_speed_mps=1,2",
    ] {
        s.fail(
            &[
                "sweep",
                "car.json",
                "--backend",
                "cpu",
                "--dry-run",
                "--axis",
                axis,
            ],
            2,
            "INVALID_INPUT",
        );
    }
    let plan = s.ok(&["plan", "car.json"]);
    let sweep = s.ok(&[
        "sweep",
        "car.json",
        "--backend",
        "cpu",
        "--axis",
        "/vehicle/tire/0/stiffness_y=12,16",
        "--axis",
        "/vehicle/suspension/1/spring_n_per_m=26000,29000",
        "--top",
        "1",
    ]);
    assert_eq!(sweep["count"], 4);
    assert_eq!(sweep["profile"]["sha256"], plan["profile"]["sha256"]);
    assert_eq!(sweep["selected_input"]["road"], plan["input"]["road"]);
    let run = s.invoke(&["run", "-"], &sweep["selected_input"].to_string(), 0);
    for key in [
        "peak_az_mps2",
        "min_fz_n",
        "peak_roll_rad",
        "max_compression_m",
    ] {
        assert!(run["summary"][key].is_number());
        assert_eq!(
            sweep["rows"][0]["metrics"][key], run["summary"][key],
            "{key}"
        );
    }
}

#[test]
fn extended_contact_warns_at_refinement_limit_and_keeps_output_grid() {
    let s = Sandbox::new();
    let mut case = parse(include_str!("../../../examples/full/contact.json"));
    for (step, limited) in [(1000, true), (250, false)] {
        case["solver"]["step_us"] = json!(step);
        let run = s.invoke(&["run", "-"], &case.to_string(), 0);
        let result = s.ok(&["result", run["run_id"].as_str().unwrap()]);
        assert_eq!(result["summary"], run["summary"]);
        let ticks = case["solver"]["duration_us"].as_u64().unwrap() / step;
        assert_eq!(run["samples"], ticks + 1);
        let summary = &run["summary"];
        let integration = &summary["integration"];
        assert!(integration["accepted_internal_steps"].as_u64().unwrap() >= ticks);
        assert_eq!(
            integration["intervals_at_limit"].as_u64().unwrap() > 0,
            limited
        );
        assert_eq!(summary.get("warning").is_some(), limited);
        let sweep = s.invoke(
            &[
                "sweep",
                "-",
                "--axis",
                "/speed_kmh=72",
                "--backend",
                "cpu",
                "--top",
                "1",
            ],
            &case.to_string(),
            0,
        );
        assert_eq!(sweep.get("refinement").is_some(), limited);
        if limited {
            assert_eq!(sweep["refinement"]["limited_cases"], 1);
            assert_eq!(
                sweep["rows"][0]["metrics"]["intervals_at_limit"],
                integration["intervals_at_limit"]
            );
        }
        if limited {
            assert!(
                summary["warning"]
                    .as_str()
                    .unwrap()
                    .contains("smaller step")
            );
        }
    }
}
