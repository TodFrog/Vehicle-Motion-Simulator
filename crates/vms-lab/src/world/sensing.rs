//! Geometry and noise of the object sensors.

use super::{Noise, Sensor, traffic::Pose};
use serde::Serialize;
use std::f64::consts::TAU;
use vms_vehicle::{Params, State, idx};

/// What a control function may read. A kind that cannot measure a quantity
/// leaves it empty. Angles are in the sensor frame, to the nearest visible
/// point of the object.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Measurement {
    pub range_m: f64,
    /// Positive left.
    pub azimuth_rad: Option<f64>,
    /// Positive up.
    pub elevation_rad: Option<f64>,
    /// Negative when approaching.
    pub range_rate_mps: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Detection {
    /// Index into traffic followed by map obstacles. A label for display and evaluation that a
    /// real sensor would not have.
    pub target: usize,
    /// Visible share of the test points on the faces towards the sensor.
    pub visible: f64,
    pub measurement: Measurement,
}

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
/// Columns are the rotated axes: yaw, then pitch (nose down), then roll.
fn axes(yaw: f64, pitch: f64, roll: f64) -> [V3; 3] {
    let ((sy, cy), (sp, cp), (sr, cr)) = (yaw.sin_cos(), pitch.sin_cos(), roll.sin_cos());
    [
        [cy * cp, sy * cp, -sp],
        [cy * sp * sr - sy * cr, sy * sp * sr + cy * cr, cp * sr],
        [cy * sp * cr + sy * sr, sy * sp * cr - cy * sr, cp * cr],
    ]
}
fn turn(axes: &[V3; 3], v: V3) -> V3 {
    std::array::from_fn(|i| (0..3).map(|k| axes[k][i] * v[k]).sum())
}

/// Upright box in global coordinates.
#[derive(Clone, Copy, Debug)]
pub(super) struct Solid {
    centre: V3,
    half: V3,
    sin: f64,
    cos: f64,
    velocity: V3,
}

impl Solid {
    pub fn new([length, width, height]: [f64; 3], pose: &Pose) -> Self {
        let (sin, cos) = pose.yaw_rad.sin_cos();
        Self {
            centre: [pose.x_m, pose.y_m, pose.z_m + 0.5 * height],
            half: [0.5 * length, 0.5 * width, 0.5 * height],
            sin,
            cos,
            velocity: [pose.vx_mps, pose.vy_mps, 0.],
        }
    }
    fn rotate_in(&self, v: V3) -> V3 {
        [
            self.cos * v[0] + self.sin * v[1],
            self.cos * v[1] - self.sin * v[0],
            v[2],
        ]
    }
    fn point_in(&self, p: V3) -> V3 {
        self.rotate_in(sub(p, self.centre))
    }
    fn point_out(&self, p: V3) -> V3 {
        [
            self.centre[0] + self.cos * p[0] - self.sin * p[1],
            self.centre[1] + self.sin * p[0] + self.cos * p[1],
            self.centre[2] + p[2],
        ]
    }
    /// False only when the line along `ray` misses the box, because it misses a
    /// slightly larger sphere around it. Much cheaper than `entry`.
    fn is_near(&self, origin: V3, ray: V3) -> bool {
        let centre = sub(self.centre, origin);
        let radius_squared = 1.01 * dot(self.half, self.half);
        let along = dot(centre, ray);
        (dot(centre, centre) - radius_squared) * dot(ray, ray) <= along * along
    }
    /// Entry parameter of `origin + s * ray` for `s >= 0`.
    fn entry(&self, origin: V3, ray: V3) -> Option<f64> {
        let (o, d) = (self.point_in(origin), self.rotate_in(ray));
        let (mut near, mut far) = (0.0_f64, f64::INFINITY);
        for i in 0..3 {
            if d[i].abs() < 1e-12 {
                if o[i].abs() > self.half[i] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((-self.half[i] - o[i]) / d[i], (self.half[i] - o[i]) / d[i]);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far).then_some(near)
    }
    /// Whether the box is in front of the point `origin + ray`.
    fn hides(&self, origin: V3, ray: V3) -> bool {
        self.is_near(origin, ray) && self.entry(origin, ray).is_some_and(|at| at < 1. - 1e-9)
    }
}

/// Mounting converted once. The body frame has its origin at the centre of
/// gravity.
#[derive(Clone, Debug)]
pub(crate) struct Mount {
    position: V3,
    axes: [V3; 3],
    half_fov: [f64; 2],
    cg_height: f64,
}

const COLUMNS: usize = 5;
const ROWS: usize = 3;

impl Mount {
    pub fn new(sensor: &Sensor, params: &Params) -> Self {
        let [x, y, z] = sensor.position_m;
        Self {
            position: [x, y, z - params.cg_height_m],
            axes: axes(
                sensor.yaw_deg.to_radians(),
                sensor.pitch_deg.to_radians(),
                0.,
            ),
            half_fov: [sensor.horizontal_fov_deg, sensor.vertical_fov_deg]
                .map(|x| 0.5 * x.to_radians()),
            cg_height: params.cg_height_m,
        }
    }

