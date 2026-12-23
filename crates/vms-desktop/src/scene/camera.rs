//! The camera with its presets, its limits and the moves of the pointer.
use crate::vehicle::Body;
use glam::{Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI};
use vms_vehicle::Params;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Orbit,
    Side,
    Top,
    Chase,
}

/// Longest distance of the camera from the vehicle, m. A map needs a wider look around.
pub const FARTHEST: f32 = 60.0;
pub const FARTHEST_ON_MAP: f32 = 240.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera {
    pub azimuth: f32,
    pub elevation: f32,
    pub distance: f32,
    pub fov: f32,
    /// Look-at point relative to the car, in the heading frame when `follow_yaw`, otherwise in the world frame.
    pub target: Vec3,
    pub follow_yaw: bool,
}

impl Camera {
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.azimuth = (self.azimuth - dx * 0.0065).rem_euclid(2.0 * PI);
        self.elevation = (self.elevation + dy * 0.0055).clamp(0.015, FRAC_PI_2);
    }
    pub fn zoom(&mut self, scroll: f32, most: f32) {
        self.distance = (self.distance * (-scroll * 0.0016).exp()).clamp(2.8, most);
    }
    /// Moves the look-at point so the ground follows the pointer.
    pub fn pan(&mut self, dx: f32, dy: f32, height: f32) {
        let scale = 2.0 * self.distance * (self.fov * 0.5).tan() / height.max(1.0);
        let (s, c) = self.azimuth.sin_cos();
        let (right, ahead) = (vec2(-s, c), vec2(-c, -s));
        let step = right * (-dx * scale) + ahead * (dy * scale / self.elevation.sin().max(0.25));
        let moved = (self.target.truncate() + step).clamp_length_max(30.0);
        self.target = moved.extend(self.target.z);
    }
}

pub struct Row {
    pub id: View,
    /// Value of `--view`.
    pub arg: &'static str,
    /// On the button in the picture.
    pub title: &'static str,
    /// For the sedan, see `Framing`.
    camera: Camera,
}

/// In the order of the buttons. A new view is a `View` and a row.
pub const VIEWS: [Row; 4] = [
    Row {
        id: View::Orbit,
        arg: "orbit",
        title: "사선",
        camera: Camera {
            azimuth: -0.95,
            elevation: 0.145,
            distance: 7.4,
            fov: 0.47,
            target: vec3(0.50, 0.0, 0.76),
            follow_yaw: false,
        },
    },
    Row {
        id: View::Side,
        arg: "side",
        title: "측면",
        camera: Camera {
            azimuth: -FRAC_PI_2,
            elevation: 0.055,
            distance: 11.0,
            fov: 0.35,
            target: vec3(0.3, 0.0, 0.62),
            follow_yaw: false,
        },
    },
    Row {
        id: View::Top,
        arg: "top",
        title: "위쪽",
        camera: Camera {
            azimuth: -FRAC_PI_2,
            elevation: FRAC_PI_2,
            distance: 15.0,
            fov: 0.42,
            target: vec3(0.6, 0.0, 0.0),
            follow_yaw: false,
        },
    },
    Row {
        id: View::Chase,
        arg: "chase",
        title: "추적",
        camera: Camera {
            azimuth: PI,
            elevation: 0.20,
            distance: 7.6,
            fov: 0.62,
            target: vec3(0.9, 0.0, 0.75),
            follow_yaw: true,
        },
    },
];

/// Moves and scales the camera presets, which were tuned on the sedan, to another vehicle.
#[derive(Clone, Copy, PartialEq)]
pub struct Framing {
    pub size: f32,
    middle: f32,
    height: f32,
}

impl Framing {
    pub fn new(params: &Params) -> Self {
        let b = Body::for_params(params);
        let (front, rear) = (params.a_m as f32, -params.b_m as f32);
        let (nose, tail) = (b.fit(b.nose, front, rear), b.fit(b.tail, front, rear));
        Self {
            size: ((nose - tail) / 4.72).max(b.height() / 1.6),
            middle: 0.5 * (nose + tail) + 0.28,
            height: b.height() / 1.45,
        }
    }
    pub fn target(&self, at: Vec3) -> Vec3 {
        vec3(at.x + self.middle, at.y, at.z * self.height)
    }
}

impl View {
    pub fn camera(self, framing: Framing) -> Camera {
        let mut camera = self.preset();
        camera.target = framing.target(camera.target);
        camera.distance *= framing.size;
        camera
    }
    pub fn preset(self) -> Camera {
        let row = VIEWS.iter().find(|row| row.id == self);
        row.expect("every view has a row").camera
    }
}
