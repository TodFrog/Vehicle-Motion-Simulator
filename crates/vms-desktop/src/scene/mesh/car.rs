//! Whole vehicles: the body of a driven one and the simpler standing one.
use super::{
    Kind, Mesh, STRIDE,
    fittings::{arches, fittings},
    mat,
    skin::{shell, stations},
    wheel::simple_wheel,
};
use crate::scene::body::Body;
use glam::vec3;
use std::ops::Range;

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
