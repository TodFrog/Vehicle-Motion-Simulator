//! An optional forward-only steering experiment. No vehicle state is prescribed.
use crate::experiment::Lab;
use crate::map::Road;
use serde::Serialize;
use vms_vehicle::{Params, State, idx};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Tracking {
    /// Centre of gravity projected on the selected, directed polyline.
    pub station_m: f64,
    pub offset_m: f64,
    pub outside: bool,
    pub past_end: bool,
    /// Last sampled, limited front road-wheel command, before transport delay.
    pub steering_rad: f64,
}

struct Segment {
    start: [f64; 2],
    unit: [f64; 2],
    length: f64,
    station: f64,
}
impl Segment {
    fn local(&self, [x, y]: [f64; 2]) -> (f64, f64) {
        let [dx, dy] = [x - self.start[0], y - self.start[1]];
        let [ex, ey] = self.unit;
        (dx * ex + dy * ey, dy * ex - dx * ey)
    }
}

pub(crate) struct Follower {
    path: Vec<Segment>,
    current: usize,
    half_width: f64,
    ended: bool,
    steering_rad: f64,
    last_us: u64,
    pub(crate) envelope_limited: bool,
    pub(crate) behind: bool,
    pub(crate) off_end: bool,
}

impl Follower {
    pub fn road(lab: &Lab) -> Result<&Road, String> {
        let route = lab.follow_route.as_ref().ok_or("follow_route is missing")?;
        let road = lab
            .map
            .as_ref()
            .and_then(|m| m.roads.iter().find(|r| r.id == route.road_id))
            .ok_or("follow_route/road_id is absent from map/roads")?;
        if route.reverse && road.one_way {
            return Err("follow_route/reverse cannot reverse a one-way road".into());
        }
        // Map validation before entering here guarantees distinct points.
        let points = &road.centerline;
        let [a, b] = if route.reverse {
            [points[points.len() - 1], points[points.len() - 2]]
        } else {
            [points[0], points[1]]
        };
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        let along = -(a[0] * dx + a[1] * dy) / length;
        let offset = (a[0] * dy - a[1] * dx) / length;
        if along < -0.01
            || along > length + 0.01
            || offset.abs() > 0.5 * road.width_m
            || dx < 0.5 * length
        {
            return Err("follow_route requires the initial pose on the first segment, facing along it. Align the road start first.".into());
        }
        Ok(road)
    }

    pub fn new(lab: &Lab) -> Result<Option<Self>, String> {
        let Some(route) = lab.follow_route.as_ref() else {
            return Ok(None);
        };
        let road = Self::road(lab)?;
        let mut station = 0.;
        let mut path = Vec::with_capacity(road.centerline.len() - 1);
        let mut add = |start: [f64; 2], end: [f64; 2]| {
            let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
            let length = dx.hypot(dy);
            path.push(Segment {
                start,
                unit: [dx / length, dy / length],
                length,
                station,
            });
            station += length;
        };
        if route.reverse {
            for w in road.centerline.windows(2).rev() {
                add(w[1], w[0]);
            }
        } else {
            for w in road.centerline.windows(2) {
                add(w[0], w[1]);
            }
        }
        Ok(Some(Self {
            path,
            current: 0,
            half_width: road.width_m * 0.5,
            ended: false,
            steering_rad: 0.,
            last_us: 0,
            envelope_limited: false,
            behind: false,
            off_end: false,
        }))
    }

    pub fn observe(&mut self, p: &Params, state: &State, time_us: u64, due: bool) -> Tracking {
        let point = [state[idx::X], state[idx::Y]];
        let (sin, cos) = state[idx::YAW].sin_cos();
        // Walk along the selected road, never jump to a later crossing.
        while self.current + 1 < self.path.len() {
            let seg = &self.path[self.current];
            let (along, _) = seg.local(point);
            let next = &self.path[self.current + 1];
            let (next_along, _) = next.local(point);
            // Do not match a nearby returning leg of a hairpin while travelling
            // the other way. For an ordinary bend, switch at the angle bisector.
            let forward = cos * next.unit[0] + sin * next.unit[1];
            let turns_back = seg.unit[0] * next.unit[0] + seg.unit[1] * next.unit[1] < 0.;
            if forward < 0.
                || state[idx::VX] < 0.
                || (along < seg.length
                    && (turns_back || next_along.min(next.length) < seg.length - along))
            {
                break;
            }
            self.current += 1;
        }
        let seg = &self.path[self.current];
        let (along, cross) = seg.local(point);
        let projected = along.clamp(0., seg.length);
        let station_m = seg.station + projected;
        if !self.ended && self.current + 1 == self.path.len() && along >= seg.length {
            self.ended = true;
            self.off_end = cross.abs() > self.half_width;
        }
        // While waiting to turn, distance to the finite segment includes overshoot.
        let offset_m = if self.ended {
            cross
        } else {
            cross.hypot(along - projected).copysign(cross)
        };
        if due {
            let dt = (time_us - self.last_us) as f64 * 1e-6;
            self.last_us = time_us;
            let target = if self.ended || state[idx::VX] < 0. {
                0.
            } else {
                self.target(p, state[idx::VX], station_m, point, sin, cos)
            };
            // Bound command increments at issue time, not each physical step.
            // Long sample periods do not allow a full-lock step.
            let step = (60_f64.to_radians() * dt).min(3_f64.to_radians());
            self.steering_rad = target.clamp(self.steering_rad - step, self.steering_rad + step);
        }
        Tracking {
            station_m,
            offset_m,
            outside: !self.ended && offset_m.abs() > self.half_width,
            past_end: self.ended,
            steering_rad: self.steering_rad,
        }
    }

