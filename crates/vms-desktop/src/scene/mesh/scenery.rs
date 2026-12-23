//! Surroundings of the straight road.
use super::{Kind, Mesh, mat, mix};
use glam::{Vec3, vec3};
use std::f32::consts::{PI, TAU};

/// Length of one stretch of scenery, m.
pub const CHUNK: f32 = 120.0;

struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        mix(a, b, self.next())
    }
}

fn tree(m: &mut Mesh, at: Vec3, height: f32, rng: &mut Random) {
    let bark = mat([0.075, 0.055, 0.04], 0.95, 0.0, Kind::Solid);
    m.tube(
        at,
        at + Vec3::Z * height * 0.55,
        0.026 * height,
        0.012 * height,
        bark,
    );
    let tone = rng.range(0.8, 1.25);
    let leaf = mat(
        [0.085 * tone + rng.range(0.0, 0.03), 0.145 * tone, 0.038],
        0.9,
        0.0,
        Kind::Leaf,
    );
    let slim = rng.range(0.75, 1.1);
    for k in 0..11 {
        let a = k as f32 * 2.4 + rng.range(-0.4, 0.4);
        let level = k as f32 / 10.0;
        let spread = 0.19 * height * slim * (1.0 - 0.75 * level);
        let c = at
            + vec3(
                a.cos() * spread,
                a.sin() * spread,
                height * mix(0.40, 0.84, level),
            );
        let size = height * mix(0.165, 0.105, level) * rng.range(0.85, 1.15) * slim;
        let phase = rng.range(0.0, 9.0);
        m.grid(11, 16, true, true, leaf, |r, q| {
            let (t, p) = (r as f32 / 10.0 * PI, q as f32 / 16.0 * TAU);
            let d = vec3(t.sin() * p.cos(), t.sin() * p.sin(), t.cos());
            let bump = 1.0
                + 0.13 * (d.x * 5.0 + phase).sin() * (d.y * 6.0 - phase).cos()
                + 0.09 * (d.z * 9.0 + phase * 2.0 + d.x * 4.0).sin();
            (c + d * vec3(1.0, 1.0, 0.92) * size * bump, [phase, 0.0])
        });
    }
}

/// One repeating stretch of roadside scenery.
pub(super) fn chunk(m: &mut Mesh) {
    let mut rng = Random(0x51ab_73c9);
    let zinc = mat([0.50, 0.52, 0.54], 0.42, 0.75, Kind::Solid);
    let post = mat([0.34, 0.35, 0.36], 0.6, 0.6, Kind::Solid);
    let beam = [
        (0.0, 0.52),
        (0.055, 0.55),
        (0.055, 0.60),
        (0.0, 0.645),
        (0.0, 0.665),
        (0.055, 0.71),
        (0.055, 0.76),
        (0.0, 0.79),
    ];
    for (y, s) in [(13.0f32, -1.0f32), (-13.0, 1.0)] {
        m.grid(2, beam.len(), false, false, zinc, |r, c| {
            (
                vec3(r as f32 * CHUNK, y + s * beam[c].0, beam[c].1),
                [0.0; 2],
            )
        });
        for k in 0..30 {
            m.block(
                vec3(k as f32 * 4.0 + 1.0, y - s * 0.06, 0.38),
                vec3(0.04, 0.055, 0.40),
                0.01,
                post,
            );
        }
    }
    for side in [1.0f32, -1.0] {
        for row in 0..3 {
            let count = [15, 17, 20][row];
            for k in 0..count {
                if row == 0 && rng.next() < 0.45 {
                    continue;
                }
                let x = (k as f32 + rng.range(0.1, 0.9)) * CHUNK / count as f32;
                let y = side * ([46.0, 64.0, 112.0][row] + rng.range(-2.5, 2.5));
                let h = rng.range(4.2, 6.6) * [1.0, 1.5, 1.8][row];
                tree(m, vec3(x, y, -0.1), h, &mut rng);
            }
        }
    }
    let wall = mat([0.62, 0.64, 0.65], 0.7, 0.0, Kind::Building);
    let roof = mat([0.22, 0.235, 0.25], 0.6, 0.2, Kind::Solid);
    for (x, y, w, d, h) in [
        (20.0, 92.0, 15.0, 8.0, 5.6),
        (42.0, 95.0, 7.0, 6.0, 4.0),
        (92.0, 94.0, 19.0, 8.0, 6.4),
        (60.0, -78.0, 16.0, 8.0, 5.5),
    ] {
        m.block(vec3(x, y, h * 0.5), vec3(w, d, h * 0.5), 0.02, wall);
        m.block(
            vec3(x, y, h + 0.12),
            vec3(w + 0.25, d + 0.25, 0.14),
            0.02,
            roof,
        );
        m.block(
            vec3(x - w * 0.3, y, h + 0.7),
            vec3(1.6, 1.4, 0.5),
            0.05,
            roof,
        );
    }
    // Safety cones mark every 10 m on the far edge of the test lane.
    let orange = mat([0.80, 0.13, 0.025], 0.55, 0.0, Kind::Solid);
    let white = mat([0.8, 0.8, 0.8], 0.5, 0.0, Kind::Solid);
    let foot = mat([0.03, 0.03, 0.032], 0.8, 0.0, Kind::Solid);
    for k in 0..12 {
        let c = vec3(k as f32 * 10.0 + 5.0, 4.6, 0.0);
        m.block(c + Vec3::Z * 0.02, vec3(0.17, 0.17, 0.02), 0.012, foot);
        for (a, b, tone) in [
            (0.03, 0.22, orange),
            (0.22, 0.34, white),
            (0.34, 0.50, orange),
        ] {
            let q = |z: f32| mix(0.125, 0.028, z / 0.5);
            m.tube(c + Vec3::Z * a, c + Vec3::Z * b, q(a), q(b), tone);
        }
    }
}
