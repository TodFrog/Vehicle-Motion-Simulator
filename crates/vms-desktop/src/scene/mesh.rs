//! Procedural geometry. Vehicle parts use metres with x forward, y left and z up;
//! the body is modelled around the centre of gravity with the ground at z = 0.
use super::body::Body;
use glam::{Vec2, Vec3, vec2, vec3};
use std::{
    f32::consts::{PI, TAU},
    ops::Range,
};

/// Floats per vertex: position 3, normal 3, colour 3, roughness, kind, metalness, 2 surface parameters.
pub const STRIDE: usize = 14;
/// Radius of the wheel mesh, which is scaled to each vehicle.
pub const WHEEL_RADIUS: f32 = 0.32;
pub const CHUNK: f32 = 120.0;

/// Must match the `K_*` constants in `scene.wgsl`.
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

/// Body of one vehicle kind. Only the kind on screen is kept.
pub struct Car {
    pub mesh: Mesh,
    pub shell: Range<u32>,
    pub fittings: Range<u32>,
}

impl Car {
    /// `paint` is a linear colour.
    pub fn new(b: &Body, paint: [f32; 3]) -> Self {
        let mut mesh = Mesh::default();
        let rows = stations(b);
        shell(&mut mesh, b, &rows, paint, [4, 5]);
        let split = mesh.indices.len() as u32;
        fittings(&mut mesh, b, &rows, paint);
        let end = mesh.indices.len() as u32;
        Self {
            mesh,
            shell: 0..split,
            fittings: split..end,
        }
    }
}

/// Simpler body with its wheels, for many standing cars. The windows are dark and closed, so it
/// needs neither a cabin nor a second pass. Wheel vertices are relative to their own hub.
pub struct Parked {
    pub mesh: Mesh,
}

impl Parked {
    pub fn new(b: &Body) -> Self {
        let mut m = Mesh::default();
        let rows = stations(b);
        // The paint of every car comes with its place.
        shell(&mut m, b, &rows, [0.5; 3], [1, 2]);
        arches(
            &mut m,
            b,
            &rows,
            mat([0.012, 0.013, 0.015], 0.45, 0.0, Kind::Fitting),
            16,
        );
        let painted = mat([0.5; 3], 0.32, 0.84, Kind::Paint);
        for s in [-1.0f32, 1.0] {
            let c = (vec3(0.60, 0.93, 0.94) + b.mirror) * vec3(1.0, s, 1.0);
            m.rounded(vec3(0.075, 0.105, 0.065), 0.05, painted, 5, |p| c + p);
        }
        for k in 0..4 {
            let start = m.vertices.len();
            simple_wheel(&mut m);
            for v in m.vertices[start..].as_chunks_mut::<STRIDE>().0 {
                v[12] = (k + 1) as f32;
            }
        }
        Self { mesh: m }
    }
}

/// Wheel with few triangles, its outer face towards +y.
fn simple_wheel(m: &mut Mesh) {
    let rubber = mat([0.017, 0.017, 0.018], 0.82, 0.0, Kind::Wheel);
    let alloy = mat([0.42, 0.43, 0.45], 0.36, 0.85, Kind::Wheel);
    let gloss = mat([0.035, 0.037, 0.042], 0.28, 0.6, Kind::Wheel);
    let r = WHEEL_RADIUS;
    m.revolve(
        &[
            vec2(0.236, -0.10),
            vec2(0.30, -0.1125),
            vec2(r, -0.085),
            vec2(r, 0.085),
            vec2(0.30, 0.1125),
            vec2(0.236, 0.10),
        ],
        28,
        rubber,
        true,
    );
    m.revolve(
        &[vec2(0.238, 0.098), vec2(0.215, 0.03), vec2(0.001, 0.025)],
        28,
        gloss,
        true,
    );
    for k in 0..5 {
        let (s, c) = (k as f32 / 5.0 * TAU + 0.31).sin_cos();
        let (along, across) = (vec3(c, 0.0, s), vec3(-s, 0.0, c));
        let at = |q: f32, w: f32, y: f32| along * q + across * w + Vec3::Y * y;
        m.quad(
            [
                at(0.0, -0.045, 0.062),
                at(0.232, -0.028, 0.092),
                at(0.232, 0.028, 0.092),
                at(0.0, 0.045, 0.062),
            ],
            alloy,
        );
    }
}

/// Parts shared by all vehicles, and the scenery.
pub struct Library {
    pub mesh: Mesh,
    pub wheel: Range<u32>,
    pub caliper: Range<u32>,
    pub chunk: Range<u32>,
    pub ground: Range<u32>,
    pub bump: Range<u32>,
}

impl Library {
    pub fn new() -> Self {
        let mut m = Mesh::default();
        let mut part = |build: fn(&mut Mesh)| {
            let start = m.indices.len() as u32;
            build(&mut m);
            start..m.indices.len() as u32
        };
        let wheel = part(wheel);
        let (caliper, chunk, ground, bump) = (part(caliper), part(chunk), part(ground), part(bump));
        Self {
            mesh: m,
            wheel,
            caliper,
            chunk,
            ground,
            bump,
        }
    }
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

