use serde_json::{Value, json};
use std::fs;
use vms_runner::{
    digest,
    full::{self, Case, parse},
};
use vms_vehicle::catalog::{Design, VehicleKind};

const EXAMPLE: &[u8] = include_bytes!("../../../examples/full/driving.json");
const ROUGH: &[u8] = include_bytes!("../../../examples/full/rough.json");

fn decode(v: &Value) -> vms_runner::Result<Case> {
    parse(v.to_string().as_bytes())
}

#[test]
fn example_completes_one_steering_cycle() {
    let case = parse(EXAMPLE).unwrap();
    let samples = full::preview(&case).unwrap();
    assert_eq!(samples.len(), 2401);
    assert!(samples[700].obs.steer_rad[0] > 0.);
    assert!(samples[1700].obs.steer_rad[0] < 0.);
    assert_eq!(samples[2400].obs.steer_rad[0], 0.);
}

#[test]
fn garage_and_program_can_be_selected_independently() {
    let mut case = parse(EXAMPLE).unwrap();
    assert_eq!(case.params, Design::standard(VehicleKind::Suv).params());
    let original = case.hash();
    case.params.sprung_mass_kg += 17.25;
    assert_ne!(case.hash(), original);
    assert_eq!(decode(&case.to_json()).unwrap(), case);
    let program = case.input.controls.program.take().unwrap();
    assert_eq!(case.model(), full::DRIVING);
    assert_eq!(decode(&case.to_json()).unwrap(), case);
    case.params.tire = None;
    case.params.suspension = None;
    assert_eq!(decode(&case.to_json()).unwrap(), case);
    case.params = Default::default();
    assert_eq!(case.model(), full::MODEL);
    case.input.controls.program = Some(program);
    assert!(decode(&case.to_json()).is_err()); // Pedal requires a design.
    case.input.controls.program.as_mut().unwrap().pedal = 0.;
    assert_eq!(case.model(), full::DRIVING);
    assert_eq!(case.to_json()["vehicle"]["preset"], "sedan-demo@1.0.0");
    assert_eq!(decode(&case.to_json()).unwrap(), case);
}

#[test]
fn reject_missing_unknown_null_and_mismatched_fields() {
    let expanded = parse(EXAMPLE).unwrap().to_json();
    for (parent, key, value) in [
        ("/model", "version", json!("1.1.0")),
        ("/model", "version", json!("1.0.0")),
        ("/vehicle", "preset", json!("sedan-demo@1.0.0")),
        ("/vehicle", "design", Value::Null),
        ("/vehicle/design", "unknown", json!(1)),
        ("/vehicle/design", "kind", json!("unknown")),
        ("/controls", "program", Value::Null),
        ("/controls", "front_drive_nm", json!(10)),
        ("/controls/program", "unknown", json!(1)),
        ("/controls/program", "grip", json!([1, 0])),
        ("/controls/program/steer_wave", "unknown", json!(1)),
        ("/controls/program/steer_wave", "cycles", json!(1.25)),
    ] {
        let mut v = expanded.clone();
        v.pointer_mut(parent).unwrap()[key] = value;
        assert!(decode(&v).is_err(), "{parent}/{key}");
    }
    for (parent, key) in [
        ("/vehicle", "a_m"),
        ("/vehicle/tire/0", "stiffness_y"),
        ("/vehicle/suspension/1", "spring_n_per_m"),
    ] {
        let mut v = expanded.clone();
        v.pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key)
            .unwrap();
        assert!(decode(&v).is_err(), "{parent}/{key}");
    }
    for mut v in [Case::default().to_json(), parse(ROUGH).unwrap().to_json()] {
        v["model"]["version"] = json!("1.2.0");
        assert!(decode(&v).is_err());
    }
}

#[test]
fn seeded_history_keeps_versioned_hash_and_columns() {
    let root = std::env::temp_dir().join(format!(
        "vms-catalog-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let mut driving = parse(EXAMPLE).unwrap();
    let rough = parse(ROUGH).unwrap();
    let mut v = driving.to_json();
    v["road"] = rough.to_json()["road"].clone();
    driving = decode(&v).unwrap();
    let before = driving.describe()["profile"].clone();
    driving.reseed(43).unwrap();
    assert_ne!(before, driving.describe()["profile"]);
    assert_eq!(driving, decode(&driving.to_json()).unwrap());
    let mut aero = driving.clone();
    aero.params.aero = Some(VehicleKind::Suv.aero());
    let reference = Case {
        params: Design::ioniq5().params(),
        ..Case::default()
    };
    for (mut c, version, width, valid) in [
        (Case::default(), "0.2.0", 72, true),
        (Case::default(), "0.3.0", 72, true),
        (Case::default(), "0.4.0", 72, true),
        (rough.clone(), "0.2.0", 80, false),
        (rough.clone(), "0.3.0", 80, true),
        (rough, "0.4.0", 80, true),
        (driving.clone(), "0.3.0", 80, false),
        (driving.clone(), "0.4.0", 80, true),
        (driving, vms_runner::APP_VERSION, 80, true),
        (aero.clone(), "0.4.0", 80, false),
        (aero.clone(), "0.5.0", 80, true),
        (aero, vms_runner::APP_VERSION, 80, true),
        (reference.clone(), "0.5.0", 80, false),
        (reference, vms_runner::APP_VERSION, 80, true),
        (Case::default(), "0.1.0", 72, false),
    ] {
        c.duration_us = 10 * c.step_us;
        let receipt = full::run(&root, &c, None, None).unwrap();
        let id = receipt["run_id"].as_str().unwrap();
        let dir = root.join(id);
        assert_eq!(
            csv::Reader::from_path(dir.join("signals.csv"))
                .unwrap()
                .headers()
                .unwrap()
                .len(),
            width
        );
        if version != vms_runner::APP_VERSION {
            // Reconstruct the historical envelope using the original version-specific hash.
            let mut m: Value =
                serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
            let mut payload = json!({"input":c.to_json(),"app_version":version,"model":c.model()});
            if let Some(profile) = m["plan"].get("profile") {
                payload["profile_sha256"] = profile["sha256"].clone();
            }
            let hash = digest(payload.to_string().as_bytes());
            m["app_version"] = json!(version);
            m["plan_hash"] = json!(hash);
            m["plan"]["plan_hash"] = json!(hash);
            let bytes = serde_json::to_vec_pretty(&m).unwrap();
            fs::write(dir.join("manifest.sha256"), digest(&bytes)).unwrap();
            fs::write(dir.join("manifest.json"), bytes).unwrap();
            fs::write(
                dir.join("plan.json"),
                serde_json::to_vec_pretty(&m["plan"]).unwrap(),
            )
            .unwrap();
        }
        let loaded = full::load_trace(&root, id);
        if valid {
            let (restored, trace) = loaded.unwrap();
            assert_eq!(restored, c);
            assert_eq!(trace.len(), 11);
        } else {
            assert!(loaded.is_err());
        }
    }
    fs::remove_dir_all(root).unwrap();
}
