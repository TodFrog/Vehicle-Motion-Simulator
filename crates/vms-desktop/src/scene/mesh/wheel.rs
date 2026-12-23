//! Wheels, tyres and brakes.
use super::{Kind, Mesh, mat, mix};
use glam::{Vec3, vec2, vec3};
use std::f32::consts::{PI, TAU};

/// Radius of the wheel mesh, which is scaled to each vehicle.
pub const WHEEL_RADIUS: f32 = 0.32;

/// Wheel with few triangles, its outer face towards +y.
pub(super) fn simple_wheel(m: &mut Mesh) {
    let rubber = mat([0.017, 0.017, 0.018], 0.82, 0.0, Kind::Wheel);
    let alloy = mat([0.42, 0.43, 0.45], 0.36, 0.85, Kind::Wheel);
    let gloss = mat([0.035, 0.037, 0.042], 0.28, 0.6, Kind::Wheel);
    let r = WHEEL_RADIUS;
    m.revolve(
        &[
            vec2(0.236, -0.10),
            vec2(0.30, -0.1125),
            vec2(r, -0.085),
            vec2(r, 0.085),
            vec2(0.30, 0.1125),
            vec2(0.236, 0.10),
        ],
        28,
        rubber,
        true,
    );
    m.revolve(
        &[vec2(0.238, 0.098), vec2(0.215, 0.03), vec2(0.001, 0.025)],
        28,
        gloss,
        true,
    );
    for k in 0..5 {
        let (s, c) = (k as f32 / 5.0 * TAU + 0.31).sin_cos();
        let (along, across) = (vec3(c, 0.0, s), vec3(-s, 0.0, c));
        let at = |q: f32, w: f32, y: f32| along * q + across * w + Vec3::Y * y;
        m.quad(
            [
                at(0.0, -0.045, 0.062),
                at(0.232, -0.028, 0.092),
                at(0.232, 0.028, 0.092),
                at(0.0, 0.045, 0.062),
            ],
            alloy,
        );
    }
}

