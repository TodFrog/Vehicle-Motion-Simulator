//! Procedural geometry. Vehicle parts use metres with x forward, y left and z up;
//! the body is modelled around the centre of gravity with the ground at z = 0.

mod cabin;
mod car;
mod fittings;
mod library;
mod scenery;
mod skin;
mod wheel;

pub use car::{Car, parked};
use glam::{Vec2, Vec3, vec3};
pub use library::Library;
pub use scenery::CHUNK;
use std::f32::consts::{PI, TAU};
pub use wheel::WHEEL_RADIUS;

/// Floats per vertex: position 3, normal 3, colour 3, roughness, kind, metalness, 2 surface parameters.
pub const STRIDE: usize = 14;

/// Must match the `K_*` constants in `shader/globals.wgsl`.
#[derive(Clone, Copy)]
pub enum Kind {
    /// Anything beside the road. Snow lies on it.
    Solid = 0,
    Body = 1,
    Ground = 2,
    Leaf = 3,
    Bump = 4,
    Building = 5,
    Cabin = 6,
    Wheel = 7,
    Paint = 8,
    /// Solid part of a vehicle, without snow.
    Fitting = 9,
}

#[derive(Clone, Copy)]
pub struct Mat {
    color: [f32; 3],
    rough: f32,
    kind: Kind,
    metal: f32,
}
pub const fn mat(color: [f32; 3], rough: f32, metal: f32, kind: Kind) -> Mat {
    Mat {
        color,
        rough,
        kind,
        metal,
    }
}

#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
}

impl Mesh {
    fn vertex(&mut self, p: Vec3, n: Vec3, m: Mat, uv: [f32; 2]) -> u32 {
        let index = (self.vertices.len() / STRIDE) as u32;
        self.vertices.extend_from_slice(&[
            p.x,
            p.y,
            p.z,
            n.x,
            n.y,
            n.z,
            m.color[0],
            m.color[1],
            m.color[2],
            m.rough,
            m.kind as u32 as f32,
            m.metal,
            uv[0],
            uv[1],
        ]);
        index
    }

    /// Grid of `rows * cols` points with smooth normals. A wrapped grid joins its last column to the first.
    fn grid(
        &mut self,
        rows: usize,
        cols: usize,
        wrap: bool,
        flip: bool,
        m: Mat,
        f: impl Fn(usize, usize) -> (Vec3, [f32; 2]),
    ) {
        let points: Vec<_> = (0..rows)
            .flat_map(|r| (0..cols).map(move |c| (r, c)))
            .map(|(r, c)| f(r, c))
            .collect();
        let mut normals = vec![Vec3::ZERO; points.len()];
        let base = (self.vertices.len() / STRIDE) as u32;
        for r in 0..rows - 1 {
            for c in 0..if wrap { cols } else { cols - 1 } {
                let d = (c + 1) % cols;
                let q = [
                    r * cols + c,
                    r * cols + d,
                    (r + 1) * cols + d,
                    (r + 1) * cols + c,
                ];
                let mut n =
                    (points[q[2]].0 - points[q[0]].0).cross(points[q[3]].0 - points[q[1]].0);
                if flip {
                    n = -n;
                }
                for k in q {
                    normals[k] += n;
                }
                let order = if flip {
                    [0, 2, 1, 0, 3, 2]
                } else {
                    [0, 1, 2, 0, 2, 3]
                };
                self.indices.extend(order.map(|k| base + q[k] as u32));
            }
        }
        for ((p, uv), n) in points.into_iter().zip(normals) {
            self.vertex(p, n.normalize_or(Vec3::Z), m, uv);
        }
    }

    /// Box with rounded edges, passed through `map` so it can be bent or placed.
    pub fn rounded(
        &mut self,
        half: Vec3,
        radius: f32,
        m: Mat,
        steps: usize,
        map: impl Fn(Vec3) -> Vec3,
    ) {
        let r = radius.min(half.min_element());
        let core = half - Vec3::splat(r);
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                self.grid(steps, steps, false, sign > 0.0, m, |i, j| {
                    // Sample close to the edges so the radius is resolved with few rows.
                    let s = |k: usize| {
                        let t = k as f32 / (steps - 1) as f32 * 2.0 - 1.0;
                        t.signum() * (1.0 - (1.0 - t.abs()).powi(2))
                    };
                    let mut a = [0.0; 3];
                    a[axis] = sign;
                    a[(axis + 1) % 3] = s(i);
                    a[(axis + 2) % 3] = s(j);
                    let p = Vec3::from(a) * half;
                    let c = p.clamp(-core, core);
                    (map(c + (p - c).normalize_or(Vec3::from(a)) * r), [0.0; 2])
                });
            }
        }
    }

    pub fn block(&mut self, center: Vec3, half: Vec3, radius: f32, m: Mat) {
        self.rounded(half, radius, m, 6, |p| p + center)
    }

    /// Revolves (radius, y) segments about the y axis. Each inner slice is one smooth surface.
    fn revolve(&mut self, profile: &[Vec2], segments: usize, m: Mat, flip: bool) {
        self.grid(profile.len(), segments, true, flip, m, |r, c| {
            let (s, k) = (c as f32 / segments as f32 * TAU).sin_cos();
            (
                vec3(profile[r].x * k, profile[r].y, profile[r].x * s),
                [0.0; 2],
            )
        });
    }

    /// Revolves (radius, z) segments about the z axis.
    pub fn revolve_up(&mut self, profile: &[Vec2], segments: usize, m: Mat) {
        self.grid(profile.len(), segments, true, false, m, |r, c| {
            let (s, k) = (c as f32 / segments as f32 * TAU).sin_cos();
            (
                vec3(profile[r].x * k, profile[r].x * s, profile[r].y),
                [0.0; 2],
            )
        });
    }

    pub fn quad(&mut self, p: [Vec3; 4], m: Mat) {
        self.grid(2, 2, false, false, m, |r, c| (p[[c, 3 - c][r]], [0.0; 2]));
    }

    /// Closed surface around a point. `f` gets every direction from there.
    fn sphere(&mut self, m: Mat, f: impl Fn(Vec3) -> (Vec3, [f32; 2])) {
        self.grid(11, 16, true, true, m, |r, q| {
            let (t, p) = (r as f32 / 10.0 * PI, q as f32 / 16.0 * TAU);
            f(vec3(t.sin() * p.cos(), t.sin() * p.sin(), t.cos()))
        });
    }

    pub fn ball(&mut self, center: Vec3, half: Vec3, m: Mat) {
        self.sphere(m, |d| (center + d * half, [0.0; 2]));
    }

    pub fn tube(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, m: Mat) {
        let axis = (b - a).normalize();
        let u = axis.any_orthonormal_vector();
        let v = axis.cross(u);
        self.grid(2, 10, true, false, m, |r, c| {
            let (s, k) = (c as f32 / 10.0 * TAU).sin_cos();
            let (p, q) = if r == 0 { (a, ra) } else { (b, rb) };
            (p + (u * k + v * s) * q, [0.0; 2])
        });
    }

    fn torus(&mut self, center: Vec3, u: Vec3, v: Vec3, big: f32, small: f32, m: Mat) {
        let w = u.cross(v);
        self.grid(33, 10, true, false, m, |r, c| {
            let (s, k) = (r as f32 / 32.0 * TAU).sin_cos();
            let (t, q) = (c as f32 / 10.0 * TAU).sin_cos();
            let d = u * k + v * s;
            (center + d * (big + small * q) + w * small * t, [0.0; 2])
        });
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests;
