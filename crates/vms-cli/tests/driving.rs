//! An agent can go from the catalog to stored results with the CLI alone.
mod common;
use common::*;
use serde_json::{Value, json};
use std::fs;

fn first_scenario(s: &Sandbox) -> String {
    text(&s.ok("catalog")["scenarios"][0]["id"]).into()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}
fn rows(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}

#[test]
fn every_scenario_resolves_through_the_pipe_with_its_recommendation() {
    let s = Sandbox::new();
    let catalog = s.ok("catalog --json");
    assert!(!rows(&catalog["scenarios"]).is_empty());
    for scenario in rows(&catalog["scenarios"]) {
        let id = text(&scenario["id"]);
        for key in ["title", "group", "description", "watch"] {
            assert!(!text(&scenario[key]).is_empty(), "{id}/{key}");
        }
        let case = s.ok(&["create", "--scenario", id]);
        assert_eq!(case["case_id"], id);
        assert_eq!(case["speed_kmh"], scenario["recommended"]["speed_kmh"]);
        assert_eq!(
            case["solver"]["duration_us"].as_f64().unwrap() / 1e6,
            scenario["recommended"]["duration_s"].as_f64().unwrap()
        );
        let plan = s.invoke(&["plan", "-"], case.to_string(), 0);
        assert_eq!(plan["input"], case, "{id}");
        assert_eq!(plan["model"], catalog["model"], "{id}");
    }
    // Reading the catalog and piping cases leave nothing behind.
    assert_eq!(fs::read_dir(s.path(".")).unwrap().count(), 0);
}

#[test]
fn every_catalog_choice_is_accepted_and_recorded() {
    let s = Sandbox::new();
    let catalog = s.ok(&["catalog"]);
    let id = text(&catalog["scenarios"][0]["id"]);
    for vehicle in rows(&catalog["vehicles"]) {
        let kind = text(&vehicle["id"]);
        let case = s.ok(&["create", "--scenario", id, "--vehicle", kind]);
        let (design, standard) = (&case["vehicle"]["design"], &vehicle["recommended"]);
        assert_eq!(
            design,
            &json!({"kind":kind,
                "linkage":[standard["front_suspension"],standard["rear_suspension"]],
                "ride":standard["ride"],"power":standard["power"],"driven":standard["drive"]})
        );
    }
    for (option, list, path) in [
        ("--ride", "rides", "/ride"),
        ("--power", "powers", "/power"),
        ("--drive", "drives", "/driven"),
        ("--rear-suspension", "suspensions", "/linkage/1"),
    ] {
        assert_eq!(catalog["create"]["options"][option], list);
        for item in rows(&catalog[list]) {
            let case = s.ok(&["create", "--scenario", id, option, text(&item["id"])]);
            assert_eq!(case["vehicle"]["design"].pointer(path), Some(&item["id"]));
        }
    }
    for item in rows(&catalog["suspensions"]) {
        let args = [
            "create",
            "--scenario",
            id,
            "--front-suspension",
            text(&item["id"]),
        ];
        if rows(&item["axles"]).contains(&json!("front")) {
            assert_eq!(s.ok(&args)["vehicle"]["design"]["linkage"][0], item["id"]);
        } else {
            s.fail(&args, 2, "INVALID_INPUT");
        }
    }
}

#[test]
fn every_reference_car_is_created_as_listed() {
    let s = Sandbox::new();
    let catalog = s.ok("catalog");
    let id = first_scenario(&s);
    for car in rows(&catalog["references"]) {
        let case = s.ok(&["create", "--scenario", &id, "--vehicle", text(&car["id"])]);
        assert_eq!(case["vehicle"]["design"]["variant"], car["variant"]);
        let drag = !case["vehicle"]["aero"].is_null();
        assert_eq!(drag, car["aero_default"] == "on");
        let model = ["id", "version"].map(|key| text(&case["model"][key]));
        assert_eq!(model.join("@"), text(&car["model"]));
    }
}

