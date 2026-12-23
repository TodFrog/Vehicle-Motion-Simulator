//! Camera and vehicle state to renderer matrices.
use super::gpu::{ACTORS, Frame, MODELS};
use super::{
    body::Body,
    mesh::{CHUNK, WHEEL_RADIUS},
    road::{LIP, SKIRT},
    surface::Divide,
};
use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec3, vec4};
use std::f32::consts::{FRAC_PI_2, PI};

/// Vehicle placement in the 14-DOF model's coordinates.
#[derive(Clone, Copy)]
pub struct Pose {
    pub body: &'static Body,
    /// Tyre width relative to the wheel mesh.
    pub tyre: f32,
    /// Open proving ground instead of the straight road.
    pub open: bool,
    /// Highest point of the road surface with its bumps, which the camera must stay above.
    pub highest: f32,
    /// First and last x, right and left edge of the uneven road.
    pub area: [f32; 4],
    /// Half width of the slope between the two road sides, or zero without an uneven road.
    pub blend: f32,
    pub x: f32,
    pub y: f32,
    pub heave: f32,
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub wheel_z: [f32; 4],
    pub wheel_angle: [f32; 4],
    /// Per wheel: front left, front right, rear left, rear right.
    pub steer: [f32; 4],
    pub front_axle: f32,
    pub rear_axle: f32,
    pub track: f32,
    pub cg_height: f32,
    pub wheel_radius: f32,
    /// Start, length, height, right edge and left edge.
    pub bump: [f32; 5],
}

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

