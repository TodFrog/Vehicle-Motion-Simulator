//! Fixed obstacles of a map. Every drawn shape fills the box that the sensors and the overlap check
//! use: length along its heading, width across and height. Original generic shapes only.
use super::{
    mesh::{self, Kind, Mat, Mesh, STRIDE, WHEEL_RADIUS, mat},
    other::Fit,
};
use crate::vehicle::Body;
use glam::{Vec3, vec2, vec3};
use vms_lab::map::{Obstacle, ObstacleKind};
use vms_vehicle::VehicleKind;

/// Position, cosine and sine of the heading; scales and middle; axles, wheel scale and tyre scale;
/// paint and half track.
pub type Car = [f32; 16];

/// Kind whose body is fitted to every obstacle car.
const KIND: VehicleKind = VehicleKind::Sedan;

pub fn body() -> &'static Body {
    Body::of(KIND)
}

pub fn parked() -> Mesh {
    mesh::parked(body())
}

/// Obstacle cars, in the order of the list.
pub fn cars(obstacles: &[Obstacle]) -> Vec<Car> {
    const PAINTS: [[f32; 3]; 5] = [
        [0.30, 0.32, 0.34],
        [0.42, 0.045, 0.035],
        [0.045, 0.11, 0.26],
        [0.55, 0.55, 0.53],
        [0.035, 0.037, 0.042],
    ];
    let cars = obstacles.iter().filter(|o| o.kind == ObstacleKind::Car);
    cars.enumerate()
        .map(|(k, o)| {
            let fit = Fit::new(KIND, o.size_m.map(|v| v as f32));
            let (sin, cos) = o.yaw_deg.to_radians().sin_cos();
            let [sx, sy, sz] = fit.scale;
            let [r, g, b] = PAINTS[k % PAINTS.len()];
            [
                o.position_m[0] as f32,
                o.position_m[1] as f32,
                cos as f32,
                sin as f32,
                sx,
                sy,
                sz,
                fit.middle,
                fit.axle[0],
                fit.axle[1],
                fit.radius / WHEEL_RADIUS,
                Body::tyre(KIND.size().wheel_width_m) * sy,
                r,
                g,
                b,
                0.5 * body().track * sy,
            ]
        })
        .collect()
}

/// All other obstacles as one mesh in world coordinates.
pub fn solids(obstacles: &[Obstacle]) -> Mesh {
    let mut m = Mesh::default();
    for o in obstacles {
        let start = m.vertices.len();
        let size = Vec3::from(o.size_m.map(|v| v as f32));
        match o.kind {
            ObstacleKind::Car => continue,
            ObstacleKind::Box => crate_box(&mut m, size),
            ObstacleKind::Cone => cone(&mut m),
            ObstacleKind::Barrier => barrier(&mut m, size),
            ObstacleKind::Pedestrian => person(&mut m),
        }
        fill(&mut m.vertices[start..], size, o);
    }
    m
}

/// Scales vertices to exactly fill the box of an obstacle and puts them in its place.
fn fill(vertices: &mut [f32], size: Vec3, o: &Obstacle) {
    let vertices = vertices.as_chunks_mut::<STRIDE>().0;
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for v in vertices.iter() {
        let p = vec3(v[0], v[1], v[2]);
        (low, high) = (low.min(p), high.max(p));
    }
    let scale = size / (high - low);
    let base = vec3(0.5 * (low.x + high.x), 0.5 * (low.y + high.y), low.z);
    let turn = glam::Quat::from_rotation_z(o.yaw_deg.to_radians() as f32);
    let at = vec3(o.position_m[0] as f32, o.position_m[1] as f32, 0.0);
    for v in vertices {
        let p = turn * ((vec3(v[0], v[1], v[2]) - base) * scale) + at;
        let n = turn * (vec3(v[3], v[4], v[5]) / scale).normalize_or(Vec3::Z);
        v[..3].copy_from_slice(&p.to_array());
        v[3..6].copy_from_slice(&n.to_array());
    }
}

const fn solid(color: [f32; 3], rough: f32) -> Mat {
    mat(color, rough, 0.0, Kind::Solid)
}

/// Wooden crate: boards inside a frame along the twelve edges.
fn crate_box(m: &mut Mesh, size: Vec3) {
    let half = 0.5 * size;
    let beam = (0.09 * size.min_element()).clamp(0.004, 0.12);
    let frame = solid([0.36, 0.215, 0.095], 0.75);
    m.block(
        Vec3::ZERO,
        half - 0.35 * beam,
        0.01,
        solid([0.50, 0.33, 0.16], 0.85),
    );
    for axis in 0..3 {
        for (a, b) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let mut center = Vec3::ZERO;
            center[(axis + 1) % 3] = a * (half[(axis + 1) % 3] - 0.5 * beam);
            center[(axis + 2) % 3] = b * (half[(axis + 2) % 3] - 0.5 * beam);
            let mut long = Vec3::splat(0.5 * beam);
            long[axis] = half[axis];
            m.block(center, long, 0.1 * beam, frame);
        }
    }
}

