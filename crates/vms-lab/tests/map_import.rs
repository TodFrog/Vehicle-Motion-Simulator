use vms_lab::map::*;

fn origin() -> Origin {
    Origin {
        lat_deg: 0.,
        lon_deg: 0.,
        heading_deg: 90.,
    }
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-7, "{a} != {b}");
}

#[test]
fn zero_is_a_real_coordinate_and_positive_y_is_left() {
    let o = origin();
    assert_eq!(o.to_local([0., 0.]).unwrap(), [0., 0.]);
    let [x, y] = o.to_local([0., 0.001]).unwrap();
    near(x, 111.3194907876);
    near(y, 0.);
    let [x, y] = o.to_local([0.001, 0.]).unwrap();
    near(x, 0.);
    near(y, 110.574275816);
    assert!(o.to_local([0., 180.]).is_err());
    assert!(o.to_local([0., 1.]).is_err());
    assert!(o.to_geo([0., f64::NAN]).is_err());
}

#[test]
fn ellipsoid_roundtrip_crosses_antimeridian() {
    for (lat_deg, lon_deg) in [(37.5, 127.), (0., 179.99), (-70., -179.99), (89.99, 90.)] {
        for heading_deg in [0., 90., -120.] {
            let o = Origin {
                lat_deg,
                lon_deg,
                heading_deg,
            };
            let [x, y] = o.to_local(o.to_geo([15_000., -19_000.]).unwrap()).unwrap();
            near(x, 15_000.);
            near(y, -19_000.);
        }
    }
}

const XML: &str = r#"<?xml version="1.0"?>
<osm version="0.6">
  <way id="44"><nd ref="1"/><nd ref="2"/><tag k="highway" v="footway"/></way>
  <way id="45"><nd ref="1"/><nd ref="4"/><nd ref="2"/><tag k="highway" v="residential"/></way>
  <way id="46"><nd ref="1"/><nd ref="1"/><tag k="highway" v="residential"/></way>
  <way id="47"><nd ref="1"/><nd ref="2"/><tag k="highway" v="primary"/>
    <tag k="name" v="길 &amp; 도로"/><tag k="oneway" v="-1"/>
    <tag k="width" v="7.5 m"/><tag k="lanes" v="2"/>
  </way>
  <node id="1" lat="0" lon="0.001"/>
  <node id="2" lat="0" lon="0"/>
</osm>"#;

#[test]
fn xml_preserves_tags_reverses_and_counts_missing_ways() {
    let map = import_osm(XML.as_bytes(), None).unwrap();
    assert_eq!(map.origin, Some(origin()));
    assert_eq!(map.roads.len(), 1);
    let r = &map.roads[0];
    assert_eq!(r.id, "osm-47");
    assert_eq!(r.name, "길 & 도로");
    assert_eq!(r.width_m, 7.5);
    assert_eq!(r.lanes, 2);
    assert!(r.one_way);
    assert_eq!(r.centerline[0], [0., 0.]);
    near(r.centerline[1][0], 111.3194907876);
    let m = map.osm.as_ref().unwrap();
    assert_eq!(
        (
            m.ways_seen,
            m.skipped_non_road,
            m.skipped_incomplete,
            m.skipped_degenerate,
            m.inferred_width,
            m.inferred_lanes
        ),
        (4, 1, 1, 1, 0, 0)
    );
    assert_eq!(m.attribution, OSM_ATTRIBUTION);
    let restored: Map = serde_json::from_slice(&serde_json::to_vec(&map).unwrap()).unwrap();
    assert_eq!(map, restored);
    restored.validate().unwrap();
}

#[test]
fn overpass_geom_and_references_match_and_null_is_no_shortcut() {
    let json=br#"{"elements":[
      {"type":"way","id":3,"geometry":[{"lat":0,"lon":0},null,{"lat":0,"lon":0.001}],"tags":{"highway":"residential"}},
      {"type":"way","id":4,"geometry":[{"lat":0,"lon":0},{"lat":0,"lon":0.001}],"tags":{"highway":"residential"}},
      {"type":"way","id":5,"nodes":[1,2],"tags":{"highway":"residential"}},
      {"type":"node","id":1,"lat":0,"lon":0},{"type":"node","id":2,"lat":0,"lon":0.001} 
    ]}"#;
    let map = import_osm(
        json,
        Some(Origin {
            heading_deg: 0.,
            ..origin()
        }),
    )
    .unwrap();
    assert_eq!(map.roads.len(), 2);
    assert_eq!(map.roads[0].centerline, map.roads[1].centerline);
    near(map.roads[0].centerline[1][1], -111.3194907876);
    let m = map.osm.unwrap();
    assert_eq!(
        (m.skipped_incomplete, m.inferred_lanes, m.inferred_width),
        (1, 2, 2)
    );
}

