//! What the shader reads for every picture, and the numbers that it repeats by hand. The tests
//! compare both.
use super::surface::Divide;
use crate::vehicle::Look;
use glam::{Mat4, Vec3, Vec4};
use std::ops::Range;

/// Width and height of a shadow map.
pub const SHADOW_SIZE: u32 = 2048;
/// Model slots: 0 identity, 1 body, 2-5 wheels, 6-9 calipers, 10-13 scenery.
pub const MODELS: usize = 14;
pub const CHUNKS: Range<u32> = 10..14;
/// Vehicles besides the simulated one.
pub const ACTORS: usize = 4;
/// Triangles of the sensor area and its origin, as in `vs_sensor`.
pub const SENSOR_VERTICES: u32 = 64 * 3 + 6;
/// Quads across the road, as in `vs_road`.
pub const ROAD_VERTICES: u32 = 17 * 6;

/// CPU copy of `Globals` in `shader/globals.wgsl`, in the same order.
#[derive(Clone, PartialEq)]
pub struct Frame {
    pub view_proj: Mat4,
    pub light: [Mat4; 2],
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub sun: Vec3,
    pub bump: Vec4,
    pub bump_y: Vec4,
    pub car: Vec4,
    pub fit: Vec4,
    pub model: [Mat4; MODELS],
    /// Windows, lamps and trim of the body, from `Body::style`.
    pub style: [[f32; 4]; Look::ROWS],
    pub area: Vec4,
    pub road: Vec4,
    /// Overcast, rain, snowfall, time.
    pub weather: Vec4,
    /// Left and right: weights of water, snow and ice.
    pub cover: [Vec4; 2],
    pub divide: Vec4,
    pub middle: [f32; Divide::LEN],
    pub paint: Vec4,
    /// Boxes around the car: rear, front, half width, height.
    pub lower: Vec4,
    pub upper: Vec4,
    pub other: [Vec4; ACTORS],
    pub extent: [Vec4; ACTORS],
    /// Origin and range, then yaw, half angle and height of the drawn area.
    pub sensor: Vec4,
    pub sweep: Vec4,
}

impl Frame {
    pub const LEN: usize =
        16 * (3 + MODELS) + 4 * (11 + Look::ROWS) + 4 * (9 + 2 * ACTORS) + Divide::LEN;
    pub fn floats(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(Self::LEN);
        out.extend(self.view_proj.to_cols_array());
        self.light
            .iter()
            .for_each(|m| out.extend(m.to_cols_array()));
        [self.eye, self.right, self.up, self.forward, self.sun]
            .iter()
            .for_each(|v| out.extend(v.extend(0.0).to_array()));
        [self.bump, self.bump_y, self.car, self.fit]
            .iter()
            .for_each(|v| out.extend(v.to_array()));
        self.model
            .iter()
            .for_each(|m| out.extend(m.to_cols_array()));
        out.extend(self.style.as_flattened());
        out.extend(self.area.to_array());
        out.extend(self.road.to_array());
        let mut add = |v: &[Vec4]| v.iter().for_each(|v| out.extend(v.to_array()));
        add(&[self.weather, self.cover[0], self.cover[1], self.divide]);
        out.extend(self.middle);
        let mut add = |v: &[Vec4]| v.iter().for_each(|v| out.extend(v.to_array()));
        add(&[self.paint, self.lower, self.upper]);
        add(&self.other);
        add(&self.extent);
        add(&[self.sensor, self.sweep]);
        out
    }
}

#[cfg(test)]
mod tests;