fn cone(m: &mut Mesh) {
    let orange = solid([0.80, 0.13, 0.025], 0.55);
    let white = solid([0.82, 0.82, 0.82], 0.45);
    m.block(
        vec3(0.0, 0.0, 0.02),
        vec3(0.2, 0.2, 0.02),
        0.012,
        solid([0.03; 3], 0.8),
    );
    let radius = |z: f32| 0.150 - 0.162 * z;
    for (from, to, tone) in [
        (0.04, 0.26, orange),
        (0.26, 0.40, white),
        (0.40, 0.50, orange),
        (0.50, 0.60, white),
        (0.60, 0.75, orange),
    ] {
        m.revolve_up(&[vec2(radius(from), from), vec2(radius(to), to)], 28, tone);
    }
    m.revolve_up(&[vec2(radius(0.75), 0.75), vec2(0.001, 0.75)], 28, orange);
}

/// Concrete barrier with a wide foot, in sections of about 1.5 m along its longer side.
fn barrier(m: &mut Mesh, size: Vec3) {
    let across = size.y > size.x;
    let long = size.x.max(size.y);
    let count = (long / 1.5).round().clamp(1.0, 40.0) as usize;
    // Half outline from the foot to the top, as parts of the width and the height
    let outline = [
        (0.50, 0.0),
        (0.50, 0.10),
        (0.30, 0.34),
        (0.21, 0.96),
        (0.17, 1.0),
        (-0.17, 1.0),
        (-0.21, 0.96),
        (-0.30, 0.34),
        (-0.50, 0.10),
        (-0.50, 0.0),
    ];
    let concrete = [
        solid([0.50, 0.50, 0.48], 0.9),
        solid([0.62, 0.075, 0.05], 0.7),
    ];
    let gap = 0.012 / long;
    let place = move |along: f32, side: f32, z: f32| {
        if across {
            vec3(-side, along, z)
        } else {
            vec3(along, side, z)
        }
    };
    for k in 0..count {
        let tone = concrete[k % 2];
        let from = k as f32 / count as f32 - 0.5 + if k > 0 { gap } else { 0.0 };
        let to = (k + 1) as f32 / count as f32 - 0.5;
        for w in outline.windows(2) {
            // Every face apart, so the edges stay sharp
            m.quad(
                [
                    place(from, w[0].0, w[0].1),
                    place(to, w[0].0, w[0].1),
                    place(to, w[1].0, w[1].1),
                    place(from, w[1].0, w[1].1),
                ],
                tone,
            );
        }
        for along in [from, to] {
            for i in 0..outline.len() / 2 - 1 {
                let j = outline.len() - 1 - i;
                m.quad(
                    [outline[i], outline[i + 1], outline[j - 1], outline[j]]
                        .map(|(side, z)| place(along, side, z)),
                    tone,
                );
            }
        }
    }
}

