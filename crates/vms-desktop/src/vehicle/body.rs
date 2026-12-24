//! Body of the 3D view. The mesh and the shader read the same record, so windows, lamps and wheel
//! openings stay aligned.
use super::{Look, Vehicle};
use glam::Vec3;
use vms_vehicle::{Params, VehicleKind};

type Keys = &'static [(f32, f32)];

/// Lengths in metres with x forward from an origin 1.2 m behind the front axle and z above the road.
pub struct Body {
    /// Front and rear axle positions.
    pub axle: [f32; 2],
    pub wheel_radius: f32,
    /// Radius of the wheel openings.
    pub arch: f32,
    pub track: f32,
    pub tail: f32,
    pub nose: f32,
    /// Where the rounded tail and nose start.
    pub ends: [f32; 2],
    /// Superellipse powers of the tail and nose. Larger values give a flatter face.
    pub round: [f32; 2],
    /// Heights at which the tail and nose close.
    pub middle: [f32; 2],
    /// Extra cross-sections where the outline turns quickly.
    pub cuts: &'static [f32],
    pub top: Keys,
    pub crown: Keys,
    pub belt: Keys,
    pub width: Keys,
    pub inset: Keys,
    pub roof: Keys,
    pub sill: Keys,
    pub waist: Keys,
    pub shift: Keys,
    /// Mirror offset from the sedan's.
    pub mirror: Vec3,
    /// Cabin offset from the sedan's, and the seat rows behind the front seats.
    pub cabin: Vec3,
    pub rows: &'static [f32],
    /// Shelf behind the rear seats of a separate boot.
    pub shelf: bool,
    /// Spoiler above the rear window.
    pub spoiler: bool,
    /// Roof rails.
    pub rails: bool,
    /// Rear wing on the boot.
    pub wing: bool,
    pub look: Look,
}

impl Body {
    pub fn of(kind: VehicleKind) -> &'static Self {
        &Vehicle::of(kind).body
    }
    /// Body of the simulated vehicle.
    pub fn for_params(params: &Params) -> &'static Self {
        &Vehicle::for_params(params).body
    }
    fn peak(keys: Keys) -> f32 {
        keys.iter().map(|k| k.1).fold(0.0, f32::max)
    }
    #[cfg(test)]
    pub fn length(&self) -> f32 {
        self.nose - self.tail
    }
    pub fn height(&self) -> f32 {
        Self::peak(self.top)
    }
    /// Tyre width relative to the wheel mesh.
    pub fn tyre(width_m: f64) -> f32 {
        width_m as f32 / 0.225
    }
    pub fn half_width(&self) -> f32 {
        Self::peak(self.width)
    }
    pub fn belt_height(&self) -> f32 {
        Self::peak(self.belt)
    }
    /// Reference x to the x of a vehicle with these axle positions, as in `stretched` of the shader.
    pub fn fit(&self, x: f32, front: f32, rear: f32) -> f32 {
        let [f, r] = self.axle;
        if x > f {
            x + front - f
        } else if x < r {
            x + rear - r
        } else {
            rear + (front - rear) * (x - r) / (f - r)
        }
    }
    /// `Globals.style` of the shader.
    pub fn style(&self) -> [[f32; 4]; Look::ROWS] {
        self.look.rows(self)
    }
    /// First and last x of the closed cabin.
    pub fn cabin_span(&self) -> [f32; 2] {
        [self.look.rear_window[0], self.look.windscreen[1]]
    }
}
