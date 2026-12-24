//! Solid parts on the skin: wheel openings, mirrors, cargo bed, spoilers and rails.
use super::{
    Kind, Mat, Mesh,
    cabin::cabin,
    mat, mix,
    skin::{Stations, body_point, curve},
};
use crate::vehicle::{Bed, Body};
use glam::{Vec3, vec3};
use std::f32::consts::{PI, TAU};

/// Lips and liners of the wheel openings.
pub(super) fn arches(m: &mut Mesh, b: &Body, rows: &Stations, lip: Mat, steps: usize) {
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

pub(super) fn fittings(m: &mut Mesh, b: &Body, rows: &Stations, paint: [f32; 3]) {
    let trim = mat([0.012, 0.013, 0.015], 0.45, 0.0, Kind::Fitting);
    let painted = mat(paint, 0.32, 0.84, Kind::Paint);
    // Vehicles with cladding get dark arch lips.
    arches(
        m,
        b,
        rows,
        if b.look.cladding > 0.0 { trim } else { painted },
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
    if let Some(bed) = &b.look.bed {
        cargo_bed(m, b, bed, trim, bright);
    }
    if b.spoiler {
        spoiler(m, b, painted);
    }
    if b.rails {
        rails(m, b, bright);
    }
    if b.wing {
        wing(m, b, trim);
    }
}

/// Height of the roof edge above the road.
fn height(b: &Body, x: f32) -> f32 {
    curve(b.top, x) - curve(b.crown, x)
}

/// Open cargo bed inside the hole that the shader cuts into the shell, with side steps and bumpers.
fn cargo_bed(m: &mut Mesh, b: &Body, bed: &Bed, trim: Mat, bright: Mat) {
    let (x0, x1, y1) = (bed.start, bed.end, bed.half_width);
    let liner = mat([0.030, 0.031, 0.034], 0.75, 0.0, Kind::Cabin);
    let (rail, floor) = (height(b, 0.5 * (x0 + x1)) - 0.004, 0.80);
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
}

/// Roof spoiler above the rear window.
fn spoiler(m: &mut Mesh, b: &Body, painted: Mat) {
    let rear = b.look.rear_window[1];
    let half = curve(b.roof, rear) - 0.01;
    let z = height(b, rear + 0.12) - 0.006;
    m.rounded(vec3(0.115, half, 0.018), 0.016, painted, 14, |p| {
        vec3(
            rear + 0.02 + p.x + 0.07 * (p.y / half).powi(4),
            p.y,
            z + p.z + 0.16 * p.x + 0.035 * (1.0 - (p.y / half).powi(2)),
        )
    });
}

/// Roof rails.
fn rails(m: &mut Mesh, b: &Body, bright: Mat) {
    let rear = b.look.rear_window[1];
    for s in [-1.0f32, 1.0] {
        let (front, back) = (-0.05, rear + 0.32);
        let at = |t: f32| {
            let x = mix(front, back, t);
            let lift = 0.045 * (1.0 - (2.0 * t - 1.0).powi(8));
            vec3(
                x,
                s * (curve(b.roof, x) - 0.035),
                height(b, x) + 0.004 + lift,
            )
        };
        m.grid(33, 10, true, s > 0.0, bright, |r, c| {
            let (sn, cs) = (c as f32 / 10.0 * TAU).sin_cos();
            let p = at(r as f32 / 32.0);
            (p + vec3(0.0, s * 0.015 * cs, 0.013 * sn), [0.0; 2])
        });
    }
}

/// Low rear wing on two stands.
fn wing(m: &mut Mesh, b: &Body, trim: Mat) {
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