/// Wheel with its axle on y and its outer face towards +y.
pub(super) fn wheel(m: &mut Mesh) {
    let rubber = mat([0.017, 0.017, 0.018], 0.82, 0.0, Kind::Wheel);
    let alloy = mat([0.62, 0.64, 0.67], 0.36, 0.85, Kind::Wheel);
    let gloss = mat([0.035, 0.037, 0.042], 0.28, 0.6, Kind::Wheel);
    let steel = mat([0.42, 0.42, 0.43], 0.32, 0.9, Kind::Wheel);
    let r = WHEEL_RADIUS;
    let wall = |s: f32| {
        [
            (0.236, 0.097),
            (0.243, 0.105),
            (0.262, 0.111),
            (0.280, 0.1125),
            (0.297, 0.108),
            (0.309, 0.099),
            (0.3165, 0.088),
            (0.3190, 0.076),
        ]
        .map(|(q, y)| vec2(q, y * s))
    };
    m.revolve(&wall(1.0), 96, rubber, false);
    m.revolve(&wall(-1.0), 96, rubber, true);
    // Raised sidewall ring.
    m.revolve(
        &[
            (0.289, 0.1105),
            (0.2905, 0.1122),
            (0.2925, 0.1118),
            (0.294, 0.1092),
        ]
        .map(|(a, b)| vec2(a, b)),
        96,
        rubber,
        false,
    );
    for (a, b) in [
        (0.076, 0.056),
        (0.050, 0.030),
        (0.024, -0.024),
        (-0.030, -0.050),
        (-0.056, -0.076),
    ] {
        m.revolve(
            &[
                vec2(r - 0.008, a),
                vec2(r - 0.0008, a - 0.0006),
                vec2(r, a - 0.003),
                vec2(r, b + 0.003),
                vec2(r - 0.0008, b + 0.0006),
                vec2(r - 0.008, b),
            ],
            96,
            rubber,
            false,
        );
    }
    m.revolve(
        &[vec2(r - 0.008, 0.08), vec2(r - 0.008, -0.08)],
        96,
        rubber,
        false,
    );
    // Rim lip and barrel.
    m.revolve(
        &[
            (0.2385, 0.092),
            (0.2395, 0.100),
            (0.2360, 0.1035),
            (0.2300, 0.101),
            (0.2260, 0.094),
        ]
        .map(|(a, b)| vec2(a, b)),
        96,
        alloy,
        true,
    );
    m.revolve(
        &[
            (0.2262, 0.095),
            (0.219, 0.080),
            (0.215, 0.04),
            (0.213, -0.09),
        ]
        .map(|(a, b)| vec2(a, b)),
        96,
        gloss,
        true,
    );
    // Five split spokes with a dark flank and a bright machined face.
    for k in 0..5 {
        for side in [-1.0f32, 1.0] {
            let bar = |width: f32, deep: f32, raise: f32| {
                move |p: Vec3| {
                    let t = (p.z + 1.0) * 0.5;
                    let radius = mix(0.030, 0.2275, t);
                    let angle = k as f32 / 5.0 * TAU
                        + PI / 2.0
                        + side * mix(0.30, 0.225, t.sqrt())
                        + side * 0.06 * (t * PI).sin();
                    let half = width * mix(1.15, 0.80, t);
                    let face = 0.058 + 0.036 * t * t - 0.012 * (t * PI).sin();
                    let (s, c) = angle.sin_cos();
                    let (radial, across) = (vec3(c, 0.0, s), vec3(-s, 0.0, c));
                    radial * radius
                        + across * (p.x * half)
                        + Vec3::Y * (face + raise + (p.y - 1.0) * deep)
                }
            };
            m.rounded(Vec3::ONE, 0.35, gloss, 14, bar(0.0165, 0.016, 0.0));
            m.rounded(Vec3::ONE, 0.45, alloy, 14, bar(0.0128, 0.002, 0.0016));
        }
    }
    m.revolve(
        &[
            (0.001, 0.071),
            (0.026, 0.071),
            (0.0295, 0.068),
            (0.031, 0.060),
        ]
        .map(|(a, b)| vec2(a, b)),
        40,
        gloss,
        true,
    );
    m.revolve(
        &[
            (0.030, 0.064),
            (0.050, 0.061),
            (0.064, 0.055),
            (0.068, 0.030),
        ]
        .map(|(a, b)| vec2(a, b)),
        48,
        gloss,
        true,
    );
    for k in 0..5 {
        let (s, c) = (k as f32 / 5.0 * TAU + 0.31).sin_cos();
        m.tube(
            vec3(0.047 * c, 0.050, 0.047 * s),
            vec3(0.047 * c, 0.066, 0.047 * s),
            0.0075,
            0.0065,
            steel,
        );
    }
    // Ventilated brake disc.
    m.revolve(&[vec2(0.085, 0.022), vec2(0.176, 0.022)], 72, steel, true);
    m.revolve(&[vec2(0.178, 0.021), vec2(0.178, -0.006)], 72, gloss, false);
    m.revolve(
        &[vec2(0.001, 0.036), vec2(0.082, 0.036), vec2(0.086, 0.021)],
        48,
        gloss,
        true,
    );
    m.revolve(
        &[vec2(0.001, -0.012), vec2(0.214, -0.012)],
        48,
        mat([0.006, 0.006, 0.007], 0.9, 0.0, Kind::Wheel),
        true,
    );
}

pub(super) fn caliper(m: &mut Mesh) {
    let body = mat([0.02, 0.20, 0.19], 0.35, 0.2, Kind::Wheel);
    m.rounded(vec3(1.0, 0.030, 0.034), 0.012, body, 14, |p| {
        let (s, c) = (PI + 0.25 + p.x * 0.36).sin_cos();
        vec3(c * (0.153 + p.z), 0.020 + p.y * 0.9, s * (0.153 + p.z))
    });
}
