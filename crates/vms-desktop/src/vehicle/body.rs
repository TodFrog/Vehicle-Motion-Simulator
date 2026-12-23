//! Body of the 3D view. The mesh and the shader read the same record, so windows, lamps and wheel
//! openings stay aligned.
use super::{
    Vehicle,
    look::{Bed, Corners, Grille, HeadLamp, Look, TailLamp, edge},
};
use glam::{Vec3, vec3};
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
    pub shelf: bool,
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

/// Drawn for the reference electric CUV. Only its outer dimensions, wheelbase, track and wheels
/// follow the published figures; the shape is an original angular design without any marks, lamp
/// patterns or creases of the production car.
pub(super) const REFERENCE: Body = Body {
    axle: [1.2, -1.8],
    wheel_radius: 0.37055,
    arch: 0.432,
    track: 1.6425,
    tail: -2.59,
    nose: 2.065,
    ends: [-2.44, 1.90],
    round: [5.0, 4.6],
    middle: [0.72, 0.62],
    cuts: &[-2.38, -2.30, -2.22, -2.14],
    top: &[
        (-2.59, 1.035),
        (-2.46, 1.090),
        (-2.28, 1.255),
        (-2.05, 1.430),
        (-1.86, 1.515),
        (-1.4, 1.575),
        (-0.7, 1.603),
        (-0.1, 1.597),
        (0.28, 1.530),
        (0.70, 1.300),
        (1.08, 1.085),
        (1.24, 1.045),
        (1.5, 1.015),
        (1.88, 0.955),
        (2.065, 0.900),
    ],
    crown: &[
        (-2.59, 0.02),
        (-2.0, 0.035),
        (0.0, 0.035),
        (1.08, 0.022),
        (2.065, 0.022),
    ],
    belt: &[
        (-2.59, 0.965),
        (-2.3, 1.015),
        (-1.8, 1.010),
        (-0.5, 0.970),
        (0.5, 0.950),
        (1.2, 0.940),
        (1.7, 0.905),
        (2.065, 0.835),
    ],
    width: &[
        (-2.59, 0.890),
        (-2.3, 0.930),
        (-1.8, 0.955),
        (-1.1, 0.935),
        (-0.2, 0.930),
        (0.5, 0.934),
        (1.2, 0.955),
        (1.7, 0.935),
        (2.065, 0.890),
    ],
    inset: &[
        (-2.59, 0.11),
        (-1.2, 0.115),
        (0.4, 0.105),
        (1.1, 0.12),
        (2.065, 0.12),
    ],
    roof: &[
        (-2.59, 0.70),
        (-2.0, 0.640),
        (-1.0, 0.650),
        (0.2, 0.660),
        (1.08, 0.740),
        (1.4, 0.720),
        (2.065, 0.700),
    ],
    sill: &[
        (-2.59, 0.36),
        (-2.25, 0.27),
        (-1.8, 0.21),
        (1.2, 0.20),
        (1.8, 0.21),
        (2.065, 0.25),
    ],
    waist: &[(-1.5, 0.0), (-1.0, 0.050), (0.5, 0.050), (0.9, 0.0)],
    shift: &[
        (-2.59, 0.14),
        (-2.0, 0.07),
        (-1.0, 0.02),
        (0.2, -0.07),
        (1.08, -0.17),
        (1.4, -0.10),
        (1.7, -0.10),
        (2.065, -0.15),
    ],
    mirror: vec3(0.05, 0.010, 0.085),
    cabin: vec3(0.02, 0.0, 0.135),
    rows: &[-1.05],
    shelf: false,
    look: Look {
        side_window: [edge(0.95, 0.35), edge(-1.96, 0.75)],
        windscreen: [0.24, 1.075],
        rear_window: [-2.44, -1.97],
        dark_roof: [0.20, 1.045],
        centre_pillar: edge(-0.30, 0.08),
        rear_pillar: Some(edge(-1.37, 0.12)),
        rear_pillar_half_width: 0.036,
        front_door: 0.72,
        middle_door: Some(-0.30),
        rear_door: -1.36,
        door_bottom: 0.30,
        front_handle: -0.14,
        rear_handle: Some(-1.20),
        handle_height: 0.800,
        bonnet_end: 1.95,
        head_lamp: HeadLamp {
            height: 0.775,
            half_height: 0.024,
            inner: 0.40,
        },
        tail_lamp: TailLamp {
            height: 0.900,
            half_height: 0.026,
            upright: false,
        },
        tailgate: 0.60,
        grille: Grille {
            height: 0.375,
            half_height: 0.070,
            half_width: 0.56,
        },
        corners: Corners::SmoothLamps,
        bed: None,
        window_line: 1.00,
        sill: 0.315,
        cladding: 0.034,
        plate: 0.70,
    },
};

