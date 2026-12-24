use super::{
    MAX_NAME, MAX_POINTS, MAX_ROADS, Map, OSM_ATTRIBUTION, Origin, OsmMetadata, Road,
    coordinates::valid_geo, too_dense,
};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use serde::{Deserialize, de::IgnoredAny};
use std::collections::{HashMap, HashSet};

pub const MAX_OSM_BYTES: usize = 64 * 1024 * 1024;
const LIMIT: &str = "OSM input too large. Export a smaller area.";
const INCOMPLETE: &str = "Incomplete OSM export (server remark or error). Export a smaller area.";

/// Every node by its id. A deleted node has no place.
type Nodes = HashMap<i64, Option<[f64; 2]>>;

#[derive(Default)]
struct Dataset {
    nodes: Nodes,
    ways: Vec<Element>,
    way_ids: HashSet<i64>,
    non_road: usize,
}

#[derive(Deserialize, Default)]
struct Element {
    #[serde(rename = "type")]
    kind: String,
    id: i64,
    lat: Option<f64>,
    lon: Option<f64>,
    version: Option<IgnoredAny>,
    visible: Option<IgnoredAny>,
    #[serde(default)]
    nodes: Vec<i64>,
    geometry: Option<Vec<Option<Geo>>>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Geo {
    lat: f64,
    lon: f64,
}

impl Element {
    fn tag(&self, k: &str) -> &str {
        self.tags.get(k).map_or("", |s| s.trim())
    }
    fn is_road(&self) -> bool {
        matches!(
            self.tag("highway"),
            "motorway"
                | "motorway_link"
                | "trunk"
                | "trunk_link"
                | "primary"
                | "primary_link"
                | "secondary"
                | "secondary_link"
                | "tertiary"
                | "tertiary_link"
                | "unclassified"
                | "residential"
                | "living_street"
                | "service"
                | "road"
                | "track"
        ) && self.tag("area") != "yes"
            && ["motorcar", "motor_vehicle", "vehicle", "access"]
                .iter()
                .map(|k| self.tag(k))
                .find(|s| !s.is_empty())
                != Some("no")
    }
    fn points(&self, nodes: &Nodes) -> Option<Vec<[f64; 2]>> {
        if let Some(geometry) = &self.geometry {
            if !self.nodes.is_empty() && geometry.len() != self.nodes.len() {
                return None;
            }
            geometry
                .iter()
                .map(|p| p.as_ref().map(|g| [g.lat, g.lon]))
                .collect()
        } else {
            self.nodes.iter().map(|id| *nodes.get(id)?).collect()
        }
    }
}

/// A name as `Map::validate` accepts it.
fn printable(name: &str) -> String {
    let name = name.replace(char::is_control, " ");
    name.trim().chars().take(MAX_NAME).collect()
}

fn repeated(element: &str, id: i64) -> String {
    format!(
        "OSM {element} {id} occurs more than once, as in a file with history. Export each element once."
    )
}

impl Dataset {
    /// `version`: the entry says which state of the node it is. A deleted node
    /// has that and no place. An entry with neither, as Overpass writes for
    /// `out ids`, only names a node that can follow in full.
    fn node(&mut self, id: i64, place: Option<[f64; 2]>, version: bool) -> Result<(), String> {
        if place.is_none() && !version {
            return Ok(());
        }
        if self.nodes.len() >= 1_000_000 {
            return Err(LIMIT.into());
        }
        if place.is_some_and(|p| !valid_geo(p)) {
            return Err(format!("Invalid coordinates of OSM node {id}"));
        }
        if self.nodes.insert(id, place).is_some() {
            return Err(repeated("node", id));
        }
        Ok(())
    }

    fn way(&mut self, w: Element) -> Result<(), String> {
        let version = w.version.is_some() || w.visible.is_some();
        if w.nodes.is_empty() && w.geometry.is_none() && w.tags.is_empty() && !version {
            // As for a node, this only names a way that can follow in full.
            return Ok(());
        }
        if self.way_ids.len() >= 250_000 {
            return Err(LIMIT.into());
        }
        if !self.way_ids.insert(w.id) {
            return Err(repeated("way", w.id));
        }
        if w.is_road() {
            self.ways.push(w)
        } else {
            self.non_road += 1
        }
        Ok(())
    }

