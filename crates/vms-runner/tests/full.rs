use serde_json::json;
use vms_runner::{
    self as runner,
    full::{self, Case, parse, preview},
};
use vms_vehicle::idx;

const BUMP: &[u8] = include_bytes!("../../../examples/full/bump.json");
const LEFT: &[u8] = include_bytes!("../../../examples/full/left.json");
const STEER: &[u8] = include_bytes!("../../../examples/full/steer.json");
const DOCS: &[u8] = include_bytes!("../../../docs/architecture/examples/bump.json");

#[test]
fn examples_match_the_physical_cases() {
    let case = parse(BUMP).unwrap();
    assert_eq!(case, Case::default());
    let reference = parse(DOCS).unwrap();
    assert_eq!(
        reference,
        Case {
            method: vms_vehicle::Method::Rk4,
            ..case.clone()
        }
    );
    assert_ne!(case.hash(), reference.hash());
    assert_eq!(reference.describe()["substeps"], reference.substeps());
    let y = preview(&reference).unwrap();
    assert_eq!(y.len(), 2401);
    assert!(y.iter().any(|s| s.obs.body_az_mps2.abs() > 0.1));
    let left = preview(&parse(LEFT).unwrap()).unwrap();
    assert!(
        left.iter()
            .all(|s| s.obs.road_m[1] == 0. && s.obs.road_m[3] == 0.)
    );
    assert!(left.iter().any(|s| s.state[idx::ROLL].abs() > 1e-4));
    let turn = preview(&parse(STEER).unwrap()).unwrap();
    let last = turn.last().unwrap();
    assert!(last.state[idx::Y] > 0. && last.state[idx::YAW] > 0.);
    assert!(last.obs.steer_rad[0] > 0. && last.obs.steer_rad[2] < 0.);
    for src in [BUMP, LEFT, STEER, DOCS] {
        let c = parse(src).unwrap();
        assert_eq!(parse(c.to_json().to_string().as_bytes()).unwrap(), c);
    }
}

#[test]
fn reject_ambiguous_or_unsupported_inputs() {
    let c = Case::default();
    for (parent, key, value) in [
        ("", "extra", json!(1)),
        ("", "case_id", json!("../bad")),
        ("", "seed", json!(-1)),
        ("/vehicle", "preset", json!("other")),
        ("/vehicle", "drag", json!(0.5)),
        ("/vehicle", "mu", json!(-1.)),
        ("/controls", "rear_steer", json!(0)),
        ("/controls", "brake_nm", json!(-1)),
        ("/road", "track", json!("front")),
        ("/road", "other", json!(5)),
        ("/road", "kind", json!("file")),
        ("/model", "version", json!("0.1.0")),
        ("/solver", "method", json!("euler")),
        ("/solver", "step_us", json!(0)),
        ("/solver", "duration_us", json!(40001000)),
        ("/solver", "duration_us", json!(1001)),
        ("/compute", "precision", json!("f32")),
    ] {
        let mut v = c.to_json();
        v.pointer_mut(parent).unwrap()[key] = value;
        assert!(parse(v.to_string().as_bytes()).is_err(), "{parent}/{key}");
    }
    let s = std::str::from_utf8(BUMP).unwrap();
    assert!(
        parse(
            s.replace("\"preset\":", "\"damper_n_s_per_m\":10,\"preset\":")
                .as_bytes()
        )
        .is_err()
    );
    assert!(parse(format!("{s}true").as_bytes()).is_err());
    let mut v = c.to_json();
    v["compute"] = json!({"backend":"auto","precision":"auto"});
    assert_eq!(parse(v.to_string().as_bytes()).unwrap(), c);
    v["compute"] = json!({"backend":"gpu","precision":"f32"});
    assert_eq!(
        parse(v.to_string().as_bytes()).unwrap_err().code,
        "BACKEND_UNAVAILABLE"
    );
}

#[test]
fn validation_covers_gui_mutations_and_rk4_stiffness() {
    let mut c = Case::default();
    c.params.mu = f64::NAN;
    assert_eq!(
        preview(&c).unwrap_err().path.as_deref(),
        Some("/vehicle/mu")
    );
    let mut c = Case::default();
    c.input.controls.brake_nm = 20_000.;
    assert!(c.validate().is_err());
    c.step_us = 250;
    c.duration_us = 250_000;
    c.validate().unwrap();
    c.method = vms_vehicle::Method::Rk4;
    assert!(c.validate().is_err());
    c.step_us = 25;
    c.duration_us = 25 * 40_000;
    c.validate().unwrap();
    assert_eq!(c.substeps(), 1);
    c.duration_us += 25;
    assert_eq!(
        c.validate().unwrap_err().path.as_deref(),
        Some("/solver/duration_us")
    );
}