/// The catalog and the help repeat numbers that belong to the vehicle model.
#[test]
fn the_drag_limits_are_those_of_the_model() {
    let s = Sandbox::new();
    let catalog = s.ok("catalog");
    let id = first_scenario(&s);
    let help = String::from_utf8(s.output("create --help", "").stdout).unwrap();
    let create = ["create", "--scenario", &id, "--aero", "on"];
    let overrides = catalog["aero"]["overrides"].as_object().unwrap();
    assert!(!overrides.is_empty());
    for (option, limits) in overrides {
        let [low, high] = ["minimum", "maximum"].map(|key| limits[key].as_f64().unwrap());
        assert!(help.contains(&format!("{low}..{high}")), "{option}");
        for value in [low, high] {
            let case = s.ok(&[&create[..], &[option, &value.to_string()]].concat());
            assert_eq!(case["vehicle"]["aero"][text(&limits["field"])], value);
        }
        let beyond = (high + 0.01).to_string();
        let error = s.fail(
            &[&create[..], &[option, &beyond]].concat(),
            2,
            "INVALID_INPUT",
        );
        let message = text(&error["error"]["message"]);
        let range = format!("must be between {low} and {high}, got");
        assert!(message.contains(&range), "{option}: {message}");
    }
}

#[test]
fn explicit_conditions_survive_every_scenario() {
    let s = Sandbox::new();
    let mut vehicle = Value::Null;
    for scenario in rows(&s.ok(&["catalog"])["scenarios"]) {
        let case = s.ok(&[
            "create",
            "--scenario",
            text(&scenario["id"]),
            "--vehicle",
            "suv",
            "--ride",
            "firm",
            "--power",
            "electric",
            "--drive",
            "rear",
            "--speed-kmh",
            "37.5",
            "--duration-s",
            "7.3",
            "--step-us",
            "500",
            "--seed",
            "7",
        ]);
        assert_eq!(case["speed_kmh"], 37.5);
        assert_eq!(case["seed"], 7);
        assert_eq!(
            case["solver"],
            json!({"method":"ros2w","step_us":500,"duration_us":7_300_000})
        );
        if vehicle.is_null() {
            vehicle = case["vehicle"].clone();
        }
        assert_eq!(case["vehicle"], vehicle, "{}", scenario["id"]);
    }
}

#[test]
fn reference_method_is_kept_or_rejected_but_never_replaced() {
    let s = Sandbox::new();
    let create = |id: &'static str, more: &[&'static str]| {
        [&["create", "--scenario", id, "--method", "rk4"], more].concat()
    };
    let case = s.ok(&create("bump-both", &[]));
    assert_eq!(case["solver"]["method"], "rk4");
    // A locking wheel on low grip is too stiff for the default 50 us substep.
    let error = s.fail(&create("slippery-brake", &[]), 2, "INVALID_INPUT");
    assert!(text(&error["error"]["message"]).contains("rk4"));
    let fine = s.ok(&create(
        "slippery-brake",
        &["--step-us", "20", "--duration-s", "0.8"],
    ));
    assert_eq!(fine["solver"]["method"], "rk4");
    assert_eq!(fine["solver"]["step_us"], 20);
}
#[test]
fn saved_cases_keep_existing_files_and_run_alone_or_in_a_batch() {
    let s = Sandbox::new();
    let id = first_scenario(&s);
    let create = [
        "create",
        "--scenario",
        &id,
        "--duration-s",
        "1",
        "--out",
        "시험 1.json",
    ];
    let made = s.ok(&create);
    assert_eq!(made["kind"], "create");
    assert_eq!(made["file"], "시험 1.json");
    assert_eq!(made["case_id"], id);
    assert_eq!(made["summary"]["duration_s"], 1.0);
    let path = s.path("시험 1.json");
    let saved = fs::read(&path).unwrap();
    let stdout = s.ok(&create[..5]);
    assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), stdout);

    let mut other = create.to_vec();
    other.extend(["--vehicle", "suv"]);
    assert_eq!(s.invoke(&other, "", 3)["error"]["code"], "ALREADY_EXISTS");
    assert_eq!(fs::read(&path).unwrap(), saved);

    let hash = text(&made["plan_hash"]);
    assert_eq!(s.ok(&["plan", "시험 1.json"])["plan_hash"], hash);
    let run = s.ok(&["run", "시험 1.json", "--plan-hash", hash]);
    assert_eq!(run["samples"], 1001);
    assert_eq!(
        s.ok(&["result", text(&run["run_id"])])["summary"],
        run["summary"]
    );
    let piped = s.invoke(&["run", "-"], stdout.to_string(), 0);
    assert_eq!(piped["plan_hash"], hash);
    assert_eq!(piped["summary"], run["summary"]);

    let speed = stdout["speed_kmh"].as_f64().unwrap();
    let axis = format!("/speed_kmh={speed},{}", speed + 5.0);
    let batch = s.ok(&["sweep", "시험 1.json", "--axis", &axis, "--backend", "cpu"]);
    assert_eq!(rows(&batch["rows"]).len(), 2);
    assert_eq!(
        batch["rows"][0]["metrics"]["peak_az_mps2"],
        run["summary"]["peak_az_mps2"]
    );
}

