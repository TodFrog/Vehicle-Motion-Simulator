//! Fits a generic body and its wheels to the outer size of another vehicle.
//!
//! The traffic model and the sensors know only a box, so the drawn body has to fill the same box.
//! The simulated vehicle never comes through here.
use super::{
    Actor,
    body::Body,
    mesh::{Car, STRIDE, WHEEL_RADIUS},
    uniforms::{Frame, MODELS},
};
use glam::{Mat4, Vec4, vec3, vec4};
use std::{
    f32::consts::{PI, TAU},
    sync::OnceLock,
};
use vms_vehicle::VehicleKind;

/// Outermost drawn points of a body in its own frame. Mirrors are left out, as in a listed width.
#[derive(Clone, Copy, Debug)]
struct Bounds {
    tail: f32,
    nose: f32,
    half_width: f32,
    top: f32,
}

/// Whether a point belongs to a door mirror, which stands out beside the body.
fn is_mirror(b: &Body, p: [f32; 3]) -> bool {
    let near = |v: f32, at: f32, room: f32| (v - at).abs() < room;
    p[1].abs() > 0.78 + b.mirror.y
        && near(p[0], 0.60 + b.mirror.x, 0.16)
        && near(p[2], 0.94 + b.mirror.z, 0.10)
}

fn bounds(kind: VehicleKind) -> Bounds {
    static ALL: [OnceLock<Bounds>; VehicleKind::ALL.len()] =
        [const { OnceLock::new() }; VehicleKind::ALL.len()];
    *ALL[kind as usize].get_or_init(|| {
        let b = Body::of(kind);
        let car = Car::new(b, [0.0; 3]);
        // The shell comes first, and only fittings can be mirrors.
        let shell = &car.mesh.indices[car.shell.start as usize..car.shell.end as usize];
        let shell = shell.iter().max().map_or(0, |k| *k as usize + 1);
        let mut out = Bounds {
            tail: f32::INFINITY,
            nose: f32::NEG_INFINITY,
            half_width: 0.0,
            top: 0.0,
        };
        for (k, v) in car.mesh.vertices.as_chunks::<STRIDE>().0.iter().enumerate() {
            if k >= shell && is_mirror(b, [v[0], v[1], v[2]]) {
                continue;
            }
            out.tail = out.tail.min(v[0]);
            out.nose = out.nose.max(v[0]);
            out.half_width = out.half_width.max(v[1].abs());
            out.top = out.top.max(v[2]);
        }
        out
    })
}

/// How far the wheelbase may be stretched before the whole body is stretched instead.
const STRETCH: [f32; 2] = [0.7, 1.8];

/// Body and wheels of one vehicle.
pub struct Fit {
    /// Front and rear axle in the body's frame, after the wheelbase was changed.
    pub axle: [f32; 2],
    /// Middle of the body along x in the same frame.
    pub middle: f32,
    /// Scale along, across and up.
    pub scale: [f32; 3],
    pub radius: f32,
}

impl Fit {
    /// Height sets the scale and the wheelbase takes up the length, so the nose, the tail and the
    /// wheel openings keep their proportions for all but extreme sizes.
    pub fn new(kind: VehicleKind, [length, width, height]: [f32; 3]) -> Self {
        let (body, b) = (Body::of(kind), bounds(kind));
        let [front, rear] = body.axle;
        let up = height / b.top;
        let base = front - rear;
        let ends = (b.nose - b.tail) - base;
        let stretch = ((length / up - ends) / base).clamp(STRETCH[0], STRETCH[1]);
        let along = length / (ends + stretch * base);
        let moved = front - stretch * base;
        Self {
            axle: [front, moved],
            middle: 0.5 * (b.nose + b.tail + moved - rear),
            scale: [along, 0.5 * width / b.half_width, up],
            // Round wheels that fit into the openings in both directions
            radius: body.wheel_radius * along.min(up),
        }
    }
}