#[test]
fn checked_store_preserves_trace_and_request_identity() {
    let root = std::env::temp_dir().join(format!(
        "vms-full-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let c = parse(LEFT).unwrap();
    assert_eq!(
        full::run(&root, &c, Some("wrong"), None).unwrap_err().code,
        "PLAN_CHANGED"
    );
    let (receipt, trace) = full::run_with_trace(&root, &c).unwrap();
    let id = receipt["run_id"].as_str().unwrap();
    let (restored, samples) = full::load_trace(&root, id).unwrap();
    assert_eq!(c, restored);
    assert_eq!(samples.len(), trace.len());
    for (s, t) in samples.iter().zip(&trace) {
        assert_eq!(s.time_s, t.time_s);
        assert_eq!(s.state, t.state);
        assert_eq!(s.obs.road_m, t.obs.road_m);
        assert_eq!(s.obs.tire_fz_n, t.obs.tire_fz_n);
        assert_eq!(s.obs.tire_fx_n, t.obs.tire_fx_n);
        assert_eq!(s.obs.tire_fy_n, t.obs.tire_fy_n);
        assert_eq!(s.obs.compression_m, t.obs.compression_m);
        assert_eq!(s.obs.suspension_n, t.obs.suspension_n);
        assert_eq!(s.obs.steer_rad, t.obs.steer_rad);
        assert_eq!(s.obs.wheel_torque_nm, t.obs.wheel_torque_nm);
        assert_eq!(s.obs.slip_angle_rad, t.obs.slip_angle_rad);
        assert_eq!(s.obs.slip_ratio, t.obs.slip_ratio);
        assert_eq!(s.obs.body_ax_mps2, t.obs.body_ax_mps2);
        assert_eq!(s.obs.body_ay_mps2, t.obs.body_ay_mps2);
        assert_eq!(s.obs.body_az_mps2, t.obs.body_az_mps2);
    }
    let summary = &receipt["summary"];
    let peak = trace
        .iter()
        .max_by(|a, b| {
            a.obs
                .body_az_mps2
                .abs()
                .total_cmp(&b.obs.body_az_mps2.abs())
        })
        .unwrap();
    assert_eq!(summary["peak_az_mps2"], peak.obs.body_az_mps2.abs());
    assert_eq!(summary["peak_az_time_s"], peak.time_s);
    assert_eq!(summary["tire_fz_n_at_peak"], json!(peak.obs.tire_fz_n));
    let min_load = trace
        .iter()
        .flat_map(|s| s.obs.tire_fz_n)
        .reduce(f64::min)
        .unwrap();
    let max_stroke = trace
        .iter()
        .flat_map(|s| s.obs.compression_m)
        .map(f64::abs)
        .reduce(f64::max)
        .unwrap();
    assert_eq!(summary["min_fz_n"], min_load);
    assert_eq!(summary["max_compression_m"], max_stroke);
    for (name, index) in [
        ("peak_roll_rad", idx::ROLL),
        ("peak_pitch_rad", idx::PITCH),
        ("peak_heave_m", idx::Z),
    ] {
        assert_eq!(
            summary[name],
            trace
                .iter()
                .map(|s| s.state[index].abs())
                .reduce(f64::max)
                .unwrap()
        );
    }
    assert_eq!(runner::result(&root, id).unwrap()["summary"], *summary);
    let path = root.join("export.csv");
    runner::export(&root, id, &path).unwrap();
    let mut csv = csv::Reader::from_path(&path).unwrap();
    assert_eq!(csv.headers().unwrap().len(), 72);
    assert_eq!(csv.records().count(), trace.len());
    drop(csv);
    let source = runner::Import {
        source: vec![],
        mapping: vec![],
    };
    assert_eq!(
        runner::compare(&root, id, &source).unwrap_err().code,
        "MODEL_MISMATCH"
    );
    let key = Some("ride");
    let first = full::run(&root, &c, Some(&c.hash()), key).unwrap();
    let reused = full::run(&root, &c, None, key).unwrap();
    assert_eq!(first["run_id"], reused["run_id"]);
    assert_eq!(reused["reused"], true);
    assert_eq!(
        full::run(&root, &Case::default(), None, key)
            .unwrap_err()
            .code,
        "REQUEST_CONFLICT"
    );
    std::fs::write(root.join(id).join("signals.csv"), "corrupt").unwrap();
    assert_eq!(
        full::load_trace(&root, id).unwrap_err().code,
        "INTEGRITY_ERROR"
    );
    std::fs::remove_dir_all(root).unwrap();
}