    fn build(self, mut origin: Option<Origin>) -> Result<Map, String> {
        let mut meta = OsmMetadata {
            attribution: OSM_ATTRIBUTION.into(),
            ways_seen: self.way_ids.len(),
            skipped_non_road: self.non_road,
            skipped_incomplete: 0,
            skipped_degenerate: 0,
            inferred_width: 0,
            inferred_lanes: 0,
        };
        let mut roads = Vec::new();
        let mut count = 0;
        for w in self.ways {
            let Some(mut points) = w.points(&self.nodes) else {
                meta.skipped_incomplete += 1;
                continue;
            };
            if !points.iter().copied().all(valid_geo) {
                return Err(format!("Invalid coordinates in way {}", w.id));
            }
            points.dedup();
            if points.len() < 2 {
                meta.skipped_degenerate += 1;
                continue;
            }
            let reverse = matches!(w.tag("oneway"), "-1" | "reverse");
            if reverse {
                points.reverse()
            }
            let one_way = reverse
                || matches!(w.tag("oneway"), "yes" | "true" | "1")
                || (w.tag("oneway").is_empty()
                    && (w.tag("junction") == "roundabout" || w.tag("highway") == "motorway"));
            let base = if let Some(base) = origin {
                base
            } else {
                let [lat_deg, lon_deg] = points[0];
                let mut base = Origin {
                    lat_deg,
                    lon_deg,
                    heading_deg: 0.,
                };
                let [north, left] = base.to_local(points[1])?;
                base.heading_deg = (-left).atan2(north).to_degrees();
                base
            };
            let centerline = points
                .iter()
                .map(|&p| base.to_local(p))
                .collect::<Result<Vec<_>, _>>()?;
            if too_dense(&centerline) {
                meta.skipped_degenerate += 1;
                continue;
            }
            origin = Some(base);
            count += centerline.len();
            if roads.len() >= MAX_ROADS || count > MAX_POINTS {
                return Err(LIMIT.into());
            }
            let lanes = w
                .tag("lanes")
                .parse::<u8>()
                .ok()
                .filter(|l| (1..=16).contains(l))
                .unwrap_or_else(|| {
                    meta.inferred_lanes += 1;
                    if one_way || matches!(w.tag("highway"), "service" | "track") {
                        1
                    } else {
                        2
                    }
                });
            let width = w.tag("width");
            let width_m = width
                .strip_suffix('m')
                .unwrap_or(width)
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| (1.0..=100.).contains(v))
                .unwrap_or_else(|| {
                    meta.inferred_width += 1;
                    3.5 * f64::from(lanes)
                });
            roads.push(Road {
                id: format!("osm-{}", w.id),
                name: printable(w.tag("name")),
                centerline,
                width_m,
                lanes,
                one_way,
            });
        }
        if roads.is_empty() {
            return Err(format!(
                "No usable roads. {} non-road, {} incomplete, {} degenerate ways. Include highway ways and their nodes or Overpass out geom.",
                meta.skipped_non_road, meta.skipped_incomplete, meta.skipped_degenerate
            ));
        }
        let map = Map {
            roads,
            origin,
            osm: Some(meta),
            ..Map::default()
        };
        map.validate()?;
        Ok(map)
    }
}

#[derive(Deserialize)]
struct Export {
    #[serde(deserialize_with = "read_elements")]
    elements: Dataset,
    remark: Option<String>,
}

// Stream the array to avoid retaining unrelated features and tags.
fn read_elements<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Dataset, D::Error> {
    struct Elements;
    impl<'de> serde::de::Visitor<'de> for Elements {
        type Value = Dataset;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("OSM elements array")
        }
        fn visit_seq<S: serde::de::SeqAccess<'de>>(self, mut seq: S) -> Result<Dataset, S::Error> {
            use serde::de::Error;
            let mut data = Dataset::default();
            while let Some(e) = seq.next_element::<Element>()? {
                match e.kind.as_str() {
                    "way" => data.way(e).map_err(S::Error::custom)?,
                    "node" => {
                        let place = e.lat.zip(e.lon).map(Into::into);
                        let version = e.version.is_some() || e.visible.is_some();
                        data.node(e.id, place, version).map_err(S::Error::custom)?
                    }
                    _ => (),
                }
            }
            Ok(data)
        }
    }
    d.deserialize_seq(Elements)
}

fn attr(e: &BytesStart, key: &[u8]) -> Result<String, String> {
    let a = e
        .try_get_attribute(key)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Missing OSM attribute {}", String::from_utf8_lossy(key)))?;
    a.normalized_value(Default::default())
        .map(|s| s.into_owned())
        .map_err(|e| e.to_string())
}

