//! Painted skin of a body: a B-spline surface through cross-sections from tail to nose.
use super::{Kind, Mesh, STRIDE, mat, mix};
use crate::scene::body::Body;
use glam::{Vec3, vec2, vec3};
use std::f32::consts::PI;

/// Monotone cubic interpolation of (position, value) keys.
pub(super) fn curve(keys: &[(f32, f32)], x: f32) -> f32 {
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

pub(super) const RIBS: usize = 19;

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
pub(super) fn stations(b: &Body) -> Vec<(f32, [Vec3; RIBS])> {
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
pub(super) fn body_point(rows: &[(f32, [Vec3; RIBS])], u: f32, v: f32) -> (Vec3, f32) {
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
pub(super) fn shell(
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