    /// Noise-free detections of one capture. `solids` follows the traffic
    /// list, with `None` for absent vehicles.
    pub(super) fn look(
        &self,
        sensor: &Sensor,
        state: &State,
        solids: &[Option<Solid>],
        out: &mut Vec<Detection>,
    ) {
        let body = axes(state[idx::YAW], state[idx::PITCH], state[idx::ROLL]);
        let arm = turn(&body, self.position);
        let origin = [
            state[idx::X] + arm[0],
            state[idx::Y] + arm[1],
            self.cg_height + state[idx::Z] + arm[2],
        ];
        let view: [V3; 3] = self.axes.map(|axis| turn(&body, axis));
        // Small roll and pitch: their angle rates act as body rates about the
        // axes of the heading frame.
        let heading = axes(state[idx::YAW], 0., 0.);
        let linear = turn(&heading, [state[idx::VX], state[idx::VY], state[idx::VZ]]);
        let spin = turn(&heading, [state[idx::P], state[idx::Q], state[idx::R]]);
        let swing = cross(spin, arm);
        let velocity: V3 = std::array::from_fn(|i| linear[i] + swing[i]);

        for (target, solid) in solids.iter().enumerate() {
            let Some(solid) = solid else { continue };
            let eye = solid.point_in(origin);
            let closest: V3 = std::array::from_fn(|i| eye[i].clamp(-solid.half[i], solid.half[i]));
            let gap = sub(eye, closest);
            let clearance = dot(gap, gap).sqrt();
            // Zero means the sensor is inside the other vehicle.
            if clearance > sensor.range_m || clearance < 1e-6 {
                continue;
            }
            let mut best: Option<(f64, V3)> = None;
            let mut test = |local: V3| -> bool {
                let ray = sub(solid.point_out(local), origin);
                let range = dot(ray, ray).sqrt();
                let [x, y, z] = [0, 1, 2].map(|i| dot(ray, view[i]));
                if range > sensor.range_m
                    || y.atan2(x).abs() > self.half_fov[0] + 1e-12
                    || z.atan2(x.hypot(y)).abs() > self.half_fov[1] + 1e-12
                {
                    return false;
                }
                let hidden = solids.iter().enumerate().any(|(other, s)| {
                    other != target && s.as_ref().is_some_and(|s| s.hides(origin, ray))
                });
                if !hidden && best.is_none_or(|(least, _)| range < least) {
                    best = Some((range, ray));
                }
                !hidden
            };
            // The nearest point and the viewing axis catch objects between the
            // grid points of a narrow view.
            test(closest);
            if let Some(at) = solid.entry(origin, view[0]) {
                let hit: V3 = std::array::from_fn(|i| origin[i] + at * view[0][i]);
                test(solid.point_in(hit));
            }
            let (mut seen, mut total) = (0_u32, 0_u32);
            for face in 0..2 {
                if eye[face].abs() <= solid.half[face] {
                    continue;
                }
                for column in 0..COLUMNS {
                    for row in 0..ROWS {
                        let mut p = [0.; 3];
                        p[face] = solid.half[face].copysign(eye[face]);
                        p[1 - face] =
                            solid.half[1 - face] * (2. * column as f64 / (COLUMNS - 1) as f64 - 1.);
                        p[2] = solid.half[2] * (2. * row as f64 / (ROWS - 1) as f64 - 1.);
                        seen += u32::from(test(p));
                        total += 1;
                    }
                }
            }
            let Some((range, ray)) = best else { continue };
            let [x, y, z] = [0, 1, 2].map(|i| dot(ray, view[i]));
            let rate = dot(sub(solid.velocity, velocity), ray) / range;
            let (azimuth, elevation) = (y.atan2(x), z.atan2(x.hypot(y)));
            let measures = sensor.kind.measures();
            out.push(Detection {
                target,
                visible: f64::from(seen) / f64::from(total.max(1)),
                measurement: Measurement {
                    range_m: range,
                    azimuth_rad: measures.azimuth.then_some(azimuth),
                    elevation_rad: measures.elevation.then_some(elevation),
                    range_rate_mps: measures.range_rate.then_some(rate),
                },
            });
        }
    }

