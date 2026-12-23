//! Real vms CLI with tiny invented road extracts only.
mod common;
use common::*;
use serde_json::Value;
use std::fs;

#[test]
fn sample_obstacle_and_no_clobber() {
    let s = Sandbox::new();
    let file = s.path("map.json");
    let saved = s.ok(&["map", "sample", "--out", "map.json"]);
    assert_eq!(saved["summary"]["roads"], 2);
    let bytes = fs::read(&file).unwrap();
    assert_eq!(
        s.ok(&["map", "sample"]),
        serde_json::from_slice::<Value>(&bytes).unwrap()
    );
    assert_eq!(
        s.invoke(&["map", "sample", "--out", "map.json"], b"", 3)["error"]["code"],
        "ALREADY_EXISTS"
    );
    assert_eq!(fs::read(&file).unwrap(), bytes);
    s.ok(&[
        "map",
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
    let body = s.ok(&["map", "inspect", "car.json"]);
    let car = &body["obstacles"][2];
    assert_eq!(car["position_m"][1], -1.5);
    assert_eq!(car["yaw_deg"], -45.);
    assert_eq!(car["size_m"][0], 4.9);
    let restored = s.ok(&["map", "remove-obstacle", "car.json", "--id", "car-1"]);
    assert_eq!(restored, s.ok(&["map", "sample"]));
    s.invoke(
        &[
            "map",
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
    assert!(!s.path("duplicate.json").exists());
    s.invoke(
        &["map", "to-geo", "map.json", "--x", "1", "--y", "2"],
        b"",
        2,
    );
}

#[test]
fn synthetic_osm_to_geo_and_back() {
    let s = Sandbox::new();
    let xml = br#"<osm><node id="1" lat="0" lon="0"/><node id="2" lat="0.001" lon="0"/>
        <way id="30"><nd ref="1"/><nd ref="2"/><tag k="highway" v="primary"/></way></osm>"#;
    let receipt = s.invoke(
        &[
            "map",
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
    let info = s.ok(&["map", "inspect", "road.json"]);
    assert_eq!(info["roads"][0]["id"], "osm-30");
    let local = s.ok(&[
        "map",
        "to-local",
        "road.json",
        "--lat",
        "0.001",
        "--lon",
        "0",
    ]);
    let y = local["y_m"].as_f64().unwrap();
    // Facing east, north is on the left (+y).
    assert!((y - 110.574276).abs() < 1e-5);
    let geo = s.ok(&[
        "map",
        "to-geo",
        "road.json",
        "--x",
        "0",
        "--y",
        &y.to_string(),
    ]);
    assert!((geo["lat_deg"].as_f64().unwrap() - 0.001).abs() < 1e-10);
    let aligned = s.ok(&["map", "align", "road.json", "--road", "osm-30", "--reverse"]);
    assert!(aligned["roads"][0]["centerline"][0][0].as_f64().unwrap() > 110.);
    assert_eq!(aligned["osm"], info["summary"]["osm"]);
    s.invoke(
        &[
            "map",
            "align",
            "road.json",
            "--road",
            "osm-30",
            "--point",
            "0",
        ],
        b"",
        2,
    );
    s.invoke(&["map", "import", "road.json", "--lat", "0"], b"", 2);
    s.invoke(
        &["map", "import", "road.json", "--heading-deg", "0"],
        b"",
        2,
    );
}

#[test]
fn invalid_map_and_oversize_input_never_write() {
    let s = Sandbox::new();
    for invalid in [
        b"".as_slice(),
        br#"{"roads":[],"obstacles":[],"typo":true}"#,
    ] {
        s.invoke(&["map", "inspect", "-"], invalid, 2);
    }
    fs::File::create(s.path("large.osm"))
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    let rejected = s.invoke(
        &["map", "import", "large.osm", "--out", "invalid.json"],
        b"",
        2,
    );
    assert_eq!(rejected["error"]["code"], "INPUT_TOO_LARGE");
    assert!(!s.path("invalid.json").exists());
}

#[test]
fn overpass_auto_origin_keeps_source_and_skips_incomplete_ways() {
    let s = Sandbox::new();
    let json=br#"{"elements":[{"type":"way","id":1,"nodes":[5,6],"tags":{"highway":"secondary"}},
    {"type":"way","id":2,"geometry":[{"lat":0,"lon":0},{"lat":0,"lon":0.001}],"tags":{"highway":"service"}}]}"#;
    let map = s.invoke(&["map", "import", "-", "--out", "-"], json, 0);
    assert_eq!(map["origin"]["heading_deg"], 90.);
    let body = s.invoke(&["map", "inspect", "-"], map.to_string(), 0);
    assert_eq!(body["summary"]["osm"]["skipped_incomplete"], 1);
    assert!(
        body["summary"]["osm"]["attribution"]
            .as_str()
            .unwrap()
            .contains("OpenStreetMap")
    );
}
