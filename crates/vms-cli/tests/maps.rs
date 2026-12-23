//! Real vms CLI with tiny invented road extracts only.
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use tempfile::TempDir;

struct Work(TempDir);
impl Work {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn command(&self, args: &[&str], stdin: &[u8], code: i32) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_vms"))
            .current_dir(self.0.path())
            .arg("map")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?} {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        self.command(args, b"", 0)
    }
}

#[test]
fn sample_obstacle_and_no_clobber() {
    let w = Work::new();
    let file = w.0.path().join("map.json");
    let saved = w.ok(&["sample", "--out", "map.json"]);
    assert_eq!(saved["summary"]["roads"], 2);
    let bytes = fs::read(&file).unwrap();
    assert_eq!(
        w.ok(&["sample"]),
        serde_json::from_slice::<Value>(&bytes).unwrap()
    );
    assert_eq!(
        w.command(&["sample", "--out", "map.json"], b"", 3)["error"]["code"],
        "ALREADY_EXISTS"
    );
    assert_eq!(fs::read(&file).unwrap(), bytes);
    w.ok(&[
        "add-obstacle",
        "map.json",
        "--id",
        "car-1",
        "--kind",
        "car",
        "--x",
        "5",
        "--y",
        "-1.5",
        "--yaw-deg",
        "-45",
        "--length-m",
        "4.9",
        "--out",
        "car.json",
    ]);
    let body = w.ok(&["inspect", "car.json"]);
    let car = &body["obstacles"][2];
    assert_eq!(car["position_m"][1], -1.5);
    assert_eq!(car["yaw_deg"], -45.);
    assert_eq!(car["size_m"][0], 4.9);
    let restored = w.ok(&["remove-obstacle", "car.json", "--id", "car-1"]);
    assert_eq!(restored, w.ok(&["sample"]));
    w.command(
        &[
            "add-obstacle",
            "car.json",
            "--id",
            "car-1",
            "--kind",
            "box",
            "--x",
            "1",
            "--y",
            "2",
            "--out",
            "duplicate.json",
        ],
        b"",
        2,
    );
    assert!(!w.0.path().join("duplicate.json").exists());
    w.command(&["to-geo", "map.json", "--x", "1", "--y", "2"], b"", 2);
}

#[test]
fn synthetic_osm_to_geo_and_back() {
    let w = Work::new();
    let xml = br#"<osm><node id="1" lat="0" lon="0"/><node id="2" lat="0.001" lon="0"/>
        <way id="30"><nd ref="1"/><nd ref="2"/><tag k="highway" v="primary"/></way></osm>"#;
    let receipt = w.command(
        &[
            "import",
            "-",
            "--lat",
            "0",
            "--lon",
            "0",
            "--heading-deg",
            "90",
            "--out",
            "road.json",
        ],
        xml,
        0,
    );
    assert_eq!(receipt["summary"]["osm"]["inferred_width"], 1);
    let info = w.ok(&["inspect", "road.json"]);
    assert_eq!(info["roads"][0]["id"], "osm-30");
    let local = w.ok(&["to-local", "road.json", "--lat", "0.001", "--lon", "0"]);
    let y = local["y_m"].as_f64().unwrap();
    // Facing east, north is on the left (+y).
    assert!((y - 110.574276).abs() < 1e-5);
    let geo = w.ok(&["to-geo", "road.json", "--x", "0", "--y", &y.to_string()]);
    assert!((geo["lat_deg"].as_f64().unwrap() - 0.001).abs() < 1e-10);
    let aligned = w.ok(&["align", "road.json", "--road", "osm-30", "--reverse"]);
    assert!(aligned["roads"][0]["centerline"][0][0].as_f64().unwrap() > 110.);
    assert_eq!(aligned["osm"], info["summary"]["osm"]);
    w.command(
        &["align", "road.json", "--road", "osm-30", "--point", "0"],
        b"",
        2,
    );
    w.command(&["import", "road.json", "--lat", "0"], b"", 2);
    w.command(&["import", "road.json", "--heading-deg", "0"], b"", 2);
}

#[test]
fn invalid_map_and_oversize_input_never_write() {
    let w = Work::new();
    for invalid in [
        b"".as_slice(),
        br#"{"roads":[],"obstacles":[],"typo":true}"#,
    ] {
        w.command(&["inspect", "-"], invalid, 2);
    }
    fs::File::create(w.0.path().join("large.osm"))
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    let rejected = w.command(&["import", "large.osm", "--out", "invalid.json"], b"", 2);
    assert_eq!(rejected["error"]["code"], "INPUT_TOO_LARGE");
    assert!(!w.0.path().join("invalid.json").exists());
}

#[test]
fn overpass_auto_origin_keeps_source_and_skips_incomplete_ways() {
    let w = Work::new();
    let json=br#"{"elements":[{"type":"way","id":1,"nodes":[5,6],"tags":{"highway":"secondary"}},
    {"type":"way","id":2,"geometry":[{"lat":0,"lon":0},{"lat":0,"lon":0.001}],"tags":{"highway":"service"}}]}"#;
    let map = w.command(&["import", "-", "--out", "-"], json, 0);
    assert_eq!(map["origin"]["heading_deg"], 90.);
    let body = w.command(&["inspect", "-"], &serde_json::to_vec(&map).unwrap(), 0);
    assert_eq!(body["summary"]["osm"]["skipped_incomplete"], 1);
    assert!(
        body["summary"]["osm"]["attribution"]
            .as_str()
            .unwrap()
            .contains("OpenStreetMap")
    );
}
