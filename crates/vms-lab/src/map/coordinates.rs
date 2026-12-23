use super::{Map, Route, valid_point};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub heading_deg: f64,
}

const A: f64 = 6_378_137.;
const F: f64 = 1. / 298.257_223_563;
const E2: f64 = F * (2. - F);

pub(super) fn valid_geo([lat, lon]: [f64; 2]) -> bool {
    lat.abs() <= 90. && lon.abs() <= 180.
}

type V = [f64; 3];
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: V, b: V, k: f64) -> V {
    std::array::from_fn(|i| a[i] + k * b[i])
}

// Earth-centred Cartesian coordinates, zero ellipsoid height.
fn ecef([lat, lon]: [f64; 2]) -> V {
    let (s, c) = lat.to_radians().sin_cos();
    let (u, v) = lon.to_radians().sin_cos();
    let n = A / (1. - E2 * s * s).sqrt();
    [n * c * v, n * c * u, n * (1. - E2) * s]
}

impl Origin {
    pub fn validate(self) -> Result<(), String> {
        if !valid_geo([self.lat_deg, self.lon_deg]) || !(-360.0..=360.).contains(&self.heading_deg)
        {
            return Err("Expected latitude ±90°, longitude ±180°, heading ±360°".into());
        }
        Ok(())
    }

    // Unit vectors for local forward, left and surface normal.
    fn axes(self) -> [V; 3] {
        let (s, c) = self.lat_deg.to_radians().sin_cos();
        let (u, v) = self.lon_deg.to_radians().sin_cos();
        let (sh, ch) = self.heading_deg.to_radians().sin_cos();
        let east = [-u, v, 0.];
        let north = [-s * v, -s * u, c];
        [
            add(north.map(|x| ch * x), east, sh),
            add(north.map(|x| sh * x), east, -ch),
            [c * v, c * u, s],
        ]
    }

    pub fn to_local(self, geo: [f64; 2]) -> Result<[f64; 2], String> {
        self.validate()?;
        if !valid_geo(geo) {
            return Err("Invalid WGS84 latitude or longitude".into());
        }
        let [x, y, up] = self.axes();
        let d = add(ecef(geo), ecef([self.lat_deg, self.lon_deg]), -1.);
        let local = [dot(x, d), dot(y, d)];
        // The opposite hemisphere can project to a small x/y as well.
        if dot(up, d) < -1000. || !valid_point(local) {
            return Err("Outside ±20 km map. Choose a closer origin or smaller OSM area.".into());
        }
        Ok(local)
    }

    pub fn to_geo(self, local: [f64; 2]) -> Result<[f64; 2], String> {
        self.validate()?;
        if !valid_point(local) {
            return Err("Outside ±20 km map".into());
        }
        if local == [0., 0.] {
            return Ok([self.lat_deg, self.lon_deg]);
        }
        let [x, y, up] = self.axes();
        let p = add(
            add(ecef([self.lat_deg, self.lon_deg]), x, local[0]),
            y,
            local[1],
        );
        // Intersect p + h*up with the ellipsoid, using the nearer root.
        let metric = |a: V, b: V| dot(a, b) + a[2] * b[2] * E2 / (1. - E2);
        let b = metric(p, up);
        let c = metric(p, p) - A * A;
        let h = -c / (b + (b * b - metric(up, up) * c).sqrt());
        let [px, py, pz] = add(p, up, h);
        Ok([
            pz.atan2((1. - E2) * px.hypot(py)).to_degrees(),
            py.atan2(px).to_degrees(),
        ])
    }
}

impl Map {
    /// First assignment georeferences the existing frame. Subsequent changes
    /// preserve lat/lon and project obstacle heading into the new tangent plane.
    pub fn reanchor(&mut self, origin: Origin) -> Result<(), String> {
        self.validate()?;
        origin.validate()?;
        let Some(old) = self.origin else {
            self.origin = Some(origin);
            return Ok(());
        };
        if origin == old {
            return Ok(());
        }
        let mut next = self.clone();
        next.origin = Some(origin);
        for p in next.roads.iter_mut().flat_map(|r| &mut r.centerline) {
            *p = origin.to_local(old.to_geo(*p)?)?;
        }
        let [x, y, up] = old.axes();
        let [nx, ny, _] = origin.axes();
        for o in &mut next.obstacles {
            let [lat_deg, lon_deg] = old.to_geo(o.position_m)?;
            o.position_m = origin.to_local([lat_deg, lon_deg])?;
            let normal = Origin {
                lat_deg,
                lon_deg,
                ..old
            }
            .axes()[2];
            let (s, c) = o.yaw_deg.to_radians().sin_cos();
            let d = add(x.map(|v| v * c), y, s);
            let tangent = add(d, up, -dot(d, normal) / dot(up, normal));
            o.yaw_deg = dot(tangent, ny).atan2(dot(tangent, nx)).to_degrees();
        }
        next.validate()?;
        *self = next;
        Ok(())
    }

    /// Puts the origin at the start of the route, with +x in its direction.
    pub fn align_route(&mut self, route: &Route) -> Result<(), String> {
        let mut roads = self.roads.iter();
        let road = roads
            .position(|road| road.id == route.road_id)
            .ok_or("unknown road id")?;
        let start = if route.reverse {
            self.roads[road].centerline.len().saturating_sub(1)
        } else {
            0
        };
        self.align_road(road, start, route.reverse)
    }

    /// Puts the origin at a point of the road, with +x along the road.
    pub fn align_road(
        &mut self,
        road_index: usize,
        point_index: usize,
        reverse: bool,
    ) -> Result<(), String> {
        self.validate()?;
        let line = &self.roads.get(road_index).ok_or("Missing road")?.centerline;
        let p = *line.get(point_index).ok_or("Missing point")?;
        let i = if reverse {
            point_index.saturating_sub(1)
        } else {
            point_index.min(line.len() - 2)
        };
        let (a, b) = if reverse {
            (line[i + 1], line[i])
        } else {
            (line[i], line[i + 1])
        };
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        if let Some(old) = self.origin {
            let [lat_deg, lon_deg] = old.to_geo(p)?;
            let mut origin = Origin {
                lat_deg,
                lon_deg,
                heading_deg: 0.,
            };
            let [north, left] = origin.to_local(old.to_geo(b)?)?;
            let [n0, l0] = origin.to_local(old.to_geo(a)?)?;
            origin.heading_deg = (l0 - left).atan2(north - n0).to_degrees();
            return self.reanchor(origin);
        }
        let angle = dy.atan2(dx);
        let (s, c) = angle.sin_cos();
        let transform = |[x, y]: [f64; 2]| {
            [
                c * (x - p[0]) + s * (y - p[1]),
                -s * (x - p[0]) + c * (y - p[1]),
            ]
        };
        let mut next = self.clone();
        for point in next.roads.iter_mut().flat_map(|r| &mut r.centerline) {
            *point = transform(*point);
        }
        for o in &mut next.obstacles {
            o.position_m = transform(o.position_m);
            o.yaw_deg = (o.yaw_deg - angle.to_degrees() + 180.).rem_euclid(360.) - 180.;
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
}
