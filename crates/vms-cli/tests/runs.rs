//! Stored runs: identity, repeated requests, interrupted and damaged runs.
mod common;
use common::*;
use serde_json::json;
use std::fs;

#[test]
fn architecture_example_executes_as_full_car_not_quarter() {
    let s = Sandbox::quarter();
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
fn request_identity_and_plan_guard() {
    let s = Sandbox::quarter();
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
fn modified_summary_and_plan_bytes_fail_integrity_checks() {
    let s = Sandbox::quarter();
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
    let s = Sandbox::quarter();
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
fn keyed_job_distinguishes_busy_failed_and_interrupted() {
    let s = Sandbox::quarter();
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
fn extended_profile_corruption_blocks_replay_export_and_id_reuse() {
    let s = Sandbox::quarter();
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
fn extended_contact_warns_at_refinement_limit_and_keeps_output_grid() {
    let s = Sandbox::quarter();
    let mut case = parse(include_str!("../../../examples/full/contact.json"));
    for (step, limited) in [(1000, true), (250, false)] {
        case["solver"]["step_us"] = json!(step);
        let run = s.invoke(&["run", "-"], case.to_string(), 0);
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
            case.to_string(),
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
