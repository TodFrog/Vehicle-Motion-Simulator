//! What the windows show: floor, dashboard, seats and steering wheel.
use super::{Kind, Mesh, mat};
use crate::scene::body::Body;
use glam::{Vec3, vec3};

pub(super) fn cabin(m: &mut Mesh, b: &Body) {
    let dark = mat([0.035, 0.038, 0.043], 0.7, 0.0, Kind::Cabin);
    let seat = mat([0.17, 0.18, 0.19], 0.6, 0.0, Kind::Cabin);
    let o = b.cabin;
    let last = b.rows.last().map_or(-0.75, |x| x - 0.62);
    m.block(
        vec3(0.5 * (0.90 + last), 0.0, b.look.door_bottom + 0.095),
        vec3(0.5 * (0.90 - last), 0.72, 0.03),
        0.02,
        dark,
    );
    m.rounded(vec3(0.20, 0.71, 0.085), 0.07, dark, 10, |p| {
        o + vec3(
            0.70 + p.x - 0.18 * (p.y / 0.7).powi(2),
            p.y,
            0.79 + p.z - 0.10 * p.x,
        )
    });
    m.rounded(
        vec3(0.012, 0.17, 0.055),
        0.01,
        mat([0.01, 0.014, 0.02], 0.1, 0.0, Kind::Cabin),
        5,
        |p| o + vec3(0.47, 0.0, 0.87) + p,
    );
    m.block(o + vec3(0.0, 0.0, 0.50), vec3(0.50, 0.11, 0.12), 0.04, dark);
    if b.shelf {
        m.block(vec3(-1.62, 0.0, 0.86), vec3(0.28, 0.62, 0.025), 0.02, dark);
    }
    let place = |x: f32, y: f32, w: f32, m: &mut Mesh| {
        m.block(o + vec3(x + 0.05, y, 0.53), vec3(0.26, w, 0.09), 0.06, seat);
        let lean = move |p: Vec3| {
            o + vec3(
                x - 0.22 - 0.36 * p.z + p.x + 0.10 * (p.y / w).powi(2),
                y + p.y * (1.0 - 0.25 * (p.z / 0.32).max(0.0).powi(2)),
                0.79 + p.z,
            )
        };
        m.rounded(vec3(0.07, w, 0.31), 0.06, seat, 10, lean);
    };
    for y in [-0.37, 0.37] {
        place(-0.10, y, 0.25, m);
        m.block(
            o + vec3(-0.450, y, 1.145),
            vec3(0.045, 0.125, 0.075),
            0.04,
            seat,
        );
        for x in b.rows {
            m.block(
                o + vec3(x - 0.31, y, 1.06),
                vec3(0.04, 0.11, 0.05),
                0.035,
                seat,
            );
        }
    }
    for x in b.rows {
        place(*x, 0.0, 0.62, m);
    }
    let up = vec3(-0.42, 0.0, 0.91).normalize();
    let hub = o + vec3(0.38, 0.37, 0.88);
    m.torus(hub, Vec3::Y, up, 0.175, 0.014, dark);
    m.tube(hub, hub + vec3(0.2, 0.0, -0.09), 0.045, 0.04, dark);
    m.tube(
        hub - Vec3::Y * 0.17,
        hub + Vec3::Y * 0.17,
        0.014,
        0.014,
        dark,
    );
}