pub fn frame(pose: &Pose, camera: &Camera, aspect: f32) -> Frame {
    let heading =
        Mat4::from_translation(vec3(pose.x, pose.y, 0.0)) * Mat4::from_rotation_z(pose.yaw);
    let base = if camera.follow_yaw {
        heading
    } else {
        Mat4::from_translation(vec3(pose.x, pose.y, 0.0))
    };
    let (sa, ca) = camera.azimuth.sin_cos();
    let (se, ce) = camera.elevation.sin_cos();
    let back = base.transform_vector3(vec3(ce * ca, ce * sa, se));
    let target = base.transform_point3(camera.target);
    let mut eye = target + back * camera.distance;
    eye.z = eye.z.max(0.12 + pose.highest);
    let forward = (target - eye).normalize();
    // The azimuth defines the horizon, so looking straight down stays well defined.
    let right = base.transform_vector3(vec3(-sa, ca, 0.0));
    let up = right.cross(forward);
    let tangent = (camera.fov * 0.5).tan();
    let view_proj = Mat4::perspective_infinite_reverse_rh(camera.fov, aspect, 0.08)
        * Mat4::look_to_rh(eye, forward, up);

    let sun = vec3(-0.42, -0.56, 0.92).normalize();
    let light = |center: Vec3, half: f32| {
        let view = Mat4::look_at_rh(center + sun * 90.0, center, Vec3::Y);
        // Whole-texel steps keep shadow edges still while the car moves.
        let texel = 2.0 * half / 2048.0;
        let c = view.transform_point3(Vec3::ZERO);
        let snap = vec3(
            (c.x / texel).round() * texel - c.x,
            (c.y / texel).round() * texel - c.y,
            0.0,
        );
        Mat4::orthographic_rh(-half, half, -half, half, 1.0, 200.0)
            * Mat4::from_translation(snap)
            * view
    };
    let ahead = vec2(forward.x, forward.y).normalize_or_zero() * 52.0;
    let middle = vec3(eye.x + ahead.x, eye.y + ahead.y, 0.0);

    let spin = Mat4::from_rotation_z(pose.yaw)
        * Mat4::from_rotation_y(pose.pitch)
        * Mat4::from_rotation_x(pose.roll);
    let mut model = [Mat4::IDENTITY; MODELS];
    model[1] = Mat4::from_translation(vec3(pose.x, pose.y, pose.cg_height + pose.heave))
        * spin
        * Mat4::from_translation(vec3(0.0, 0.0, -pose.cg_height));
    let drop = pose.cg_height - pose.wheel_radius;
    let scale = pose.wheel_radius / WHEEL_RADIUS;
    for k in 0..4 {
        let axle = if k < 2 {
            pose.front_axle
        } else {
            pose.rear_axle
        };
        let left = k % 2 == 0;
        let y = if left { 0.5 } else { -0.5 } * pose.track;
        // Wheel centres move with the body in plan and by their own travel vertically.
        let hub = heading
            * Mat4::from_translation(vec3(
                axle - drop * pose.pitch,
                y + drop * pose.roll,
                pose.wheel_radius + pose.wheel_z[k],
            ))
            * Mat4::from_rotation_x(pose.roll)
            * Mat4::from_rotation_z(pose.steer[k]);
        let size = Mat4::from_scale(vec3(scale, pose.tyre, scale));
        // The wheel mesh faces left; the right side is turned around.
        let (face, mirror) = if left {
            (Mat4::IDENTITY, Mat4::IDENTITY)
        } else {
            (
                Mat4::from_rotation_z(PI),
                Mat4::from_scale(vec3(1.0, -1.0, 1.0)),
            )
        };
        model[2 + k] =
            hub * Mat4::from_rotation_y(pose.wheel_angle[k].rem_euclid(2.0 * PI)) * face * size;
        model[6 + k] = hub * mirror * size;
    }
    let first = (eye.x / CHUNK - 0.5).floor() - 1.0;
    for k in 0..4 {
        model[10 + k] = Mat4::from_translation(vec3((first + k as f32) * CHUNK, 0.0, 0.0));
    }

    Frame {
        view_proj,
        light: [
            light(
                vec3(
                    pose.x + 0.5 * (pose.front_axle + pose.rear_axle),
                    pose.y,
                    0.5,
                ),
                3.6,
            ),
            light(middle, 72.0),
        ],
        eye,
        right: right * tangent * aspect,
        up: up * tangent,
        forward,
        sun,
        bump: vec4(
            pose.bump[0],
            pose.bump[1].max(1e-3),
            pose.bump[2],
            f32::from(u8::from(pose.open)),
        ),
        bump_y: vec4(pose.bump[3], pose.bump[4], pose.track, 0.0),
        car: vec4(pose.x, pose.y, pose.yaw.cos(), pose.yaw.sin()),
        fit: Vec4::new(
            pose.front_axle,
            pose.rear_axle,
            pose.track / pose.body.track,
            pose.wheel_radius - pose.body.wheel_radius,
        ),
        model,
        look: pose.body.look,
        area: Vec4::from(pose.area),
        road: vec4(pose.blend, SKIRT, LIP, 0.0),
        weather: Vec4::ZERO,
        cover: [Vec4::ZERO; 2],
        divide: Vec4::ZERO,
        middle: [0.0; Divide::LEN],
        paint: Vec4::ZERO,
        lower: {
            let (low, high) = boxes(pose)[0];
            vec4(low.x, high.x, high.y, high.z)
        },
        upper: {
            let (low, high) = boxes(pose)[1];
            vec4(low.x, high.x, high.y, high.z)
        },
        other: [Vec4::ZERO; ACTORS],
        extent: [Vec4::ZERO; ACTORS],
        sensor: Vec4::ZERO,
        sweep: Vec4::ZERO,
    }
}

/// Lower body and cabin in the frame of the vehicle.
fn boxes(pose: &Pose) -> [(Vec3, Vec3); 2] {
    let b = pose.body;
    let fit = |x| b.fit(x, pose.front_axle, pose.rear_axle);
    let lift = pose.wheel_radius - b.wheel_radius;
    let half = b.half_width() * pose.track / b.track;
    let [rear, front] = b.cabin_span();
    [
        (
            vec3(fit(b.tail), -half, 0.0),
            vec3(fit(b.nose), half, b.belt_height() + lift),
        ),
        // The windscreen leans, so the upper box stops short of the cowl.
        (
            vec3(fit(rear), -0.8 * half, 0.5),
            vec3(fit(front - 0.3), 0.8 * half, b.height() + lift),
        ),
    ]
}

/// Whether the view ray through `at` meets the vehicle. `at` runs from -1 to 1, right and up.
pub fn hit(pose: &Pose, frame: &Frame, at: Vec2) -> bool {
    let inverse = frame.model[1].inverse();
    let eye = inverse.transform_point3(frame.eye);
    let ray = inverse.transform_vector3(frame.forward + frame.right * at.x + frame.up * at.y);
    boxes(pose).into_iter().any(|(low, high)| {
        let (a, c) = ((low - eye) / ray, (high - eye) / ray);
        let (near, far) = (a.min(c).max_element(), a.max(c).min_element());
        far >= near.max(0.0)
    })
}
