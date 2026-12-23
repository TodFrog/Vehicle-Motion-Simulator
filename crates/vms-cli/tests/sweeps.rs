//! Grids of cases, compared with single runs.
mod common;
use common::*;
use serde_json::json;

#[test]
fn scripted_sweeps_bind_the_input_and_preserve_outputs() {
    let s = Sandbox::quarter();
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
    let best = s.invoke(&["run", "-"], body["selected_input"].to_string(), 0);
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
    let s = Sandbox::quarter();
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
        case.to_string(),
        0,
    );
    let run = s.invoke(&["run", "-"], sweep["selected_input"].to_string(), 0);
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
fn extended_sweeps_share_one_road_and_only_change_active_parameters() {
    let s = Sandbox::quarter();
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
    let run = s.invoke(&["run", "-"], sweep["selected_input"].to_string(), 0);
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