    fn target(
        &mut self,
        p: &Params,
        speed: f64,
        station_m: f64,
        point: [f64; 2],
        sin: f64,
        cos: f64,
    ) -> f64 {
        // Aim from the rear axle at a point a short time ahead of the CG.
        // Extend the last tangent for the look-ahead only to avoid a singularity.
        let look = station_m + 3. + 0.45 * speed;
        let target_index = self
            .path
            .partition_point(|s| s.station <= look)
            .saturating_sub(1);
        let target = &self.path[target_index];
        let [dx, dy] = std::array::from_fn(|i| {
            target.start[i] + target.unit[i] * (look - target.station) - point[i]
        });
        let ahead = dx * cos + dy * sin + p.b_m;
        let left = dy * cos - dx * sin;
        // A target behind the axle is outside normal pursuit. Continue the
        // signed circular-arc solution rather than suddenly straightening.
        self.behind |= ahead <= 0.;
        let wheelbase = p.a_m + p.b_m;
        let angle = (2. * wheelbase * left).atan2(ahead * ahead + left * left);
        // Kinematic demand only. This is not an actual acceleration bound.
        let limit = (6. * wheelbase)
            .atan2(speed * speed)
            .min(30_f64.to_radians());
        self.envelope_limited |= angle.abs() > limit;
        angle.clamp(-limit, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Map, Route};

    fn follower(points: Vec<[f64; 2]>) -> Follower {
        let road = Road {
            centerline: points,
            ..Road::straight("r".into(), [0., 0.], [1., 0.])
        };
        let lab = Lab {
            map: Some(Map {
                roads: vec![road],
                ..Map::default()
            }),
            follow_route: Some(Route {
                road_id: "r".into(),
                reverse: false,
            }),
            ..Lab::default()
        };
        Follower::new(&lab).unwrap().unwrap()
    }

    #[test]
    fn approaching_hairpin_does_not_project_to_the_return_leg() {
        let mut f = follower(vec![[0., 0.], [12., 0.], [2., 5.]]);
        let mut state: State = std::array::from_fn(|_| 0.);
        state[idx::VX] = 5.;
        state[idx::X] = 10.;
        state[idx::Y] = 2.1;
        let p = vms_vehicle::ioniq5();
        // Infinite-line nearest matching used to advance to station 14.728 m.
        let t = f.observe(&p, &state, 20_000, true);
        assert_eq!(t.station_m, 10.);
        assert_eq!(f.current, 0);
        state[idx::X] = 12.1;
        f.observe(&p, &state, 40_000, true);
        assert_eq!(f.current, 0);
        state[idx::YAW] = 2.;
        f.observe(&p, &state, 60_000, true);
        assert_eq!(f.current, 1);
    }

    #[test]
    fn close_short_link_cannot_skip_a_hairpin() {
        let mut f = follower(vec![[0., 0.], [12., 0.], [12., 0.05], [0., 0.05]]);
        let mut state: State = std::array::from_fn(|_| 0.);
        state[idx::VX] = 5.;
        state[idx::X] = 10.;
        state[idx::Y] = 2.1;
        assert_eq!(
            f.observe(&vms_vehicle::ioniq5(), &state, 20_000, true)
                .station_m,
            10.
        );
    }

    #[test]
    fn target_crossing_rear_axle_keeps_direction() {
        let mut f = follower(vec![[0., 0.], [10., 0.], [10., 100.]]);
        let p = vms_vehicle::ioniq5();
        let point = |ahead: f64| [10. + p.b_m - ahead, 0.];
        let before = f.target(&p, 5., 10., point(0.001), 0., 1.);
        assert!(!f.behind);
        let after = f.target(&p, 5., 10., point(-0.001), 0., 1.);
        assert!(f.behind && after > 0. && (after - before).abs() < 1e-8);
    }
}