    pub fn ball(&mut self, center: Vec3, half: Vec3, m: Mat) {
        self.grid(11, 16, true, true, m, |r, q| {
            let (t, p) = (r as f32 / 10.0 * PI, q as f32 / 16.0 * TAU);
            let d = vec3(t.sin() * p.cos(), t.sin() * p.sin(), t.cos());
            (center + d * half, [0.0; 2])
        });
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

/// Monotone cubic interpolation of (position, value) keys.
fn curve(keys: &[(f32, f32)], x: f32) -> f32 {
    let last = keys.len() - 1;
    if x <= keys[0].0 {
        return keys[0].1;
    }
    if x >= keys[last].0 {
        return keys[last].1;
    }
    let i = keys.partition_point(|k| k.0 <= x) - 1;
    let slope = |i: usize| (keys[i + 1].1 - keys[i].1) / (keys[i + 1].0 - keys[i].0);
    let tangent = |i: usize| {
        if i == 0 {
            return slope(0);
        }
        if i == last {
            return slope(last - 1);
        }
        let (a, b) = (slope(i - 1), slope(i));
        if a * b <= 0.0 {
            0.0
        } else {
            2.0 * a * b / (a + b)
        }
    };
    let h = keys[i + 1].0 - keys[i].0;
    let t = (x - keys[i].0) / h;
    let (t2, t3) = (t * t, t * t * t);
    keys[i].1 * (2.0 * t3 - 3.0 * t2 + 1.0)
        + keys[i + 1].1 * (3.0 * t2 - 2.0 * t3)
        + h * (tangent(i) * (t3 - 2.0 * t2 + t) + tangent(i + 1) * (t3 - t2))
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

const RIBS: usize = 19;

/// Control points of half a cross-section, underbody centre to roof centre.
fn section(b: &Body, x: f32, cap: f32, middle: f32) -> [Vec3; RIBS] {
    let [top, crown, belt, w, inset, roof, sill] =
        [b.top, b.crown, b.belt, b.width, b.inset, b.roof, b.sill].map(|keys| curve(keys, x));
    let base = w - inset;
    // Door sides are drawn in between the wheels.
    let waist = curve(b.waist, x);
    let shift = curve(b.shift, x);
    let edge = top - crown;
    let half = [
        vec2(0.0, sill),
        vec2(0.5 * w, sill),
        vec2(w - 0.13, sill),
        vec2(w - 0.05, sill + 0.01),
        vec2(w - 0.03, sill + 0.07),
        vec2(w - 0.03 - waist, sill + 0.21),
        vec2(w - 0.012 - 0.4 * waist, mix(sill, belt, 0.57)),
        vec2(w, belt - 0.165),
        vec2(w - 0.002, belt - 0.055),
        vec2(w - 0.012, belt - 0.012),
        vec2(w - 0.070, belt + 0.008),
        vec2(base, belt + 0.03),
        vec2(mix(base, roof, 0.30), mix(belt + 0.03, edge, 0.36)),
        vec2(mix(base, roof, 0.62), mix(belt + 0.03, edge, 0.70)),
        vec2(mix(base, roof, 0.90), mix(belt + 0.03, edge, 0.94)),
        vec2(roof - 0.05, edge + 0.006),
        vec2(roof * 0.66, top - crown * 0.42),
        vec2(roof * 0.33, top - crown * 0.1),
        vec2(0.0, top),
    ];
    half.map(|p| {
        let y = p.x * mix(0.94, 1.0, cap);
        let z = if p.y > 0.5 {
            0.5 + (p.y - 0.5) * b.squash
        } else {
            p.y
        };
        let z = middle + (z - middle) * cap;
        // Both bumpers tuck under towards the road.
        let under = ((sill + 0.295 - z) / 0.28).clamp(0.0, 1.0).powi(2);
        let tuck = under
            * (0.10 * ((b.tail + 0.74 - x) / 0.6).clamp(0.0, 1.0)
                - 0.075 * ((x - b.nose + 0.48) / 0.4).clamp(0.0, 1.0));
        vec3(x + shift * (y / w).powf(2.6) + tuck, y, z)
    })
}

/// Rows of control points from tail to nose; both ends are closed by a superellipse.
fn stations(b: &Body) -> Vec<(f32, [Vec3; RIBS])> {
    let ([rear, front], caps) = (b.ends, 11usize);
    let cap = |k: usize, power: f32| {
        let (s, c) = (k as f32 / (caps - 1) as f32 * PI / 2.0).sin_cos();
        (s.powf(2.0 / power), c.max(0.0).powf(2.0 / power))
    };
    let mut rows = Vec::new();
    for k in (1..caps).rev() {
        let (along, height) = cap(k, b.round[0]);
        let x = mix(rear, b.tail, along);
        rows.push((x, section(b, x, height, b.middle[0])));
    }
    let n = 48;
    let mut along: Vec<f32> = (0..=n)
        .map(|k| mix(rear, front, k as f32 / n as f32))
        .chain(b.cuts.iter().copied())
        .collect();
    along.sort_by(f32::total_cmp);
    rows.extend(along.into_iter().map(|x| (x, section(b, x, 1.0, 0.5))));
    for k in 1..caps {
        let (along, height) = cap(k, b.round[1]);
        let x = mix(front, b.nose, along);
        rows.push((x, section(b, x, height, b.middle[1])));
    }
    rows
}

fn weights(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    [
        s * s * s / 6.0,
        (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0,
        (-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) / 6.0,
        t * t * t / 6.0,
    ]
}

/// Point on the cubic B-spline body. `v` runs -18..18 through zero at the underbody centre.
fn body_point(rows: &[(f32, [Vec3; RIBS])], u: f32, v: f32) -> (Vec3, f32) {
    let (iu, iv) = (u.floor(), v.floor());
    let (wu, wv) = (weights(u - iu), weights(v - iv));
    let (mut p, mut x) = (Vec3::ZERO, 0.0);
    for (a, wa) in wu.iter().enumerate() {
        let (sx, row) = &rows[(iu as i32 + a as i32 - 1).clamp(0, rows.len() as i32 - 1) as usize];
        x += sx * wa;
        for (b, wb) in wv.iter().enumerate() {
            let period = 2 * (RIBS as i32 - 1);
            let k = (iv as i32 + b as i32 - 1).rem_euclid(period);
            let q = if k < RIBS as i32 {
                row[k as usize]
            } else {
                row[(period - k) as usize] * vec3(1.0, -1.0, 1.0)
            };
            p += q * (wa * wb);
        }
    }
    (p, x)
}

/// `fine` is the number of steps between control points along and around the body.
fn shell(
    m: &mut Mesh,
    b: &Body,
    rows: &[(f32, [Vec3; RIBS])],
    paint: [f32; 3],
    [du, dv]: [usize; 2],
) {
    let period = 2 * (RIBS - 1);
    let paint = mat(paint, 0.32, 0.84, Kind::Body);
    let start = m.vertices.len();
    // One extra span at each end lets the spline reach the closing row.
    m.grid(
        (rows.len() + 1) * du + 1,
        period * dv,
        true,
        false,
        paint,
        |r, c| {
            let v = c as f32 / dv as f32;
            let (p, x) = body_point(rows, r as f32 / du as f32 - 1.0, v);
            (p, [x, v.min(period as f32 - v)])
        },
    );
    // The upper and lower halves meet on a line at each end; level the normals so it does not show.
    for v in m.vertices[start..].as_chunks_mut::<STRIDE>().0 {
        let (x, z) = (v[12], v[2]);
        let (middle, depth) = if x > 0.0 {
            (b.middle[1], (x - b.nose + 0.26) / 0.18)
        } else {
            (b.middle[0], (b.tail + 0.28 - x) / 0.20)
        };
        if depth <= 0.0 {
            continue;
        }
        let t = ((z - middle).abs() / 0.07).min(1.0);
        let n = Vec3::new(
            v[3],
            v[4],
            v[5] * mix(1.0, t * t * (3.0 - 2.0 * t), depth.min(1.0)),
        )
        .normalize_or(Vec3::X);
        v[3..6].copy_from_slice(&n.to_array());
    }
}

/// Lips and liners of the wheel openings.
fn arches(m: &mut Mesh, b: &Body, rows: &[(f32, [Vec3; RIBS])], lip: Mat, steps: usize) {
    // Nearest body-side width at a side-view position, used to seat the arch lips.
    let side: Vec<Vec3> = (0..rows.len() * 4 - 3)
        .flat_map(|u| (6..50).map(move |v| (u, v)))
        .map(|(u, v)| body_point(rows, u as f32 / 4.0, v as f32 / 5.0).0)
        .collect();
    let width = |x: f32, z: f32| {
        let (mut sum, mut total) = (0.0, 0.0);
        for p in &side {
            let d2 = (p.x - x).powi(2) + (p.z - z).powi(2);
            if d2 < 0.0016 {
                let w = (-d2 / 0.0002).exp();
                sum += p.y * w;
                total += w;
            }
        }
        if total > 1e-4 { sum / total } else { 0.86 }
    };
    let liner = mat([0.008, 0.008, 0.009], 0.95, 0.0, Kind::Cabin);
    for axle in b.axle {
        let edge: Vec<(f32, f32, f32)> = (0..=steps)
            .map(|k| {
                let r = b.arch + 0.001;
                let a = mix(-0.28, PI + 0.28, k as f32 / steps as f32);
                let (x, z) = (axle + r * a.cos(), b.wheel_radius + r * a.sin());
                (x, z, width(x, z))
            })
            .collect();
        for s in [-1.0f32, 1.0] {
            m.grid(edge.len(), 3, false, s > 0.0, lip, |r, c| {
                let (x, z, y) = edge[r];
                (vec3(x, s * (y - 0.001 - 0.012 * c as f32), z), [0.0; 2])
            });
            m.grid(edge.len(), 2, false, s > 0.0, liner, |r, c| {
                let (x, z, y) = edge[r];
                (
                    vec3(x, s * if c == 0 { y - 0.024 } else { 0.52 }, z),
                    [0.0; 2],
                )
            });
            // Inner wall hides the cabin behind the wheel.
            m.grid(edge.len(), 2, false, false, liner, |r, c| {
                let (x, z, _) = edge[r];
                (
                    if c == 0 {
                        vec3(x, s * 0.52, z)
                    } else {
                        vec3(axle, s * 0.52, b.wheel_radius)
                    },
                    [0.0; 2],
                )
            });
        }
    }
}

fn fittings(m: &mut Mesh, b: &Body, rows: &[(f32, [Vec3; RIBS])], paint: [f32; 3]) {
    let trim = mat([0.012, 0.013, 0.015], 0.45, 0.0, Kind::Fitting);
    let painted = mat(paint, 0.32, 0.84, Kind::Paint);
    // Vehicles with cladding get dark arch lips.
    arches(
        m,
        b,
        rows,
        if b.look[11][2] > 0.0 { trim } else { painted },
        48,
    );
    let glass = mat([0.02, 0.025, 0.03], 0.05, 0.0, Kind::Fitting);
    for s in [-1.0f32, 1.0] {
        let at = |x: f32, y: f32, z: f32| (vec3(x, y, z) + b.mirror) * vec3(1.0, s, 1.0);
        let shape = |c: Vec3, k: f32| {
            move |p: Vec3| {
                // Taper outwards and sweep the leading face back.
                let t = (p.y / 0.11).clamp(-1.0, 1.0);
                c + vec3(
                    p.x * (1.0 - 0.12 * t) - 0.05 * t * t * k - 0.02 * t,
                    s * p.y,
                    p.z * (1.0 - 0.14 * t) + 0.012 * t,
                )
            }
        };
        m.rounded(
            vec3(0.078, 0.100, 0.057),
            0.055,
            painted,
            12,
            shape(at(0.62, 0.945, 0.950), 1.0),
        );
        m.rounded(
            vec3(0.074, 0.096, 0.026),
            0.028,
            trim,
            8,
            shape(at(0.618, 0.942, 0.912), 1.0),
        );
        m.rounded(
            vec3(0.004, 0.084, 0.041),
            0.003,
            glass,
            5,
            shape(at(0.540, 0.942, 0.955), 0.6),
        );
        m.tube(
            at(0.66, 0.79, 0.88),
            at(0.63, 0.90, 0.91),
            0.030,
            0.024,
            trim,
        );
    }
    extras(m, b, painted, trim);
    cabin(m, b);
}

/// Parts that only some vehicles have.
fn extras(m: &mut Mesh, b: &Body, painted: Mat, trim: Mat) {
    let bright = mat([0.55, 0.57, 0.60], 0.30, 0.9, Kind::Fitting);
    let height = |x: f32| {
        let z = curve(b.top, x) - curve(b.crown, x);
        0.5 + (z - 0.5) * b.squash
    };
    let [x0, x1, y1, _] = b.look[8];
    if x0 < x1 {
        // Open cargo bed inside the hole that the shader cuts into the shell.
        let liner = mat([0.030, 0.031, 0.034], 0.75, 0.0, Kind::Cabin);
        let (rail, floor) = (height(0.5 * (x0 + x1)) - 0.004, 0.80);
        let corner = [(x0, -y1), (x1, -y1), (x1, y1), (x0, y1)];
        for k in 0..4 {
            let (a, c) = (corner[k], corner[(k + 1) % 4]);
            m.grid(2, 2, false, false, liner, |r, t| {
                let p = if t == 0 { a } else { c };
                (vec3(p.0, p.1, if r == 0 { rail } else { floor }), [0.0; 2])
            });
        }
        m.grid(2, 2, false, true, liner, |r, t| {
            (vec3([x0, x1][r], [-y1, y1][t], floor), [0.0; 2])
        });
        for k in 0..9 {
            let y = (k as f32 / 8.0 - 0.5) * 2.0 * (y1 - 0.09);
            m.block(
                vec3(0.5 * (x0 + x1), y, floor + 0.006),
                vec3(0.5 * (x1 - x0) - 0.03, 0.035, 0.008),
                0.006,
                liner,
            );
        }
        for s in [-1.0f32, 1.0] {
            m.block(
                vec3(b.axle[1], s * (y1 - 0.10), floor + 0.09),
                vec3(0.40, 0.11, 0.12),
                0.05,
                liner,
            );
            // Rail caps and side steps.
            m.block(
                vec3(0.5 * (x0 + x1), s * (y1 + 0.028), rail + 0.012),
                vec3(0.5 * (x1 - x0) + 0.03, 0.036, 0.012),
                0.010,
                trim,
            );
            m.tube(
                vec3(0.60, s * 0.93, 0.355),
                vec3(-1.45, s * 0.93, 0.355),
                0.042,
                0.042,
                trim,
            );
        }
        for (x, y, z) in [(b.nose - 0.035, 0.80, 0.545), (b.tail + 0.035, 0.84, 0.555)] {
            let bow = if x > 0.0 { -0.13 } else { 0.05 };
            m.rounded(vec3(0.075, y, 0.085), 0.035, bright, 14, |p| {
                vec3(x + p.x + bow * (p.y / y).powi(4), p.y, z + p.z)
            });
        }
        return;
    }
    let rear = b.look[2][3];
    let hatch = !b.shelf && !b.rows.is_empty();
    if hatch {
        // Roof spoiler above the rear window.
        let half = curve(b.roof, rear) - 0.01;
        let z = height(rear + 0.12) - 0.006;
        m.rounded(vec3(0.115, half, 0.018), 0.016, painted, 14, |p| {
            vec3(
                rear + 0.02 + p.x + 0.07 * (p.y / half).powi(4),
                p.y,
                z + p.z + 0.16 * p.x + 0.035 * (1.0 - (p.y / half).powi(2)),
            )
        });
    }
    if hatch && height(-0.5) > 1.6 {
        for s in [-1.0f32, 1.0] {
            let (front, back) = (-0.05, rear + 0.32);
            let at = |t: f32| {
                let x = mix(front, back, t);
                let lift = 0.045 * (1.0 - (2.0 * t - 1.0).powi(8));
                vec3(x, s * (curve(b.roof, x) - 0.035), height(x) + 0.004 + lift)
            };
            m.grid(33, 10, true, s > 0.0, bright, |r, c| {
                let (sn, cs) = (c as f32 / 10.0 * TAU).sin_cos();
                let p = at(r as f32 / 32.0);
                (p + vec3(0.0, s * 0.015 * cs, 0.013 * sn), [0.0; 2])
            });
        }
    }
    if b.rows.is_empty() {
        // Low rear wing on two stands.
        let (x, z) = (b.tail + 0.20, 1.045);
        m.rounded(vec3(0.115, 0.74, 0.013), 0.012, trim, 14, |p| {
            vec3(
                x + p.x + 0.09 * (p.y / 0.74).powi(4),
                p.y,
                z + p.z - 0.18 * p.x - 0.018 * (p.y / 0.74).powi(4),
            )
        });
        for s in [-1.0f32, 1.0] {
            m.block(
                vec3(x + 0.01, s * 0.50, 0.98),
                vec3(0.055, 0.011, 0.062),
                0.008,
                trim,
            );
        }
    }
}

fn cabin(m: &mut Mesh, b: &Body) {
    let dark = mat([0.035, 0.038, 0.043], 0.7, 0.0, Kind::Cabin);
    let seat = mat([0.17, 0.18, 0.19], 0.6, 0.0, Kind::Cabin);
    let o = b.cabin;
    let last = b.rows.last().map_or(-0.75, |x| x - 0.62);
    m.block(
        vec3(0.5 * (0.90 + last), 0.0, b.look[4][3] + 0.095),
        vec3(0.5 * (0.90 - last), 0.72, 0.03),
        0.02,
        dark,
    );
    m.rounded(vec3(0.20, 0.71, 0.085), 0.07, dark, 10, |p| {
        o + vec3(
            0.70 + p.x - 0.18 * (p.y / 0.7).powi(2),
            p.y,
            0.79 + p.z - 0.10 * p.x,
        )
    });
    m.rounded(
        vec3(0.012, 0.17, 0.055),
        0.01,
        mat([0.01, 0.014, 0.02], 0.1, 0.0, Kind::Cabin),
        5,
        |p| o + vec3(0.47, 0.0, 0.87) + p,
    );
    m.block(o + vec3(0.0, 0.0, 0.50), vec3(0.50, 0.11, 0.12), 0.04, dark);
    if b.shelf {
        m.block(vec3(-1.62, 0.0, 0.86), vec3(0.28, 0.62, 0.025), 0.02, dark);
    }
    let place = |x: f32, y: f32, w: f32, m: &mut Mesh| {
        m.block(o + vec3(x + 0.05, y, 0.53), vec3(0.26, w, 0.09), 0.06, seat);
        let lean = move |p: Vec3| {
            o + vec3(
                x - 0.22 - 0.36 * p.z + p.x + 0.10 * (p.y / w).powi(2),
                y + p.y * (1.0 - 0.25 * (p.z / 0.32).max(0.0).powi(2)),
                0.79 + p.z,
            )
        };
        m.rounded(vec3(0.07, w, 0.31), 0.06, seat, 10, lean);
    };
    for y in [-0.37, 0.37] {
        place(-0.10, y, 0.25, m);
        m.block(
            o + vec3(-0.450, y, 1.145),
            vec3(0.045, 0.125, 0.075),
            0.04,
            seat,
        );
        for x in b.rows {
            m.block(
                o + vec3(x - 0.31, y, 1.06),
                vec3(0.04, 0.11, 0.05),
                0.035,
                seat,
            );
        }
    }
    for x in b.rows {
        place(*x, 0.0, 0.62, m);
    }
    let up = vec3(-0.42, 0.0, 0.91).normalize();
    let hub = o + vec3(0.38, 0.37, 0.88);
    m.torus(hub, Vec3::Y, up, 0.175, 0.014, dark);
    m.tube(hub, hub + vec3(0.2, 0.0, -0.09), 0.045, 0.04, dark);
    m.tube(
        hub - Vec3::Y * 0.17,
        hub + Vec3::Y * 0.17,
        0.014,
        0.014,
        dark,
    );
}

/// Wheel with its axle on y and its outer face towards +y.
fn wheel(m: &mut Mesh) {
    let rubber = mat([0.017, 0.017, 0.018], 0.82, 0.0, Kind::Wheel);
    let alloy = mat([0.62, 0.64, 0.67], 0.36, 0.85, Kind::Wheel);
    let gloss = mat([0.035, 0.037, 0.042], 0.28, 0.6, Kind::Wheel);
    let steel = mat([0.42, 0.42, 0.43], 0.32, 0.9, Kind::Wheel);
    let r = WHEEL_RADIUS;
    let wall = |s: f32| {
        [
            (0.236, 0.097),
            (0.243, 0.105),
            (0.262, 0.111),
            (0.280, 0.1125),
            (0.297, 0.108),
            (0.309, 0.099),
            (0.3165, 0.088),
            (0.3190, 0.076),
        ]
        .map(|(q, y)| vec2(q, y * s))
    };
    m.revolve(&wall(1.0), 96, rubber, false);
    m.revolve(&wall(-1.0), 96, rubber, true);
    // Raised sidewall ring.
    m.revolve(
        &[
            (0.289, 0.1105),
            (0.2905, 0.1122),
            (0.2925, 0.1118),
            (0.294, 0.1092),
        ]
        .map(|(a, b)| vec2(a, b)),
        96,
        rubber,
        false,
    );
    for (a, b) in [
        (0.076, 0.056),
        (0.050, 0.030),
        (0.024, -0.024),
        (-0.030, -0.050),
        (-0.056, -0.076),
    ] {
        m.revolve(
            &[
                vec2(r - 0.008, a),
                vec2(r - 0.0008, a - 0.0006),
                vec2(r, a - 0.003),
                vec2(r, b + 0.003),
                vec2(r - 0.0008, b + 0.0006),
                vec2(r - 0.008, b),
            ],
            96,
            rubber,
            false,
        );
    }
    m.revolve(
        &[vec2(r - 0.008, 0.08), vec2(r - 0.008, -0.08)],
        96,
        rubber,
        false,
    );
    // Rim lip and barrel.
    m.revolve(
        &[
            (0.2385, 0.092),
            (0.2395, 0.100),
            (0.2360, 0.1035),
            (0.2300, 0.101),
            (0.2260, 0.094),
        ]
        .map(|(a, b)| vec2(a, b)),
        96,
        alloy,
        true,
    );
    m.revolve(
        &[
            (0.2262, 0.095),
            (0.219, 0.080),
            (0.215, 0.04),
            (0.213, -0.09),
        ]
        .map(|(a, b)| vec2(a, b)),
        96,
        gloss,
        true,
    );
    // Five split spokes with a dark flank and a bright machined face.
    for k in 0..5 {
        for side in [-1.0f32, 1.0] {
            let bar = |width: f32, deep: f32, raise: f32| {
                move |p: Vec3| {
                    let t = (p.z + 1.0) * 0.5;
                    let radius = mix(0.030, 0.2275, t);
                    let angle = k as f32 / 5.0 * TAU
                        + PI / 2.0
                        + side * mix(0.30, 0.225, t.sqrt())
                        + side * 0.06 * (t * PI).sin();
                    let half = width * mix(1.15, 0.80, t);
                    let face = 0.058 + 0.036 * t * t - 0.012 * (t * PI).sin();
                    let (s, c) = angle.sin_cos();
                    let (radial, across) = (vec3(c, 0.0, s), vec3(-s, 0.0, c));
                    radial * radius
                        + across * (p.x * half)
                        + Vec3::Y * (face + raise + (p.y - 1.0) * deep)
                }
            };
            m.rounded(Vec3::ONE, 0.35, gloss, 14, bar(0.0165, 0.016, 0.0));
            m.rounded(Vec3::ONE, 0.45, alloy, 14, bar(0.0128, 0.002, 0.0016));
        }
    }
    m.revolve(
        &[
            (0.001, 0.071),
            (0.026, 0.071),
            (0.0295, 0.068),
            (0.031, 0.060),
        ]
        .map(|(a, b)| vec2(a, b)),
        40,
        gloss,
        true,
    );
    m.revolve(
        &[
            (0.030, 0.064),
            (0.050, 0.061),
            (0.064, 0.055),
            (0.068, 0.030),
        ]
        .map(|(a, b)| vec2(a, b)),
        48,
        gloss,
        true,
    );
    for k in 0..5 {
        let (s, c) = (k as f32 / 5.0 * TAU + 0.31).sin_cos();
        m.tube(
            vec3(0.047 * c, 0.050, 0.047 * s),
            vec3(0.047 * c, 0.066, 0.047 * s),
            0.0075,
            0.0065,
            steel,
        );
    }
    // Ventilated brake disc.
    m.revolve(&[vec2(0.085, 0.022), vec2(0.176, 0.022)], 72, steel, true);
    m.revolve(&[vec2(0.178, 0.021), vec2(0.178, -0.006)], 72, gloss, false);
    m.revolve(
        &[vec2(0.001, 0.036), vec2(0.082, 0.036), vec2(0.086, 0.021)],
        48,
        gloss,
        true,
    );
    m.revolve(
        &[vec2(0.001, -0.012), vec2(0.214, -0.012)],
        48,
        mat([0.006, 0.006, 0.007], 0.9, 0.0, Kind::Wheel),
        true,
    );
}

fn caliper(m: &mut Mesh) {
    let body = mat([0.02, 0.20, 0.19], 0.35, 0.2, Kind::Wheel);
    m.rounded(vec3(1.0, 0.030, 0.034), 0.012, body, 14, |p| {
        let (s, c) = (PI + 0.25 + p.x * 0.36).sin_cos();
        vec3(c * (0.153 + p.z), 0.020 + p.y * 0.9, s * (0.153 + p.z))
    });
}

struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        mix(a, b, self.next())
    }
}

fn tree(m: &mut Mesh, at: Vec3, height: f32, rng: &mut Random) {
    let bark = mat([0.075, 0.055, 0.04], 0.95, 0.0, Kind::Solid);
    m.tube(
        at,
        at + Vec3::Z * height * 0.55,
        0.026 * height,
        0.012 * height,
        bark,
    );
    let tone = rng.range(0.8, 1.25);
    let leaf = mat(
        [0.085 * tone + rng.range(0.0, 0.03), 0.145 * tone, 0.038],
        0.9,
        0.0,
        Kind::Leaf,
    );
    let slim = rng.range(0.75, 1.1);
    for k in 0..11 {
        let a = k as f32 * 2.4 + rng.range(-0.4, 0.4);
        let level = k as f32 / 10.0;
        let spread = 0.19 * height * slim * (1.0 - 0.75 * level);
        let c = at
            + vec3(
                a.cos() * spread,
                a.sin() * spread,
                height * mix(0.40, 0.84, level),
            );
        let size = height * mix(0.165, 0.105, level) * rng.range(0.85, 1.15) * slim;
        let phase = rng.range(0.0, 9.0);
        m.grid(11, 16, true, true, leaf, |r, q| {
            let (t, p) = (r as f32 / 10.0 * PI, q as f32 / 16.0 * TAU);
            let d = vec3(t.sin() * p.cos(), t.sin() * p.sin(), t.cos());
            let bump = 1.0
                + 0.13 * (d.x * 5.0 + phase).sin() * (d.y * 6.0 - phase).cos()
                + 0.09 * (d.z * 9.0 + phase * 2.0 + d.x * 4.0).sin();
            (c + d * vec3(1.0, 1.0, 0.92) * size * bump, [phase, 0.0])
        });
    }
}

/// One repeating stretch of roadside scenery.
fn chunk(m: &mut Mesh) {
    let mut rng = Random(0x51ab_73c9);
    let zinc = mat([0.50, 0.52, 0.54], 0.42, 0.75, Kind::Solid);
    let post = mat([0.34, 0.35, 0.36], 0.6, 0.6, Kind::Solid);
    let beam = [
        (0.0, 0.52),
        (0.055, 0.55),
        (0.055, 0.60),
        (0.0, 0.645),
        (0.0, 0.665),
        (0.055, 0.71),
        (0.055, 0.76),
        (0.0, 0.79),
    ];
    for (y, s) in [(13.0f32, -1.0f32), (-13.0, 1.0)] {
        m.grid(2, beam.len(), false, false, zinc, |r, c| {
            (
                vec3(r as f32 * CHUNK, y + s * beam[c].0, beam[c].1),
                [0.0; 2],
            )
        });
        for k in 0..30 {
            m.block(
                vec3(k as f32 * 4.0 + 1.0, y - s * 0.06, 0.38),
                vec3(0.04, 0.055, 0.40),
                0.01,
                post,
            );
        }
    }
    for side in [1.0f32, -1.0] {
        for row in 0..3 {
            let count = [15, 17, 20][row];
            for k in 0..count {
                if row == 0 && rng.next() < 0.45 {
                    continue;
                }
                let x = (k as f32 + rng.range(0.1, 0.9)) * CHUNK / count as f32;
                let y = side * ([46.0, 64.0, 112.0][row] + rng.range(-2.5, 2.5));
                let h = rng.range(4.2, 6.6) * [1.0, 1.5, 1.8][row];
                tree(m, vec3(x, y, -0.1), h, &mut rng);
            }
        }
    }
    let wall = mat([0.62, 0.64, 0.65], 0.7, 0.0, Kind::Building);
    let roof = mat([0.22, 0.235, 0.25], 0.6, 0.2, Kind::Solid);
    for (x, y, w, d, h) in [
        (20.0, 92.0, 15.0, 8.0, 5.6),
        (42.0, 95.0, 7.0, 6.0, 4.0),
        (92.0, 94.0, 19.0, 8.0, 6.4),
        (60.0, -78.0, 16.0, 8.0, 5.5),
    ] {
        m.block(vec3(x, y, h * 0.5), vec3(w, d, h * 0.5), 0.02, wall);
        m.block(
            vec3(x, y, h + 0.12),
            vec3(w + 0.25, d + 0.25, 0.14),
            0.02,
            roof,
        );
        m.block(
            vec3(x - w * 0.3, y, h + 0.7),
            vec3(1.6, 1.4, 0.5),
            0.05,
            roof,
        );
    }
    // Safety cones mark every 10 m on the far edge of the test lane.
    let orange = mat([0.80, 0.13, 0.025], 0.55, 0.0, Kind::Solid);
    let white = mat([0.8, 0.8, 0.8], 0.5, 0.0, Kind::Solid);
    let foot = mat([0.03, 0.03, 0.032], 0.8, 0.0, Kind::Solid);
    for k in 0..12 {
        let c = vec3(k as f32 * 10.0 + 5.0, 4.6, 0.0);
        m.block(c + Vec3::Z * 0.02, vec3(0.17, 0.17, 0.02), 0.012, foot);
        for (a, b, tone) in [
            (0.03, 0.22, orange),
            (0.22, 0.34, white),
            (0.34, 0.50, orange),
        ] {
            let q = |z: f32| mix(0.125, 0.028, z / 0.5);
            m.tube(c + Vec3::Z * a, c + Vec3::Z * b, q(a), q(b), tone);
        }
    }
}

/// Unit quad placed around the camera by the vertex shader.
fn ground(m: &mut Mesh) {
    m.grid(
        2,
        2,
        false,
        true,
        mat([0.1; 3], 0.9, 0.0, Kind::Ground),
        |r, c| {
            (
                vec3(r as f32 * 2.0 - 1.0, c as f32 * 2.0 - 1.0, 0.0),
                [0.0; 2],
            )
        },
    );
}

/// Unit grid raised to the exact road profile by the vertex shader.
fn bump(m: &mut Mesh) {
    m.grid(
        65,
        41,
        false,
        true,
        mat([0.1; 3], 0.8, 0.0, Kind::Bump),
        |r, c| (vec3(r as f32 / 64.0, c as f32 / 40.0, 0.0), [0.0; 2]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use vms_vehicle::VehicleKind;

    fn check(mesh: &Mesh) {
        let count = (mesh.vertices.len() / STRIDE) as u32;
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
        assert!(mesh.indices.iter().all(|&i| i < count));
        for v in mesh.vertices.as_chunks::<STRIDE>().0 {
            assert!((Vec3::new(v[3], v[4], v[5]).length() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn geometry_is_finite_and_indexed() {
        check(&Library::new().mesh);
        check(&Parked::new(Body::of(VehicleKind::Sedan)).mesh);
        for (kind, b) in Body::all() {
            let car = Car::new(b, [0.4; 3]);
            check(&car.mesh);
            for v in car.mesh.vertices.as_chunks::<STRIDE>().0 {
                assert!(v[0] > b.tail - 0.2 && v[0] < b.nose + 0.2, "{kind:?} {v:?}");
                assert!(v[1].abs() < b.half_width() + 0.25, "{kind:?} {v:?}");
                assert!(v[2] > 0.08 && v[2] < b.height() + 0.08, "{kind:?} {v:?}");
                // Seats and dashboard stay below the skin; the cargo bed is open.
                let (x, y, z) = (v[0], v[1].abs(), v[2]);
                let belt = curve(b.belt, x) + 0.03;
                if v[10] == Kind::Cabin as u32 as f32 && z > belt && x > b.look[8][1].max(-4.0) {
                    let edge = curve(b.top, x) - curve(b.crown, x);
                    let (roof, base) = (curve(b.roof, x), curve(b.width, x) - curve(b.inset, x));
                    let side = ((y - roof) / (base - roof)).clamp(0.0, 1.0);
                    assert!(z < mix(edge, belt, side), "{kind:?} {x} {y} {z}");
                }
            }
        }
    }

    #[test]
    fn shoulders_stay_below_the_roof_and_bonnet_edges() {
        for (kind, b) in Body::all() {
            // The nose curls under on purpose; everywhere else an overlap would fold the skin.
            for k in 0..=400 {
                let x = mix(b.ends[0], 1.5, k as f32 / 400.0);
                let gap = curve(b.top, x) - curve(b.crown, x) - curve(b.belt, x) - 0.03;
                assert!(gap > 0.0, "{kind:?} {x} {gap}");
            }
        }
    }

    #[test]
    fn body_covers_the_tyres() {
        for (kind, b) in Body::all() {
            let rows = stations(b);
            let widest = |x: f32| {
                (0..rows.len() * 4 - 3)
                    .flat_map(|u| (0..90).map(move |v| (u, v)))
                    .map(|(u, v)| body_point(&rows, u as f32 / 4.0, v as f32 / 5.0).0)
                    .filter(|p| (p.x - x).abs() < 0.05)
                    .map(|p| p.y)
                    .fold(0.0, f32::max)
            };
            let tyre = 0.5 * b.track + 0.1125 * Body::tyre(b.listed.wheel_width_m);
            for axle in b.axle {
                assert!(widest(axle) > tyre, "{kind:?}: {} {tyre}", widest(axle));
            }
            assert!(b.arch > b.wheel_radius + 0.04);
            assert_eq!(
                b.look[0],
                [b.axle[0], b.axle[1], b.wheel_radius, b.arch],
                "{kind:?}"
            );
            assert_eq!(b.look[10][..2], [b.nose, b.tail], "{kind:?}");
        }
    }
}
