use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{f64::consts::PI, fs, path::Path};
use vms_lab::{
    import::load_traffic,
    world::{MAX_TRAFFIC, Motion},
};
use vms_vehicle::VehicleKind;

const HEADER: &str = "time_s,actor_id,kind,x_m,y_m,z_m,yaw_rad,world_vx_mps,world_vy_mps,length_m,width_m,height_m\n";
const BODY: &str = concat!(
    "0,Z.1,sedan,10,0,0,0,10,0,4,2,1.5\n",
    "0.1,Z.1,sedan,11,0,0,0,10,0,4,2,1.5\n",
    "0.3,a_2,suv,20,-2,0.1,0,10,1,4.5,2,1.6\n",
    "0.4,a_2,suv,21,-1.9,0.1,0,10,1,4.5,2,1.6\n",
);

fn package(dir: &Path, data: &[u8], change: impl FnOnce(&mut Value)) {
    let mut meta = json!({
        "schema_version": "1.0",
        "kind": "traffic",
        "format": "vms-traffic@1",
        "csv": "lead.csv",
        "csv_sha256": format!("{:x}", Sha256::digest(data)),
        "rows": 4,
        "step_us": 100000,
        "samples": 5,
        "actors": 2,
        "frame": "world_x_forward_y_left_z_up",
        "reference": "box_bottom_center",
        "origin": {"x_m": 100., "y_m": -4.8, "z_m": 10., "yaw_rad": 1.},
        "source": {"tool": "sumo", "tool_version": "SUMO 1.29.0",
                   "data_origin": "synthetic", "kinds": {"passenger": "sedan"}}
    });
    change(&mut meta);
    fs::write(dir.join("lead.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    fs::write(dir.join("lead.csv"), data).unwrap();
}

/// The Python package works without this program, so it has its own lists.
#[test]
fn the_python_package_writes_what_can_be_read() {
    let script = include_str!("../../../tools/python/vmslink/traffic.py");
    let line = |start: &str| {
        let found = script.lines().find_map(|line| line.strip_prefix(start));
        found.unwrap()
    };
    let kinds = VehicleKind::ALL.map(|kind| format!("{:?}", kind.id()));
    assert_eq!(line("KINDS = "), format!("({})", kinds.join(", ")));
    let limits = line("ACTOR_LIMIT, DURATION_LIMIT_US, STEP_RANGE_US = ");
    assert!(limits.starts_with(&format!("{MAX_TRAFFIC}, ")), "{limits}");
}

#[test]
fn either_path_returns_unchanged_world_coordinates_and_recorded_velocity() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!("{HEADER}{BODY}").replace(
        "0.3,a_2,suv,20,-2,0.1,0,",
        &format!("0.3000000001,a_2,suv,20,-2,0.1,{PI},"),
    );
    package(dir.path(), text.as_bytes(), |_| {});
    let from_csv = load_traffic(&dir.path().join("lead.csv")).unwrap();
    assert_eq!(
        from_csv,
        load_traffic(&dir.path().join("lead.json")).unwrap()
    );
    assert_eq!(
        from_csv
            .iter()
            .map(|actor| actor.id.as_str())
            .collect::<Vec<_>>(),
        ["Z.1", "a_2"]
    );
    let suv = &from_csv[1];
    assert_eq!(suv.kind, VehicleKind::Suv);
    assert_eq!(suv.size_m, [4.5, 2., 1.6]);
    let Motion::Trajectory { points } = &suv.motion else {
        panic!("expected a trajectory")
    };
    assert_eq!(points.len(), 2);
    let p = points[0];
    assert_eq!(
        [p.time_s, p.x_m, p.y_m, p.z_m, p.yaw_rad],
        [0.3, 20., -2., 0.1, PI]
    );
    assert_eq!(p.velocity_mps, Some([10., 1.]));
}

#[test]
fn rejects_inconsistent_metadata_and_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!("{HEADER}{BODY}");
    let path = dir.path().join("lead.csv");
    for (key, value, expected) in [
        ("csv", json!("../lead.csv"), "must name its sibling"),
        ("rows", json!(3), "row count"),
        ("actors", json!(3), "count differs"),
        ("step_us", json!(0), "step_us"),
        ("samples", json!(402), "at most 40 s"),
        ("frame", json!("other"), "metadata identity"),
        ("unknown", json!(true), "unknown field"),
        ("csv_sha256", json!("F".repeat(64)), "lowercase"),
    ] {
        package(dir.path(), text.as_bytes(), |m| m[key] = value);
        let error = load_traffic(&path).unwrap_err();
        assert!(error.contains(expected), "{key}: {error}");
    }
    package(dir.path(), text.as_bytes(), |m| {
        m["source"].as_object_mut().unwrap().remove("tool");
    });
    assert!(load_traffic(&path).unwrap_err().contains("missing field"));
    package(dir.path(), text.as_bytes(), |_| {});
    fs::write(&path, text.replace("Z.1", "Z.2")).unwrap();
    assert!(
        load_traffic(&path)
            .unwrap_err()
            .contains("differs from csv_sha256")
    );
}

#[test]
fn rejects_invalid_csv_even_when_correctly_hashed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("lead.json");
    let text = format!("{HEADER}{BODY}");
    for (input, expected) in [
        (text.replace('\n', "\r\n"), "whitespace"),
        (format!("\u{feff}{text}"), "no BOM"),
        (text.replace("0.1,Z", "0.1, Z"), "whitespace"),
        (text.replace("0.1,Z", "0.1,Zé"), "actor_id"),
        (
            text.replace("0.1,Z", "0.100000005,Z"),
            "off the fixed sample grid",
        ),
        (text.replace("0.1,Z", "0,Z"), "duplicates"),
        (text.replace("0.1,Z", "0.2,Z"), "missing tick"),
        (text.replace("sedan,11", "sport,11"), "dimensions changed"),
        (text.replace("sedan,11", "sedan,NaN"), "finite number"),
        (
            text.replace(",0,10,0,4,2,", ",-3.141592653589793,10,0,4,2,"),
            "(-pi, pi]",
        ),
        (text.replace("0.3,a_2", "0.1,A_2"), "ordered by tick"),
        (text.replace("4.5,2", "4.5,31"), "dimensions"),
        (text.replace("4.5,2", "4.5,6"), "cannot be replayed"),
        (text.trim_end().to_owned(), "end with LF"),
    ] {
        package(dir.path(), input.as_bytes(), |_| {});
        let error = load_traffic(&file).unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
    }
    let mut invalid_utf8 = text.into_bytes();
    invalid_utf8.push(0xff);
    package(dir.path(), &invalid_utf8, |_| {});
    assert!(load_traffic(&file).unwrap_err().contains("utf-8"));
}

#[test]
fn checks_replay_limits_and_size_before_parsing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("lead.csv");
    let only_one = format!("{HEADER}{}", BODY.lines().next().unwrap()) + "\n";
    package(dir.path(), only_one.as_bytes(), |m| {
        m["rows"] = json!(1);
        m["actors"] = json!(1);
    });
    assert!(load_traffic(&file).unwrap_err().contains("needs 2 to"));

    let text = format!("{HEADER}{BODY}").replace("sedan,11", "sedan,17");
    package(dir.path(), text.as_bytes(), |_| {});
    assert!(
        load_traffic(&file)
            .unwrap_err()
            .contains("disagrees with the positions")
    );

    let meta = fs::OpenOptions::new()
        .write(true)
        .open(dir.path().join("lead.json"))
        .unwrap();
    meta.set_len(1024 * 1024 + 1).unwrap();
    assert!(load_traffic(&file).unwrap_err().contains("1048576 bytes"));
}
