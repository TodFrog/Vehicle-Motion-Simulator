//! Editable local road geometry. See docs/map-format.md for the coordinate contract.
mod coordinates;
mod osm;

use crate::kinds::kinds;
pub use coordinates::Origin;
pub use osm::{MAX_OSM_BYTES, import_osm};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_ROADS: usize = 4096;

/// Selected road and direction for the optional driving controller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub road_id: String,
    pub reverse: bool,
}
pub const MAX_POINTS: usize = 50_000;
pub const MAX_OBSTACLES: usize = 128;
pub const MAX_COORD_M: f64 = 20_000.;
/// Neighbouring points of a road that are closer give no direction.
pub const MIN_SEGMENT_M: f64 = 0.01;
/// Characters in the name of a road.
const MAX_NAME: usize = 512;
pub const OSM_ATTRIBUTION: &str =
    "© OpenStreetMap contributors (ODbL) https://www.openstreetmap.org/copyright";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub roads: Vec<Road>,
    pub obstacles: Vec<Obstacle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub osm: Option<OsmMetadata>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OsmMetadata {
    pub attribution: String,
    pub ways_seen: usize,
    pub skipped_non_road: usize,
    pub skipped_incomplete: usize,
    pub skipped_degenerate: usize,
    pub inferred_width: usize,
    pub inferred_lanes: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Road {
    pub id: String,
    pub name: String,
    pub centerline: Vec<[f64; 2]>,
    pub width_m: f64,
    pub lanes: u8,
    pub one_way: bool,
}

impl Road {
    pub fn straight(id: String, start: [f64; 2], end: [f64; 2]) -> Self {
        Self {
            id,
            name: String::new(),
            centerline: vec![start, end],
            width_m: 7.,
            lanes: 2,
            one_way: false,
        }
    }

    pub fn length_m(&self) -> f64 {
        segments_m(&self.centerline).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Obstacle {
    pub id: String,
    pub kind: ObstacleKind,
    pub position_m: [f64; 2],
    pub yaw_deg: f64,
    pub size_m: [f64; 3],
}

kinds! {
    /// The usual length, width and height of each kind.
    ObstacleKind: [f64; 3] {
        Box = "box", "상자" => [1., 1., 1.],
        Cone = "cone", "안전 콘" => [0.4, 0.4, 0.75],
        Barrier = "barrier", "방호벽" => [0.5, 3., 1.],
        Car = "car", "정차 차량" => [4.6, 1.85, 1.5],
        Pedestrian = "pedestrian", "보행자" => [0.45, 0.55, 1.7],
    }
}

impl ObstacleKind {
    pub const fn size_m(self) -> [f64; 3] {
        *self.row()
    }
}

impl Obstacle {
    pub fn new(id: String, kind: ObstacleKind, position_m: [f64; 2]) -> Self {
        Self {
            id,
            kind,
            position_m,
            yaw_deg: 0.,
            size_m: kind.size_m(),
        }
    }
}

/// The distances between neighbouring points.
fn segments_m(line: &[[f64; 2]]) -> impl Iterator<Item = f64> {
    line.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
}

fn too_dense(line: &[[f64; 2]]) -> bool {
    segments_m(line).any(|length| length < MIN_SEGMENT_M)
}

fn valid_point(p: [f64; 2]) -> bool {
    p.iter().all(|v| v.abs() <= MAX_COORD_M)
}

fn check_id<'a>(ids: &mut HashSet<&'a str>, id: &'a str) -> Result<(), String> {
    if id.trim().is_empty() || id.chars().count() > 64 || id.chars().any(char::is_control) {
        return Err("Map ID needs 1 to 64 printable characters".into());
    }
    if !ids.insert(id) {
        return Err(format!("Duplicate map ID: {id}"));
    }
    Ok(())
}

impl Map {
    pub fn sample() -> Self {
        let mut main = Road::straight("main".into(), [-30., 0.], [80., 0.]);
        main.name = "직선과 좌회전".into();
        for i in 1..=18 {
            let a = (i as f64 * 5.).to_radians();
            main.centerline
                .push([80. + 35. * a.sin(), 35. * (1. - a.cos())]);
        }
        main.centerline.push([115., 100.]);
        let mut cross = Road::straight("cross".into(), [40., -55.], [40., 55.]);
        cross.name = "교차로".into();
        Self {
            roads: vec![main, cross],
            obstacles: vec![
                Obstacle::new("cone-1".into(), ObstacleKind::Cone, [22., -2.8]),
                Obstacle::new("barrier-1".into(), ObstacleKind::Barrier, [65., 0.]),
            ],
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.roads.len() > MAX_ROADS
            || self.obstacles.len() > MAX_OBSTACLES
            || self.roads.iter().map(|r| r.centerline.len()).sum::<usize>() > MAX_POINTS
        {
            return Err(format!(
                "Map limit: {MAX_ROADS} roads, {MAX_POINTS} points, {MAX_OBSTACLES} obstacles. Use a smaller area."
            ));
        }
        if let Some(origin) = self.origin {
            origin.validate()?
        }
        if let Some(meta) = &self.osm {
            if self.origin.is_none() || meta.attribution != OSM_ATTRIBUTION {
                return Err("OSM map requires an origin and attribution".into());
            }
            let imported = meta
                .ways_seen
                .checked_sub(meta.skipped_non_road)
                .and_then(|n| n.checked_sub(meta.skipped_incomplete))
                .and_then(|n| n.checked_sub(meta.skipped_degenerate))
                .ok_or("Invalid OSM skip counts")?;
            if !(1..=MAX_ROADS).contains(&imported)
                || meta.inferred_width > imported
                || meta.inferred_lanes > imported
            {
                return Err("Invalid OSM import counts".into());
            }
        }
        let mut ids = HashSet::new();
        for r in &self.roads {
            check_id(&mut ids, &r.id)?;
            if r.name.chars().count() > MAX_NAME || r.name.chars().any(char::is_control) {
                return Err(format!(
                    "Road {} needs a printable name (max {MAX_NAME} characters)",
                    r.id
                ));
            }
            if !(1..=16).contains(&r.lanes) || !(1.0..=100.).contains(&r.width_m) {
                return Err(format!(
                    "Road {} requires 1–16 lanes and width 1–100 m",
                    r.id
                ));
            }
            if r.centerline.len() < 2
                || !r.centerline.iter().copied().all(valid_point)
                || too_dense(&r.centerline)
            {
                return Err(format!(
                    "Road {} needs at least two points within ±{MAX_COORD_M} m, adjacent points ≥{MIN_SEGMENT_M} m apart",
                    r.id
                ));
            }
        }
        for o in &self.obstacles {
            check_id(&mut ids, &o.id)?;
            if !valid_point(o.position_m)
                || !(-360.0..=360.).contains(&o.yaw_deg)
                || !o.size_m.iter().all(|v| (0.05..=100.).contains(v))
            {
                return Err(format!(
                    "Obstacle {} requires coordinates within ±{MAX_COORD_M} m, yaw ±360°, dimensions 0.05–100 m",
                    o.id
                ));
            }
        }
        Ok(())
    }
}