/// Globals that draw `actor` in the scene of `frame`.
pub fn frame(actor: &Actor, frame: &Frame) -> Frame {
    let body = Body::of(actor.kind);
    let fit = Fit::new(actor.kind, actor.size_m.map(|v| v as f32));
    let [sx, sy, sz] = fit.scale;
    let [x, y, z] = actor.position_m;
    let (sin, cos) = actor.yaw_rad.sin_cos();
    let ground = Mat4::from_translation(vec3(x as f32, y as f32, z as f32))
        * Mat4::from_rotation_z(actor.yaw_rad as f32);
    let mut model = [Mat4::IDENTITY; MODELS];
    model[1] = ground
        * Mat4::from_scale(vec3(sx, sy, sz))
        * Mat4::from_translation(vec3(-fit.middle, 0.0, 0.0));
    // The wheels turn by the distance driven.
    let turned = (x * cos + y * sin) / f64::from(fit.radius);
    let turned = turned.rem_euclid(f64::from(TAU)) as f32;
    let round = fit.radius / WHEEL_RADIUS;
    let size = Mat4::from_scale(vec3(
        round,
        Body::tyre(actor.kind.size().wheel_width_m) * sy,
        round,
    ));
    for k in 0..4 {
        let left = k % 2 == 0;
        let side = if left { 0.5 } else { -0.5 } * body.track * sy;
        let at = sx * (fit.axle[k / 2] - fit.middle);
        let hub = ground * Mat4::from_translation(vec3(at, side, fit.radius));
        // The wheel mesh faces left, as in `pose::frame`.
        let (face, mirror) = if left {
            (Mat4::IDENTITY, Mat4::IDENTITY)
        } else {
            (
                Mat4::from_rotation_z(PI),
                Mat4::from_scale(vec3(1.0, -1.0, 1.0)),
            )
        };
        model[2 + k] = hub * Mat4::from_rotation_y(turned) * face * size;
        model[6 + k] = hub * mirror * size;
    }
    let mut own = frame.clone();
    own.model = model;
    own.look = body.look;
    own.fit = vec4(fit.axle[0], fit.axle[1], 1.0, 0.0);
    own.car = vec4(x as f32, y as f32, cos as f32, sin as f32);
    // Unequal scales need corrected normals, see `place` in the shader.
    own.sweep.w = 1.0;
    own
}