fn number<T: std::str::FromStr>(e: &BytesStart, key: &[u8]) -> Result<T, String> {
    attr(e, key)?
        .parse()
        .map_err(|_| format!("Invalid OSM {}", String::from_utf8_lossy(key)))
}

fn has(e: &BytesStart, key: &[u8]) -> Result<bool, String> {
    let found = e.try_get_attribute(key).map_err(|e| e.to_string())?;
    Ok(found.is_some())
}

/// `None` without the attribute. A value that is no number is an error.
fn optional(e: &BytesStart, key: &[u8]) -> Result<Option<f64>, String> {
    has(e, key)?.then(|| number(e, key)).transpose()
}

fn xml(s: &str) -> Result<Dataset, String> {
    let mut r = Reader::from_str(s);
    r.config_mut().expand_empty_elements = true;
    let mut data = Dataset::default();
    let mut depth = 0usize;
    let mut root = false;
    let mut way: Option<Element> = None;
    loop {
        match r.read_event().map_err(|e| format!("OSM XML: {e}"))? {
            Event::Start(e) => {
                depth += 1;
                if depth > 32 || e.len() > 65_536 {
                    return Err(LIMIT.into());
                }
                match (depth, e.name().as_ref()) {
                    (1, b"osm") if !root => root = true,
                    (1, _) => return Err("Expected one <osm> document".into()),
                    (2, b"remark" | b"error") => return Err(INCOMPLETE.into()),
                    (2, b"node") => {
                        let id = number(&e, b"id")?;
                        let (lat, lon) = (optional(&e, b"lat")?, optional(&e, b"lon")?);
                        let version = has(&e, b"version")? || has(&e, b"visible")?;
                        data.node(id, lat.zip(lon).map(Into::into), version)?
                    }
                    (2, b"way") => {
                        way = Some(Element {
                            id: number(&e, b"id")?,
                            version: has(&e, b"version")?.then_some(IgnoredAny),
                            visible: has(&e, b"visible")?.then_some(IgnoredAny),
                            ..Element::default()
                        })
                    }
                    (3, b"nd") => {
                        if let Some(w) = &mut way {
                            w.nodes.push(number(&e, b"ref")?);
                            if let Some(lat) = optional(&e, b"lat")? {
                                w.geometry.get_or_insert_default().push(Some(Geo {
                                    lat,
                                    lon: number(&e, b"lon")?,
                                }))
                            }
                        }
                    }
                    (3, b"tag") => {
                        if let Some(w) = &mut way {
                            w.tags.insert(attr(&e, b"k")?, attr(&e, b"v")?);
                        }
                    }
                    _ => (),
                }
            }
            Event::End(_) => {
                if depth == 2
                    && let Some(w) = way.take()
                {
                    data.way(w)?
                }
                depth = depth.checked_sub(1).ok_or("Unexpected XML end tag")?;
            }
            Event::DocType(_) => return Err("OSM XML DTD not supported".into()),
            Event::Text(t) if depth == 0 && !t.iter().all(u8::is_ascii_whitespace) => {
                return Err("Unexpected text outside OSM".into());
            }
            Event::Eof if depth == 0 && root => return Ok(data),
            Event::Eof => return Err("Incomplete OSM XML".into()),
            _ => (),
        }
    }
}

/// Import a local UTF-8 OSM XML or Overpass JSON extract in source order.
pub fn import_osm(bytes: &[u8], origin: Option<Origin>) -> Result<Map, String> {
    if bytes.len() > MAX_OSM_BYTES {
        return Err(LIMIT.into());
    }
    if let Some(o) = origin {
        o.validate()?
    }
    let s = std::str::from_utf8(bytes)
        .map_err(|_| "Expected UTF-8 OSM XML or Overpass JSON")?
        .trim_start_matches('\u{feff}')
        .trim_start();
    let data = if s.starts_with('{') {
        let export =
            serde_json::from_str::<Export>(s).map_err(|e| format!("Overpass JSON: {e}"))?;
        if export.remark.is_some() {
            return Err(INCOMPLETE.into());
        }
        export.elements
    } else if s.starts_with('<') {
        xml(s)?
    } else {
        return Err("Expected OSM XML or Overpass JSON".into());
    };
    data.build(origin)
}