#[test]
fn alignment_moves_everything_and_failed_change_is_atomic() {
    let mut map = import_osm(XML.as_bytes(), None).unwrap();
    map.obstacles
        .push(Obstacle::new("o".into(), ObstacleKind::Box, [25., 1.]));
    let p = origin().to_geo([25., 1.]).unwrap();
    map.align_road(0, 1, true).unwrap();
    let new = map.origin.unwrap();
    near(new.heading_deg, -90.);
    near(map.roads[0].centerline[1][0], 0.);
    near(map.obstacles[0].yaw_deg.abs(), 180.);
    near(map.obstacles[0].position_m[1], -1.);
    near(new.to_geo(map.obstacles[0].position_m).unwrap()[1], p[1]);
    let saved = map.clone();
    assert!(
        map.reanchor(Origin {
            lat_deg: 45.,
            ..origin()
        })
        .is_err()
    );
    assert_eq!(map, saved);
    map.reanchor(origin()).unwrap();
    near(map.obstacles[0].position_m[0], 25.);
    near(map.obstacles[0].yaw_deg, 0.);
}

#[test]
fn manual_sample_and_strict_validation() {
    let mut m = Map::sample();
    m.validate().unwrap();
    m.align_road(1, 0, false).unwrap();
    assert_eq!(m.origin, None);
    near(m.obstacles[0].yaw_deg, -90.);
    m.reanchor(origin()).unwrap();
    assert_eq!(m.origin, Some(origin()));
    m.obstacles[0].size_m[0] = f64::INFINITY;
    assert!(m.validate().is_err());
    let mut m = Map::sample();
    m.roads[0].id = m.obstacles[0].id.clone();
    assert!(m.validate().is_err());
    assert!(serde_json::from_str::<Map>(r#"{"roads":[],"obstacles":[],"unknown":0}"#).is_err());
}

#[test]
fn malformed_or_partial_exports_fail() {
    for s in [
        XML.replace("</osm>", ""),
        XML.replace("</osm>", "<remark>timeout</remark></osm>"),
        XML.replace("<osm version", "<!DOCTYPE osm><osm version"),
        XML.replace("lat=\"0\"", "lat=\"NaN\""),
        XML.replace("id=\"2\"", "id=\"1\""),
        XML.replace("ref=\"2\"", "ref=\"200\""),
        r#"{"remark":"timeout","elements":[]}"#.into(),
    ] {
        assert!(import_osm(s.as_bytes(), None).is_err(), "{s}");
    }
}

/// Names come from many editors. One of them must not reject the whole area.
#[test]
fn a_road_name_is_made_printable() {
    let long = "길".repeat(600);
    for (name, expected) in [
        ("A&#10;B", "A B"),
        ("&#9; A&#9;B &#10;", "A B"),
        (long.as_str(), &long[..512 * "길".len()]),
    ] {
        let xml = XML.replace("길 &amp; 도로", name);
        let map = import_osm(xml.as_bytes(), None).unwrap();
        assert_eq!(map.roads[0].name, expected);
        let name = name.replace("&#10;", "\\n").replace("&#9;", "\\t");
        let json = format!(
            r#"{{"elements":[{{"type":"way","id":4,"geometry":[{{"lat":0,"lon":0}},{{"lat":0,"lon":0.001}}],
            "tags":{{"highway":"residential","name":"{name}"}}}}]}}"#
        );
        let map = import_osm(json.as_bytes(), None).unwrap();
        assert_eq!(map.roads[0].name, expected);
    }
}

