//! Road profiles that are generated, imported and exported.
mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;

const LEGACY: &str = include_str!("../../../examples/full/bump.json");

#[test]
fn road_export_keeps_originals_and_rejects_sampled_road() {
    let s = Sandbox::quarter();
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

#[test]
fn extended_road_round_trip_preserves_profile_and_entire_trace() {
    let s = Sandbox::quarter();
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
        let manifest = s.json(run["results"].as_str().unwrap());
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
    let s = Sandbox::quarter();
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
fn extended_noise_seed_identifies_the_resolved_road() {
    let s = Sandbox::quarter();
    let mut case = parse(include_str!("../../../examples/full/rough.json"));
    let generate = |name: &str, case: &Value| {
        s.invoke(
            &["road", "generate", "-", "--out", name],
            case.to_string(),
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