pub(super) const MINIVAN: Body = Body {
    axle: [1.2, -1.85],
    wheel_radius: 0.35,
    arch: 0.408,
    track: 1.70,
    tail: -2.96,
    nose: 2.14,
    ends: [-2.78, 1.84],
    round: [4.0, 2.7],
    middle: [0.76, 0.54],
    cuts: &[-2.72, -2.65, -2.57, -2.49],
    top: &[
        (-2.96, 1.10),
        (-2.84, 1.20),
        (-2.67, 1.57),
        (-2.52, 1.70),
        (-1.9, 1.755),
        (-1.0, 1.78),
        (-0.1, 1.765),
        (0.28, 1.69),
        (0.72, 1.41),
        (1.16, 1.135),
        (1.32, 1.085),
        (1.62, 1.005),
        (1.88, 0.90),
        (2.14, 0.77),
    ],
    crown: &[
        (-2.96, 0.03),
        (-2.2, 0.045),
        (0.0, 0.045),
        (1.16, 0.035),
        (2.14, 0.04),
    ],
    belt: &[
        (-2.96, 1.0),
        (-2.72, 1.06),
        (-1.85, 1.05),
        (-0.5, 1.0),
        (0.5, 0.985),
        (1.2, 0.965),
        (1.7, 0.86),
        (2.14, 0.70),
    ],
    width: &[
        (-2.96, 0.89),
        (-2.62, 0.955),
        (-1.85, 0.990),
        (-1.0, 0.968),
        (-0.2, 0.955),
        (0.5, 0.958),
        (1.2, 0.988),
        (1.7, 0.95),
        (2.14, 0.86),
    ],
    inset: &[
        (-2.96, 0.11),
        (-1.2, 0.11),
        (0.4, 0.11),
        (1.2, 0.15),
        (2.14, 0.18),
    ],
    roof: &[
        (-2.96, 0.72),
        (-2.52, 0.70),
        (-0.3, 0.70),
        (0.3, 0.70),
        (1.16, 0.74),
        (1.5, 0.66),
        (2.14, 0.58),
    ],
    sill: &[
        (-2.96, 0.32),
        (-2.62, 0.25),
        (-1.85, 0.20),
        (1.2, 0.185),
        (1.85, 0.19),
        (2.14, 0.22),
    ],
    waist: &[(-1.6, 0.0), (-0.9, 0.032), (0.4, 0.032), (0.95, 0.0)],
    shift: &[
        (-2.96, 0.19),
        (-2.42, 0.09),
        (-1.0, 0.0),
        (0.2, -0.07),
        (1.16, -0.24),
        (1.45, -0.19),
        (1.7, -0.22),
        (2.14, -0.38),
    ],
    mirror: vec3(0.05, 0.045, 0.14),
    cabin: vec3(0.10, 0.0, 0.20),
    rows: &[-0.98, -1.90],
    shelf: false,
    look: Look {
        side_window: [edge(0.98, 0.35), edge(-2.56, 0.28)],
        windscreen: [0.24, 1.165],
        rear_window: [-2.81, -2.58],
        dark_roof: [0.20, 1.21],
        centre_pillar: edge(-0.14, 0.05),
        rear_pillar: Some(edge(-1.32, 0.05)),
        rear_pillar_half_width: 0.034,
        front_door: 0.70,
        middle_door: Some(-0.14),
        rear_door: -1.32,
        door_bottom: 0.29,
        front_handle: 0.00,
        rear_handle: Some(-0.31),
        handle_height: 0.830,
        bonnet_end: 1.90,
        head_lamp: HeadLamp {
            height: 0.755,
            half_height: 0.046,
            inner: 0.46,
        },
        tail_lamp: TailLamp {
            height: 1.120,
            half_height: 0.150,
            upright: true,
        },
        tailgate: 0.56,
        grille: Grille {
            height: 0.450,
            half_height: 0.095,
            half_width: 0.60,
        },
        corners: Corners::Plain,
        bed: None,
        window_line: 1.02,
        sill: 0.265,
        cladding: 0.0,
        plate: 0.76,
    },
};