#[test]
fn rejects_unknown_choices_and_impossible_conditions_without_a_file() {
    let s = Sandbox::new();
    let id = first_scenario(&s);
    let unknown = s.fail(
        &["create", "--scenario", "nope", "--out", "x.json"],
        2,
        "UNKNOWN_SCENARIO",
    );
    assert!(text(&unknown["error"]["message"]).contains(&id));
    s.fail(&["create"], 2, "INVALID_ARGUMENT");
    for (option, value, code) in [
        ("--vehicle", "truck", "INVALID_ARGUMENT"),
        ("--ride", "FIRM", "INVALID_ARGUMENT"),
        ("--method", "euler", "INVALID_ARGUMENT"),
        ("--fps", "60", "INVALID_ARGUMENT"),
        ("--front-suspension", "leaf_axle", "INVALID_INPUT"),
        ("--duration-s", "0", "INVALID_INPUT"),
        ("--duration-s", "NaN", "INVALID_INPUT"),
        ("--duration-s", "1.0005", "INVALID_INPUT"),
        ("--duration-s", "41", "INVALID_INPUT"),
        ("--step-us", "0", "INVALID_INPUT"),
        ("--speed-kmh", "NaN", "INVALID_INPUT"),
        ("--speed-kmh", "9999", "INVALID_INPUT"),
    ] {
        s.fail(
            &[
                "create",
                "--scenario",
                &id,
                option,
                value,
                "--out",
                "x.json",
            ],
            2,
            code,
        );
    }
    assert_eq!(fs::read_dir(s.path(".")).unwrap().count(), 0);
}

#[test]
fn ioniq5_is_a_versioned_suv_and_retains_its_identity_without_drag() {
    let s = Sandbox::new();
    let args = ["create", "--scenario", "cruise-flat", "--vehicle", "ioniq5"];
    let case = s.ok(&args);
    let v = &case["vehicle"];
    assert_eq!(v["design"]["variant"], "ioniq5-kr-lr-rwd-19-v1");
    assert_eq!(v["design"]["kind"], "suv");
    assert_eq!(v["aero"]["cd"], 0.288);
    let no_drag = s.ok(&[&args[..], &["--aero", "off"]].concat());
    assert!(no_drag["vehicle"].get("aero").is_none());
    for example in [case, no_drag] {
        let plan = s.invoke(&["plan", "-"], example.to_string(), 0);
        assert_eq!(plan["model"], "full-car-14@1.4.0");
        assert_eq!(plan["input"], example);
    }
    for option in [["--drive", "all"], ["--power", "gasoline"]] {
        s.fail(&[&args[..], &option].concat(), 2, "INVALID_INPUT");
    }
}