/// Position with heading, then the box, as `Frame::other` and `Frame::extent` hold them.
pub fn outline(actor: &Actor) -> [Vec4; 2] {
    let [x, y, z] = actor.position_m.map(|v| v as f32);
    let [length, width, height] = actor.size_m.map(|v| v as f32);
    let (sin, cos) = (actor.yaw_rad as f32).sin_cos();
    [
        vec4(x, y, cos, sin),
        vec4(0.5 * length, 0.5 * width, height, z),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::{mesh::Library, uniforms::Frame};
    use super::*;
    use glam::Vec3;

    /// Vertices of one part as the shader places them, relative to the box.
    fn points(own: &Frame, actor: &Actor, mesh: &[f32], slot: usize) -> Vec<Vec3> {
        let body = Body::of(actor.kind);
        let place = Mat4::from_translation(Vec3::from(actor.position_m.map(|v| v as f32)))
            * Mat4::from_rotation_z(actor.yaw_rad as f32);
        let back = place.inverse() * own.model[slot];
        mesh.as_chunks::<STRIDE>()
            .0
            .iter()
            .map(|v| {
                let x = if slot == 1 {
                    body.fit(v[0], own.fit.x, own.fit.y)
                } else {
                    v[0]
                };
                back.transform_point3(vec3(x, v[1], v[2]))
            })
            .collect()
    }

    /// Length, width, height; `None` is the listed size of the kind.
    pub const SIZES: [Option<[f64; 3]>; 11] = [
        None,
        // Smallest and largest box the traffic model accepts
        Some([0.3, 0.2, 0.3]),
        Some([30.0, 5.0, 5.0]),
        Some([12.0, 2.55, 3.2]),
        Some([12.0, 2.55, 2.9]),
        Some([18.0, 2.5, 4.0]),
        Some([4.4, 1.9, 1.05]),
        Some([12.0, 2.5, 1.0]),
        Some([2.5, 1.5, 1.9]),
        Some([1.5, 0.8, 2.2]),
        Some([5.4, 2.1, 1.9]),
    ];

    #[test]
    fn body_and_wheels_fill_the_given_box_for_every_kind() {
        let blank = super::super::tests::blank_frame();
        let library = Library::new();
        let used = &library.mesh.indices[library.wheel.start as usize..library.wheel.end as usize];
        let wheel = (*used.iter().max().unwrap() as usize + 1) * STRIDE;
        for kind in VehicleKind::ALL {
            let body = Body::of(kind);
            let car = Car::new(body, [0.0; 3]);
            let raw = car.mesh.vertices.as_chunks::<STRIDE>().0;
            for size in SIZES {
                let listed = kind.size();
                let size_m = size.unwrap_or([listed.length_m, listed.width_m, listed.height_m]);
                let actor = Actor {
                    kind,
                    position_m: [30.0, -4.0, 0.25],
                    yaw_rad: 0.7,
                    size_m,
                };
                let own = frame(&actor, &blank);
                let half = Vec3::from(size_m.map(|v| 0.5 * v as f32));
                let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
                for (p, v) in points(&own, &actor, &car.mesh.vertices, 1).iter().zip(raw) {
                    if !is_mirror(body, [v[0], v[1], v[2]]) {
                        low = low.min(*p);
                        high = high.max(*p);
                    }
                }
                let name = format!("{kind:?} {size_m:?}: {low} {high}");
                assert!((low.x + half.x).abs() < 1e-3, "{name}");
                assert!((high.x - half.x).abs() < 1e-3, "{name}");
                assert!((low.y + half.y).abs() < 1e-3, "{name}");
                assert!((high.y - half.y).abs() < 1e-3, "{name}");
                assert!(
                    (high.z - 2.0 * half.z).abs() < 1e-3 && low.z > 0.0,
                    "{name}"
                );
                for slot in 2..6 {
                    let p = points(&own, &actor, &library.mesh.vertices[..wheel], slot);
                    let low = p.iter().fold(Vec3::INFINITY, |a, b| a.min(*b));
                    let high = p.iter().fold(Vec3::NEG_INFINITY, |a, b| a.max(*b));
                    let name = format!("{kind:?} {size_m:?} wheel {slot}: {low} {high}");
                    // The mesh is a polygon, so its lowest corner may stay just above the road.
                    assert!(low.z > -1e-3 && low.z < 0.01 * high.z, "{name}");
                    assert!(low.x > -half.x && high.x < half.x, "{name}");
                    assert!(low.y > -half.y - 1e-3 && high.y < half.y + 1e-3, "{name}");
                    assert!(
                        ((high.x - low.x) / (high.z - low.z) - 1.0).abs() < 0.02,
                        "{name}"
                    );
                }
            }
        }
    }

    #[test]
    fn mirrors_are_the_only_parts_outside_and_are_found_for_every_kind() {
        for kind in VehicleKind::ALL {
            let body = Body::of(kind);
            let b = bounds(kind);
            let car = Car::new(body, [0.0; 3]);
            let outside = car.mesh.vertices.as_chunks::<STRIDE>().0;
            let outside = outside.iter().filter(|v| v[1].abs() > b.half_width + 1e-4);
            assert!(outside.clone().count() > 50, "{kind:?}");
            // The recorded shape and the drawn one agree closely.
            assert!(
                (b.half_width - body.half_width()).abs() < 0.03,
                "{kind:?} {b:?}"
            );
            assert!((b.top - body.height()).abs() < 0.09, "{kind:?} {b:?}");
        }
    }
}
