//! Measured and exported tables: import, replay, comparison and tire benches.
mod common;
use common::*;

const FORCE_TEST: &str = include_str!("../../../examples/full/tire-test.csv");

#[test]
fn result_export_si_compare_and_sampled_replay() {
    let s = Sandbox::quarter();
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
    let s = Sandbox::quarter();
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
    let s = Sandbox::quarter();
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
fn road_datum_and_force_phase_are_part_of_the_comparison() {
    let s = Sandbox::quarter();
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
fn tire_comparison_keeps_directions_axles_and_groups_separate() {
    let s = Sandbox::quarter();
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
    let s = Sandbox::quarter();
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