/// A plain standing figure without a face, looking along x.
fn person(m: &mut Mesh) {
    let skin = solid([0.42, 0.25, 0.17], 0.6);
    let coat = solid([0.62, 0.30, 0.02], 0.8);
    let trousers = solid([0.035, 0.05, 0.10], 0.9);
    let shoe = solid([0.02; 3], 0.6);
    for s in [-1.0_f32, 1.0] {
        let foot = 0.05 * s;
        m.rounded(vec3(0.13, 0.05, 0.04), 0.035, shoe, 6, |p| {
            p + vec3(0.03 + foot, 0.10 * s, 0.04)
        });
        let knee = vec3(0.02 + 0.6 * foot, 0.10 * s, 0.48);
        m.tube(vec3(foot, 0.10 * s, 0.06), knee, 0.050, 0.062, trousers);
        m.tube(knee, vec3(0.0, 0.09 * s, 0.90), 0.062, 0.085, trousers);
        let elbow = vec3(-0.04 - foot, 0.255 * s, 1.12);
        m.tube(vec3(0.0, 0.195 * s, 1.40), elbow, 0.055, 0.045, coat);
        m.tube(elbow, vec3(0.06 - foot, 0.25 * s, 0.88), 0.045, 0.036, coat);
        m.rounded(vec3(0.035, 0.025, 0.05), 0.025, skin, 5, |p| {
            p + vec3(0.07 - foot, 0.25 * s, 0.83)
        });
    }
    m.rounded(Vec3::ONE, 0.6, coat, 9, |p| {
        // Shoulders wider than the hips
        let wide = 0.165 + 0.035 * p.z;
        vec3(0.115 * p.x, wide * p.y, 1.16 + 0.31 * p.z)
    });
    m.tube(
        vec3(0.0, 0.0, 1.42),
        vec3(0.01, 0.0, 1.52),
        0.055,
        0.050,
        skin,
    );
    m.ball(vec3(0.015, 0.0, 1.60), vec3(0.095, 0.078, 0.115), skin);
    m.ball(
        vec3(-0.012, 0.0, 1.625),
        vec3(0.097, 0.085, 0.105),
        solid([0.03, 0.022, 0.018], 0.9),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_obstacle_fills_its_box_in_its_direction() {
        let at = [120.0, -35.0];
        for kind in ObstacleKind::ALL {
            for size in [
                kind.size_m(),
                [0.05, 100.0, 3.0],
                [100.0, 0.05, 0.05],
                [2.0, 0.7, 5.0],
            ] {
                let mut o = Obstacle::new("a".into(), kind, at);
                (o.yaw_deg, o.size_m) = (-75.0, size);
                let mesh = solids(std::slice::from_ref(&o));
                if kind == ObstacleKind::Car {
                    assert!(mesh.vertices.is_empty());
                    continue;
                }
                let back = glam::Quat::from_rotation_z(75.0_f32.to_radians());
                let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
                for v in mesh.vertices.as_chunks::<STRIDE>().0 {
                    let p = back * (vec3(v[0], v[1], v[2]) - vec3(120.0, -35.0, 0.0));
                    (low, high) = (low.min(p), high.max(p));
                    assert!(
                        (vec3(v[3], v[4], v[5]).length() - 1.0).abs() < 1e-3,
                        "{kind:?}"
                    );
                }
                let half = 0.5 * Vec3::from(size.map(|v| v as f32));
                let error = (low - vec3(-half.x, -half.y, 0.0)).abs().max_element();
                let error = error.max(
                    (high - vec3(half.x, half.y, 2.0 * half.z))
                        .abs()
                        .max_element(),
                );
                assert!(error < 2e-3, "{kind:?} {size:?}: {low} {high}");
                let count = (mesh.vertices.len() / STRIDE) as u32;
                assert!(mesh.indices.iter().all(|&i| i < count));
            }
        }
    }

    #[test]
    fn obstacle_cars_fill_their_box_like_other_vehicles() {
        let mesh = parked();
        for size in [
            ObstacleKind::Car.size_m(),
            [12.0, 2.5, 3.2],
            [3.0, 1.5, 1.6],
        ] {
            let mut o = Obstacle::new("a".into(), ObstacleKind::Car, [0.0; 2]);
            o.size_m = size;
            let c = cars(&[o])[0];
            let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
            for v in mesh.vertices.as_chunks::<STRIDE>().0 {
                // The same rule as `stand` in the shader
                let p = if v[10] == Kind::Wheel as u32 as f32 {
                    let k = v[12] as usize - 1;
                    let side = if k.is_multiple_of(2) { 1.0 } else { -1.0 };
                    let x = c[4] * (c[8 + k / 2] - c[7]) + v[0] * c[10];
                    vec3(
                        x,
                        side * (c[15] + v[1] * c[11]),
                        (WHEEL_RADIUS + v[2]) * c[10],
                    )
                } else {
                    let x = body().fit(v[0], c[8], c[9]);
                    vec3((x - c[7]) * c[4], v[1] * c[5], v[2] * c[6])
                };
                // Mirrors stand out at the sides.
                if v[10] != Kind::Paint as u32 as f32 {
                    (low, high) = (low.min(p), high.max(p));
                }
            }
            let half = Vec3::from(size.map(|v| 0.5 * v as f32));
            // The coarse skin may stay a little inside the box, and never leaves it.
            let slack = 0.02 * 2.0 * half;
            for (k, inside) in [(0, half.x), (1, half.y)] {
                assert!(
                    high[k] < inside + 2e-3 && high[k] > inside - slack[k],
                    "{size:?} {high}"
                );
                assert!(
                    low[k] > -inside - 2e-3 && low[k] < -inside + slack[k],
                    "{size:?} {low}"
                );
            }
            assert!(high.z < 2.0 * half.z + 2e-3 && high.z > 2.0 * half.z - slack.z);
            assert!(low.z > -2e-3 && low.z < 0.02 * half.z, "{size:?} {low}");
        }
        // Many of them have to stay cheap.
        assert!(
            mesh.indices.len() / 3 < 16_000,
            "{}",
            mesh.indices.len() / 3
        );
    }
}
