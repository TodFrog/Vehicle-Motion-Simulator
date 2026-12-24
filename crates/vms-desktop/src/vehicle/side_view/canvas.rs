//! Shapes in metres on an egui painter, x forward and z up.
use eframe::egui::{Color32, Mesh, Painter, Pos2, Shape, Stroke, vec2};
use std::f32::consts::PI;

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Multiplies a colour; values above one move it towards white.
pub fn shade(c: Color32, k: f32) -> Color32 {
    let f = |v: u8| {
        let v = f32::from(v);
        if k <= 1.0 {
            v * k
        } else {
            mix(v, 255.0, (k - 1.0).min(1.0))
        }
        .round() as u8
    };
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}
pub fn white(alpha: f32) -> Color32 {
    Color32::from_white_alpha((alpha * 255.0) as u8)
}
pub fn black(alpha: f32) -> Color32 {
    Color32::from_black_alpha((alpha * 255.0) as u8)
}

#[derive(Clone, Copy)]
pub struct Canvas<'a> {
    pub p: &'a Painter,
    pub origin: Pos2,
    pub scale: f32,
}

impl Canvas<'_> {
    pub fn at(&self, x: f32, z: f32) -> Pos2 {
        self.origin + vec2(x, -z) * self.scale
    }
    pub fn width(&self, metres: f32) -> f32 {
        (metres * self.scale).max(0.7)
    }
    pub fn line(&self, points: &[(f32, f32)], metres: f32, c: Color32) {
        self.p.add(Shape::line(
            points.iter().map(|p| self.at(p.0, p.1)).collect(),
            Stroke::new(self.width(metres), c),
        ));
    }
    pub fn convex(&self, points: &[(f32, f32)], c: Color32) {
        self.p.add(Shape::convex_polygon(
            points.iter().map(|p| self.at(p.0, p.1)).collect(),
            c,
            Stroke::NONE,
        ));
    }
    pub fn disc(&self, x: f32, z: f32, r: f32, c: Color32) {
        self.p.circle_filled(self.at(x, z), r * self.scale, c);
    }
    pub fn ring(&self, x: f32, z: f32, r: f32, metres: f32, c: Color32) {
        self.p.circle_stroke(
            self.at(x, z),
            r * self.scale,
            Stroke::new(self.width(metres), c),
        );
    }
    /// Grid of points with one colour each.
    pub fn patch(
        &self,
        mesh: &mut Mesh,
        rows: usize,
        cols: usize,
        f: impl Fn(usize, usize) -> (f32, f32, Color32),
    ) {
        let base = mesh.vertices.len() as u32;
        for r in 0..rows {
            for c in 0..cols {
                let (x, z, color) = f(r, c);
                mesh.colored_vertex(self.at(x, z), color);
            }
        }
        let cols = cols as u32;
        for r in 0..rows as u32 - 1 {
            for c in 0..cols - 1 {
                let i = base + r * cols + c;
                mesh.add_triangle(i, i + 1, i + cols);
                mesh.add_triangle(i + 1, i + cols, i + cols + 1);
            }
        }
    }
    /// Fills any outline in horizontal bands, so concave shapes and gradients are exact.
    pub fn fill(&self, outline: &[Pos2], bands: usize, f: impl Fn(f32, f32) -> Color32) {
        let (low, high) = outline
            .iter()
            .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
        let mut levels: Vec<f32> = (0..=bands)
            .map(|k| mix(low, high, k as f32 / bands as f32))
            .chain(outline.iter().map(|p| p.y))
            .collect();
        levels.sort_by(f32::total_cmp);
        // Steps below a third of a pixel are not visible; the last level closes the shape.
        let least = 0.3 / self.scale;
        levels.dedup_by(|a, b| *a - *b < least);
        if let Some(last) = levels.last_mut() {
            *last = high;
        }
        let mut mesh = Mesh::default();
        for w in levels.windows(2) {
            let (a, b) = (w[0], w[1]);
            let middle = 0.5 * (a + b);
            let mut cuts: Vec<[f32; 3]> = (0..outline.len())
                .filter_map(|i| {
                    let (p, q) = (outline[i], outline[(i + 1) % outline.len()]);
                    if (p.y - middle) * (q.y - middle) >= 0.0 {
                        return None;
                    }
                    let x = |z: f32| p.x + (q.x - p.x) * (z - p.y) / (q.y - p.y);
                    Some([x(middle), x(a), x(b)])
                })
                .collect();
            cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
            for pair in cuts.as_chunks::<2>().0 {
                self.patch(&mut mesh, 2, 13, |r, c| {
                    let t = c as f32 / 12.0;
                    // Denser towards the ends, where the body turns away.
                    let t = 0.5 - 0.5 * (t * PI).cos();
                    let (z, k) = if r == 0 { (a, 1) } else { (b, 2) };
                    let x = mix(pair[0][k], pair[1][k], t);
                    (x, z, f(x, z))
                });
            }
        }
        self.p.add(Shape::mesh(mesh));
    }
}