/// Files with history keep deleted nodes. The JSON reader always skipped them.
#[test]
fn a_node_without_a_place_is_skipped() {
    let with = |node: &str| XML.replace("</osm>", &format!("{node}</osm>"));
    let expected = import_osm(XML.as_bytes(), None).unwrap();
    for node in [
        r#"<node id="4" visible="false"/>"#,
        r#"<node id="4" lat="0"/>"#,
        r#"<node id="4" lon="0"/>"#,
    ] {
        let map = import_osm(with(node).as_bytes(), None).unwrap();
        assert_eq!(map, expected, "{node}");
    }
    for node in [
        r#"<node id="4" lat="x" lon="0"/>"#,
        r#"<node id="4" lat="0" lon=""/>"#,
        r#"<node lat="0" lon="0"/>"#,
        r#"<node visible="false"/>"#,
    ] {
        let error = import_osm(with(node).as_bytes(), None).unwrap_err();
        assert!(error.contains("OSM"), "{node}: {error}");
    }
}

/// A file with history has several versions of an element. Taking one of them
/// could use the old place of a deleted node.
#[test]
fn a_repeated_id_is_refused_with_its_reason() {
    let refused = |text: String, id: &str| {
        let error = import_osm(text.as_bytes(), None).expect_err(&text);
        assert!(error.contains(&format!("OSM {id} ")), "{error}");
        assert!(error.contains("history"), "{error}");
    };
    let first = r#"<node id="1" lat="0" lon="0.001"/>"#;
    let deleted = r#"<node id="1" version="2" visible="false"/>"#;
    let moved = r#"<node id="1" version="2" lat="0" lon="0.002"/>"#;
    for nodes in [
        [first, deleted],
        [deleted, first],
        [first, moved],
        [deleted, deleted],
    ] {
        refused(XML.replace(first, &nodes.concat()), "node 1");
    }
    let way = r#"<way id="47" version="2" visible="false"/></osm>"#;
    refused(XML.replace("</osm>", way), "way 47");

    let way = r#"{"type":"way","id":5,"nodes":[1,2],"tags":{"highway":"residential"}}"#;
    let first = r#"{"type":"node","id":1,"lat":0,"lon":0}"#;
    let other = r#"{"type":"node","id":2,"lat":0,"lon":0.001}"#;
    let deleted = r#"{"type":"node","id":1,"visible":false}"#;
    let json = |elements: &[&str]| format!(r#"{{"elements":[{}]}}"#, elements.join(","));
    import_osm(json(&[way, first, other]).as_bytes(), None).unwrap();
    refused(json(&[way, first, other, deleted]), "node 1");
    refused(json(&[way, deleted, first, other]), "node 1");
    refused(json(&[way, first, other, way]), "way 5");
}

/// Overpass writes such entries for `out ids` or `out tags`. They are no
/// deleted versions, so the full entry of the node counts.
#[test]
fn an_entry_with_only_an_id_may_precede_or_follow_the_full_one() {
    let first = r#"<node id="1" lat="0" lon="0.001"/>"#;
    let named = r#"<node id="1"/>"#;
    let expected = import_osm(XML.as_bytes(), None).unwrap();
    for nodes in [[first, named], [named, first]] {
        let xml = XML.replace(first, &nodes.concat());
        assert_eq!(import_osm(xml.as_bytes(), None).unwrap(), expected);
    }
    let xml = XML.replace("</osm>", r#"<way id="47"/></osm>"#);
    assert_eq!(import_osm(xml.as_bytes(), None).unwrap(), expected);
    let way = r#"{"type":"way","id":5,"nodes":[1,2],"tags":{"highway":"residential"}}"#;
    let first = r#"{"type":"node","id":1,"lat":0,"lon":0}"#;
    let other = r#"{"type":"node","id":2,"lat":0,"lon":0.001}"#;
    let named = r#"{"type":"node","id":1}"#;
    let tagged = r#"{"type":"node","id":1,"tags":{"highway":"crossing"}}"#;
    let json = |elements: &[&str]| format!(r#"{{"elements":[{}]}}"#, elements.join(","));
    let read = |text: String| import_osm(text.as_bytes(), None);
    let expected = read(json(&[way, first, other])).unwrap();
    for elements in [
        [named, way, first, other],
        [way, first, other, named],
        [way, tagged, first, other],
    ] {
        assert_eq!(read(json(&elements)).unwrap(), expected);
    }
    let named_way = r#"{"type":"way","id":5}"#;
    for elements in [
        [named_way, way, first, other],
        [way, first, other, named_way],
    ] {
        assert_eq!(read(json(&elements)).unwrap(), expected);
    }
    // Without the full entry the place is unknown.
    assert!(read(json(&[way, named, other])).is_err());
}