pub(super) const PICKUP: Body = Body {
    axle: [1.2, -2.25],
    wheel_radius: 0.39,
    arch: 0.462,
    track: 1.70,
    tail: -3.44,
    nose: 2.15,
    ends: [-3.32, 1.90],
    round: [5.0, 4.0],
    middle: [0.86, 0.80],
    cuts: &[-1.52, -1.47, -1.42, -1.37, -1.32, -1.26, -1.20],
    top: &[
        (-3.44, 1.215),
        (-1.60, 1.215),
        (-1.46, 1.235),
        (-1.30, 1.69),
        (-1.18, 1.80),
        (-0.6, 1.86),
        (-0.05, 1.845),
        (0.25, 1.77),
        (0.60, 1.51),
        (0.92, 1.265),
        (1.08, 1.225),
        (1.5, 1.195),
        (1.86, 1.15),
        (2.15, 1.06),
    ],
    crown: &[
        (-3.44, 0.012),
        (-1.5, 0.012),
        (-1.2, 0.04),
        (0.0, 0.045),
        (0.95, 0.035),
        (2.15, 0.04),
    ],
    belt: &[
        (-3.44, 1.155),
        (-1.3, 1.155),
        (-0.4, 1.135),
        (0.5, 1.12),
        (1.2, 1.115),
        (1.7, 1.075),
        (2.15, 0.98),
    ],
    width: &[
        (-3.44, 0.94),
        (-2.97, 0.975),
        (-2.25, 1.005),
        (-1.5, 0.965),
        (-0.2, 0.955),
        (0.5, 0.965),
        (1.2, 1.003),
        (1.75, 0.985),
        (2.15, 0.93),
    ],
    inset: &[
        (-3.44, 0.10),
        (-1.6, 0.10),
        (-1.2, 0.125),
        (0.4, 0.125),
        (1.1, 0.14),
        (2.15, 0.15),
    ],
    roof: &[
        (-3.44, 0.82),
        (-1.55, 0.83),
        (-1.25, 0.70),
        (0.2, 0.69),
        (0.92, 0.75),
        (1.3, 0.72),
        (2.15, 0.70),
    ],
    sill: &[
        (-3.44, 0.50),
        (-2.97, 0.43),
        (-2.25, 0.38),
        (1.2, 0.35),
        (1.8, 0.37),
        (2.15, 0.42),
    ],
    waist: &[(-2.0, 0.0), (-1.2, 0.035), (0.4, 0.035), (0.9, 0.0)],
    shift: &[
        (-3.44, 0.07),
        (-2.6, 0.0),
        (0.2, -0.06),
        (0.92, -0.17),
        (1.3, -0.12),
        (1.75, -0.12),
        (2.15, -0.18),
    ],
    mirror: vec3(-0.03, 0.055, 0.275),
    cabin: vec3(-0.03, 0.0, 0.33),
    rows: &[-0.84],
    shelf: false,
    look: Look {
        side_window: [edge(0.79, 0.35), edge(-1.14, 0.12)],
        windscreen: [0.20, 0.925],
        rear_window: [-1.41, -1.27],
        dark_roof: [0.16, 0.97],
        centre_pillar: edge(-0.27, 0.06),
        rear_pillar: None,
        rear_pillar_half_width: 0.012,
        front_door: 0.66,
        middle_door: Some(-0.27),
        rear_door: -1.18,
        door_bottom: 0.49,
        front_handle: -0.12,
        rear_handle: Some(-1.02),
        handle_height: 0.985,
        bonnet_end: 1.96,
        head_lamp: HeadLamp {
            height: 0.985,
            half_height: 0.062,
            inner: 0.60,
        },
        tail_lamp: TailLamp {
            height: 0.960,
            half_height: 0.150,
            upright: true,
        },
        tailgate: 0.66,
        grille: Grille {
            height: 0.830,
            half_height: 0.150,
            half_width: 0.58,
        },
        corners: Corners::Plain,
        bed: Some(Bed {
            start: -3.31,
            end: -1.60,
            half_width: 0.755,
            cab_gap: -1.50,
        }),
        window_line: 1.15,
        sill: 0.47,
        cladding: 0.030,
        plate: 0.80,
    },
};