    /// Point of a measurement in the body frame, x forward and y left. A
    /// missing angle counts as the viewing axis.
    pub fn locate(&self, m: &Measurement) -> [f64; 2] {
        let (sa, ca) = m.azimuth_rad.unwrap_or(0.).sin_cos();
        let (se, ce) = m.elevation_rad.unwrap_or(0.).sin_cos();
        let ray = turn(&self.axes, [ca * ce, sa * ce, se].map(|x| x * m.range_m));
        [self.position[0] + ray[0], self.position[1] + ray[1]]
    }
}

/// SplitMix64 finalizer over an already combined key.
fn mix(key: u64) -> u64 {
    let mut z = key.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// FNV-1a, so noise follows the name and not the position in a list.
pub(super) fn name_key(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Every draw depends only on its key: seed, sensor, target, capture and
/// channel. There is no generator state to advance.
pub(super) struct Draw(u64);

impl Draw {
    pub fn new(seed: u64, sensor: u64, target: u64, capture: u64) -> Self {
        Self(mix(mix(mix(mix(seed) ^ sensor) ^ target) ^ capture))
    }
    /// In (0, 1).
    fn uniform(&self, channel: u64) -> f64 {
        ((mix(self.0 ^ channel) >> 12) as f64 + 0.5) / (1_u64 << 52) as f64
    }
    fn normal(&self, channel: u64) -> f64 {
        let (a, b) = (self.uniform(2 * channel), self.uniform(2 * channel + 1));
        (-2. * a.ln()).sqrt() * (TAU * b).cos()
    }

    /// `None` is a random miss.
    pub fn disturb(&self, noise: &Noise, m: Measurement) -> Option<Measurement> {
        if self.uniform(100) < noise.miss_probability {
            return None;
        }
        let angle = noise.angle_deg.to_radians();
        let range_sd = noise.range_m.hypot(noise.range_ratio * m.range_m);
        Some(Measurement {
            range_m: (m.range_m + range_sd * self.normal(0)).max(0.),
            azimuth_rad: m.azimuth_rad.map(|x| x + angle * self.normal(1)),
            elevation_rad: m.elevation_rad.map(|x| x + angle * self.normal(2)),
            range_rate_mps: m
                .range_rate_mps
                .map(|x| x + noise.range_rate_mps * self.normal(3)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quick_test_never_drops_a_box_on_the_line() {
        let (mut draws, mut hits, mut dropped) = (0, 0, 0);
        let mut between = |low: f64, high: f64| {
            draws += 1;
            low + (high - low) * (mix(draws) >> 11) as f64 / (1_u64 << 53) as f64
        };
        for _ in 0..20_000 {
            let mut place = |reach: f64| [between(-reach, reach), between(-reach, reach)];
            let ([x_m, y_m], [x, y], [u, v]) = (place(400.), place(20.), place(1.));
            let pose = Pose {
                x_m,
                y_m,
                yaw_rad: between(-4., 4.),
                ..Pose::default()
            };
            let size = [0.; 3].map(|_| between(0.05_f64.ln(), 30_f64.ln()).exp());
            let (solid, origin) = (Solid::new(size, &pose), [x, y, between(0.1, 3.)]);
            // Through the box, along its corners and edges, and past it.
            let w = between(-1., 1.);
            for k in [0.5, 1. - 1e-12, 1., 1. + 1e-12, 1.5, 20.] {
                for part in [[u, v, w], [u.signum(), v.signum(), w.signum()], [u, 1., 1.]] {
                    let aim: V3 = std::array::from_fn(|i| k * part[i] * solid.half[i]);
                    let ray = sub(solid.point_out(aim), origin);
                    let (near, hit) = (solid.is_near(origin, ray), solid.entry(origin, ray));
                    assert!(
                        near || hit.is_none(),
                        "{size:?} {pose:?} {origin:?} {ray:?}"
                    );
                    hits += u32::from(hit.is_some());
                    dropped += u32::from(!near);
                }
            }
        }
        assert!(hits > 100_000 && dropped > 50_000, "{hits} {dropped}");
    }
}
