//! Parts that every picture shares.
use super::{
    Kind, Mesh, mat,
    scenery::chunk,
    wheel::{caliper, wheel},
};
use glam::vec3;
use std::ops::Range;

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