#[test]
fn drag_is_explicit_and_uses_the_selected_vehicle() {
    let s = Sandbox::new();
    let catalog = s.ok(&["catalog"]);
    assert_eq!(catalog["aero"]["model"], "full-car-14@1.3.0");
    assert_eq!(catalog["create"]["defaults"]["aero"], "off");
    for vehicle in rows(&catalog["vehicles"]) {
        let args = [
            "create",
            "--scenario",
            "bump-both",
            "--vehicle",
            text(&vehicle["id"]),
        ];
        let old = s.ok(&args);
        assert_eq!(old, s.ok(&[&args[..], &["--aero", "off"]].concat()));
        assert!(old["vehicle"].get("aero").is_none());
        let case = s.ok(&[&args[..], &["--aero", "on"]].concat());
        assert_eq!(case["model"]["version"], "1.3.0");
        assert_eq!(case["vehicle"]["aero"], vehicle["aero"]);
        let plan = s.invoke(&["plan", "-"], case.to_string(), 0);
        assert_eq!(plan["input"], case);
        assert_eq!(plan["model"], catalog["aero"]["model"]);
    }
}

#[test]
fn drag_overrides_preserve_other_defaults_and_round_trip_to_disk() {
    let s = Sandbox::new();
    let mut args = vec![
        "create",
        "--scenario",
        "lane-single",
        "--vehicle",
        "suv",
        "--aero",
        "on",
        "--cd",
        "0",
    ];
    let mut expected = json!({"cd":0.0,"front_area_m2":2.65,"density_kg_m3":1.225});
    assert_eq!(s.ok(&args)["vehicle"]["aero"], expected);
    args.extend([
        "--front-area-m2",
        "2.4",
        "--density-kg-m3",
        "1.1",
        "--out",
        "drag.json",
    ]);
    expected["front_area_m2"] = json!(2.4);
    expected["density_kg_m3"] = json!(1.1);
    let receipt = s.ok(&args);
    assert_eq!(receipt["summary"]["aero"], expected);
    let plan = s.ok(&["plan", "drag.json"]);
    assert_eq!(plan["input"]["vehicle"]["aero"], expected);
    assert_eq!(plan["plan_hash"], receipt["plan_hash"]);
    assert_eq!(plan["aero"]["factor_kg_per_m"], 0.);
}

#[test]
fn drag_overrides_cannot_be_ignored_or_silently_clamped() {
    let s = Sandbox::new();
    let base = ["create", "--scenario", "bump-both", "--out", "bad.json"];
    s.fail(
        &[&base[..], &["--aero", "auto"]].concat(),
        2,
        "INVALID_ARGUMENT",
    );
    for (flag, bad) in [
        ("--cd", "2.001"),
        ("--front-area-m2", "0"),
        ("--density-kg-m3", "NaN"),
    ] {
        for mode in [&[][..], &["--aero", "off"]] {
            let result = s.fail(
                &[&base[..], mode, &[flag, "1"]].concat(),
                2,
                "INVALID_INPUT",
            );
            assert_eq!(result["error"]["path"], flag);
        }
        s.fail(
            &[&base[..], &["--aero", "on", flag, bad]].concat(),
            2,
            "INVALID_INPUT",
        );
    }
    assert!(!s.path("bad.json").exists());
}

#[test]
fn driving_schema_and_model_are_discoverable() {
    let s = Sandbox::new();
    let model = s.ok(&["catalog"])["model"].clone();
    assert_eq!(model, "full-car-14@1.2.0");
    let schema = s.ok(&["schema", "request", "--model", text(&model)]);
    assert!(schema["properties"]["vehicle"].is_object());
    let models = s.ok(&["models", "list"]);
    let row = rows(&models["models"])
        .iter()
        .find(|m| m["id"] == "full-car-14" && m["version"] == "1.2.0")
        .unwrap();
    // The advertised signals are the columns of an actual run.
    let case = s.ok(&[
        "create",
        "--scenario",
        &first_scenario(&s),
        "--duration-s",
        "0.1",
    ]);
    let run = s.invoke(&["run", "-"], case.to_string(), 0);
    s.ok(&["export", text(&run["run_id"]), "--out", "signals.csv"]);
    let csv = fs::read_to_string(s.path("signals.csv")).unwrap();
    assert_eq!(
        json!(csv.lines().next().unwrap().split(',').collect::<Vec<_>>()),
        row["signals"]
    );
}
