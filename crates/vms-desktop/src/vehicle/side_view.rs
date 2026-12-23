//! Side-view drawings of the six vehicle kinds and of the reference electric CUV, painted with
//! egui shapes only. They are original designs. The wheelbase and wheel size come from the vehicle
//! catalog.
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::{
    f32::consts::{PI, TAU},
    sync::OnceLock,
};
use vms_vehicle::{
    Params, VehicleKind,
    catalog::{Size, Variant},
};

/// Default body colour, shared with the 3D view.
pub fn color(kind: VehicleKind) -> Color32 {
    let [r, g, b] = match kind {
        VehicleKind::Sedan => [174, 182, 193],
        VehicleKind::Suv => [74, 130, 116],
        VehicleKind::Hatchback => [70, 132, 214],
        VehicleKind::Sport => [208, 48, 58],
        VehicleKind::Minivan => [222, 219, 208],
        VehicleKind::Pickup => [112, 124, 160],
    };
    Color32::from_rgb(r, g, b)
}

/// Metres from the front axle, x forward and z up. `true` marks a corner, other points are smoothed.
type Path = &'static [(f32, f32, bool)];

/// Side window between two leaning edges: front x, front lean, rear x, rear lean.
/// Edges are given at the window line and move by the lean per metre of height.
type Pane = [f32; 4];

struct Art {
    /// Closed outline from the lower front corner over the roof to the lower rear corner.
    outline: Path,
    /// Window line heights at the front axle and per metre towards the front.
    belt: [f32; 2],
    /// Distance between the roof edge and the windows.
    frame: f32,
    panes: &'static [Pane],
    /// Door shut lines: x at the window line and lean.
    doors: &'static [[f32; 2]],
    handles: &'static [f32],
    /// Height of the dark lower trim.
    trim: f32,
    head: &'static [(f32, f32)],
    tail: &'static [(f32, f32)],
    mirror: [f32; 2],
    spokes: usize,
    /// Dark cladding around the wheel openings instead of a painted lip.
    clad: bool,
    roof: Roof,
    wing: Option<Wing>,
    bed: Option<BedSide>,
}

/// What stands on the roof.
enum Roof {
    Plain,
    Rails,
    /// Line above the rear window.
    Spoiler([(f32, f32); 3]),
}

/// Rear wing on the boot.
struct Wing {
    stand: [(f32, f32); 4],
    blade: [(f32, f32); 3],
}

/// Cargo bed of a high vehicle, which also gets side steps and bright bumpers.
struct BedSide {
    /// Upper end of the gap behind the cabin.
    gap: (f32, f32),
    /// Front end of the upper edge, and the height of its rear end.
    rim: (f32, f32),
    rim_rear: f32,
}

fn art(kind: VehicleKind) -> &'static Art {
    match kind {
        VehicleKind::Sedan => &SEDAN,
        VehicleKind::Suv => &SUV,
        VehicleKind::Hatchback => &HATCHBACK,
        VehicleKind::Sport => &SPORT,
        VehicleKind::Minivan => &MINIVAN,
        VehicleKind::Pickup => &PICKUP,
    }
}

static SEDAN: Art = Art {
    outline: &[
        (0.62, 0.18, true),
        (0.82, 0.21, false),
        (0.90, 0.33, false),
        (0.92, 0.48, false),
        (0.89, 0.62, false),
        (0.79, 0.73, false),
        (0.50, 0.84, false),
        (0.12, 0.915, false),
        (-0.24, 0.965, false),
        (-0.62, 1.19, false),
        (-0.98, 1.365, false),
        (-1.32, 1.435, false),
        (-1.72, 1.45, false),
        (-2.12, 1.42, false),
        (-2.58, 1.30, false),
        (-2.98, 1.145, false),
        (-3.24, 1.075, false),
        (-3.55, 1.06, false),
        (-3.77, 1.045, true),
        (-3.80, 0.90, false),
        (-3.83, 0.70, false),
        (-3.81, 0.48, false),
        (-3.74, 0.31, false),
        (-3.56, 0.24, true),
    ],
    belt: [0.935, -0.022],
    frame: 0.052,
    panes: &[
        [-0.42, 0.0, -1.42, 0.10],
        [-1.50, 0.10, -2.50, 0.10],
        [-2.55, 0.10, -2.98, 1.1],
    ],
    doors: &[[-0.50, 0.06], [-1.46, 0.10], [-2.42, 0.20]],
    handles: &[-1.24, -2.20],
    trim: 0.255,
    head: &[(0.885, 0.625), (0.80, 0.715), (0.52, 0.735), (0.60, 0.665)],
    tail: &[
        (-3.785, 0.955),
        (-3.42, 0.925),
        (-3.46, 0.865),
        (-3.80, 0.865),
    ],
    mirror: [-0.60, 1.00],
    spokes: 5,
    clad: false,
    roof: Roof::Plain,
    wing: None,
    bed: None,
};

static SUV: Art = Art {
    outline: &[
        (0.62, 0.28, true),
        (0.84, 0.32, false),
        (0.91, 0.46, false),
        (0.92, 0.66, false),
        (0.90, 0.84, false),
        (0.80, 0.97, false),
        (0.50, 1.05, false),
        (0.10, 1.09, false),
        (-0.26, 1.125, false),
        (-0.60, 1.36, false),
        (-0.90, 1.55, false),
        (-1.18, 1.635, false),
        (-1.70, 1.675, false),
        (-2.40, 1.67, false),
        (-3.02, 1.635, false),
        (-3.30, 1.595, true),
        (-3.42, 1.42, false),
        (-3.58, 1.14, false),
        (-3.67, 1.02, false),
        (-3.73, 0.82, false),
        (-3.73, 0.60, false),
        (-3.68, 0.42, false),
        (-3.50, 0.35, true),
    ],
    belt: [1.045, -0.014],
    frame: 0.085,
    panes: &[
        [-0.42, 0.0, -1.42, 0.06],
        [-1.50, 0.06, -2.42, 0.04],
        [-2.52, 0.04, -3.30, 0.42],
    ],
    doors: &[[-0.52, 0.05], [-1.46, 0.06], [-2.42, 0.10]],
    handles: &[-1.24, -2.20],
    trim: 0.44,
    head: &[(0.895, 0.86), (0.81, 0.945), (0.55, 0.955), (0.62, 0.865)],
    tail: &[(-3.60, 1.06), (-3.30, 1.045), (-3.34, 0.93), (-3.71, 0.92)],
    mirror: [-0.62, 1.12],
    spokes: 6,
    clad: true,
    roof: Roof::Rails,
    wing: None,
    bed: None,
};

static HATCHBACK: Art = Art {
    outline: &[
        (0.56, 0.19, true),
        (0.75, 0.22, false),
        (0.82, 0.35, false),
        (0.83, 0.52, false),
        (0.80, 0.68, false),
        (0.68, 0.80, false),
        (0.40, 0.89, false),
        (0.06, 0.945, false),
        (-0.26, 0.995, false),
        (-0.60, 1.22, false),
        (-0.90, 1.395, false),
        (-1.20, 1.46, false),
        (-1.62, 1.48, false),
        (-2.15, 1.45, false),
        (-2.60, 1.385, false),
        (-2.84, 1.335, true),
        (-2.96, 1.18, false),
        (-3.12, 0.99, false),
        (-3.22, 0.90, false),
        (-3.27, 0.72, false),
        (-3.27, 0.50, false),
        (-3.21, 0.32, false),
        (-3.04, 0.25, true),
    ],
    belt: [0.955, -0.026],
    frame: 0.062,
    panes: &[
        [-0.40, 0.0, -1.42, 0.08],
        [-1.50, 0.08, -2.24, 0.02],
        [-2.31, 0.02, -2.70, 0.55],
    ],
    doors: &[[-0.50, 0.05], [-1.46, 0.08], [-2.26, 0.10]],
    handles: &[-1.24, -2.04],
    trim: 0.265,
    head: &[(0.805, 0.68), (0.70, 0.775), (0.40, 0.80), (0.50, 0.70)],
    tail: &[
        (-3.12, 0.965),
        (-2.90, 0.985),
        (-2.93, 0.83),
        (-3.245, 0.80),
    ],
    mirror: [-0.60, 1.03],
    spokes: 5,
    clad: false,
    roof: Roof::Plain,
    wing: None,
    bed: None,
};

static SPORT: Art = Art {
    outline: &[
        (0.62, 0.135, true),
        (0.84, 0.155, false),
        (0.90, 0.25, false),
        (0.90, 0.40, false),
        (0.85, 0.52, false),
        (0.68, 0.64, false),
        (0.36, 0.765, false),
        (0.02, 0.82, false),
        (-0.34, 0.845, false),
        (-0.62, 0.90, false),
        (-0.95, 1.10, false),
        (-1.25, 1.25, false),
        (-1.55, 1.31, false),
        (-1.88, 1.31, false),
        (-2.25, 1.235, false),
        (-2.68, 1.085, false),
        (-3.02, 0.975, false),
        (-3.30, 0.945, false),
        (-3.53, 0.985, true),
        (-3.57, 0.86, false),
        (-3.60, 0.66, false),
        (-3.57, 0.44, false),
        (-3.50, 0.27, false),
        (-3.34, 0.20, true),
    ],
    belt: [0.815, -0.036],
    frame: 0.055,
    panes: &[[-0.70, 0.0, -1.98, -0.25], [-2.04, -0.25, -2.72, 1.4]],
    doors: &[[-0.76, 0.10], [-2.04, -0.22]],
    handles: &[-1.80],
    trim: 0.225,
    head: &[(0.80, 0.555), (0.62, 0.655), (0.34, 0.685), (0.52, 0.585)],
    tail: &[
        (-3.555, 0.89),
        (-3.24, 0.86),
        (-3.26, 0.815),
        (-3.575, 0.82),
    ],
    mirror: [-0.92, 0.905],
    spokes: 10,
    clad: false,
    roof: Roof::Plain,
    wing: Some(Wing {
        stand: [(-3.36, 0.93), (-3.29, 0.93), (-3.33, 1.08), (-3.40, 1.08)],
        blade: [(-3.16, 1.075), (-3.34, 1.085), (-3.55, 1.125)],
    }),
    bed: None,
};

static MINIVAN: Art = Art {
    outline: &[
        (0.62, 0.21, true),
        (0.86, 0.24, false),
        (0.96, 0.38, false),
        (0.98, 0.56, false),
        (0.94, 0.72, false),
        (0.80, 0.87, false),
        (0.48, 1.01, false),
        (0.14, 1.105, false),
        (-0.26, 1.33, false),
        (-0.66, 1.56, false),
        (-1.02, 1.69, false),
        (-1.45, 1.745, false),
        (-2.20, 1.76, false),
        (-3.20, 1.745, false),
        (-3.74, 1.71, false),
        (-3.92, 1.67, true),
        (-4.01, 1.42, false),
        (-4.10, 1.12, false),
        (-4.16, 0.90, false),
        (-4.17, 0.62, false),
        (-4.12, 0.36, false),
        (-3.94, 0.27, true),
    ],
    belt: [1.015, -0.014],
    frame: 0.085,
    panes: &[
        [-0.02, 0.0, -0.32, 0.0],
        [-0.38, 0.0, -1.36, 0.03],
        [-1.45, 0.03, -2.56, 0.02],
        [-2.65, 0.02, -3.88, 0.20],
    ],
    doors: &[[-0.40, 0.02], [-1.40, 0.03], [-2.60, 0.02]],
    handles: &[-1.18, -1.62],
    trim: 0.275,
    head: &[(0.93, 0.745), (0.80, 0.85), (0.44, 0.90), (0.58, 0.785)],
    tail: &[(-4.015, 1.36), (-3.90, 1.36), (-3.94, 0.90), (-4.14, 0.90)],
    mirror: [-0.42, 1.10],
    spokes: 7,
    clad: false,
    roof: Roof::Rails,
    wing: None,
    bed: None,
};

static PICKUP: Art = Art {
    outline: &[
        (0.66, 0.40, true),
        (0.90, 0.42, false),
        (0.95, 0.54, false),
        (0.95, 0.80, false),
        (0.94, 1.02, false),
        (0.86, 1.13, false),
        (0.55, 1.185, false),
        (0.10, 1.215, false),
        (-0.28, 1.25, false),
        (-0.62, 1.51, false),
        (-0.90, 1.71, false),
        (-1.18, 1.81, false),
        (-1.55, 1.85, false),
        (-2.05, 1.845, false),
        (-2.36, 1.805, false),
        (-2.50, 1.72, false),
        (-2.57, 1.45, false),
        (-2.61, 1.235, true),
        (-2.68, 1.225, true),
        (-3.60, 1.225, false),
        (-4.58, 1.235, true),
        (-4.62, 1.10, false),
        (-4.63, 0.80, false),
        (-4.60, 0.54, false),
        (-4.42, 0.48, true),
    ],
    belt: [1.17, -0.008],
    frame: 0.085,
    panes: &[[-0.44, 0.0, -1.44, 0.04], [-1.53, 0.04, -2.45, 0.10]],
    doors: &[[-0.54, 0.05], [-1.48, 0.04], [-2.44, 0.06]],
    handles: &[-1.27, -2.22],
    trim: 0.50,
    head: &[(0.94, 0.94), (0.90, 1.075), (0.64, 1.085), (0.66, 0.96)],
    tail: &[(-4.605, 1.15), (-4.47, 1.15), (-4.48, 0.84), (-4.625, 0.84)],
    mirror: [-0.66, 1.26],
    spokes: 6,
    clad: true,
    roof: Roof::Plain,
    wing: None,
    bed: Some(BedSide {
        gap: (-2.645, 1.225),
        rim: (-2.70, 1.228),
        rim_rear: 1.236,
    }),
};

/// Same original shape as the 3D body of the reference electric CUV, without any marks.
static REFERENCE: Art = Art {
    outline: &[
        (0.50, 0.20, true),
        (0.72, 0.23, false),
        (0.82, 0.33, false),
        (0.855, 0.50, false),
        (0.865, 0.70, false),
        (0.845, 0.86, false),
        (0.68, 0.955, false),
        (0.30, 1.015, false),
        (0.04, 1.045, false),
        (-0.12, 1.085, false),
        (-0.50, 1.30, false),
        (-0.92, 1.53, false),
        (-1.30, 1.597, false),
        (-1.90, 1.603, false),
        (-2.60, 1.575, false),
        (-3.06, 1.515, false),
        (-3.25, 1.43, false),
        (-3.48, 1.255, false),
        (-3.66, 1.10, false),
        (-3.765, 0.99, false),
        (-3.79, 0.82, false),
        (-3.775, 0.58, false),
        (-3.70, 0.38, false),
        (-3.56, 0.27, false),
        // Exactly as low as the first point: `fill` needs a level or clearly leaning edge.
        (-3.44, 0.20, true),
    ],
    belt: [0.946, -0.045],
    frame: 0.055,
    panes: &[
        [-0.27, 0.0, -1.46, -0.08],
        [-1.54, -0.08, -2.53, -0.12],
        [-2.61, -0.12, -3.05, 0.85],
    ],
    doors: &[[-0.48, 0.10], [-1.50, 0.08], [-2.56, 0.12]],
    handles: &[-1.34, -2.40],
    trim: 0.30,
    head: &[(0.856, 0.80), (0.835, 0.862), (0.67, 0.862), (0.69, 0.828)],
    tail: &[
        (-3.785, 0.925),
        (-3.64, 0.912),
        (-3.64, 0.882),
        (-3.787, 0.872),
    ],
    mirror: [-0.54, 0.98],
    spokes: 10,
    clad: true,
    roof: Roof::Spoiler([(-2.92, 1.530), (-3.08, 1.528), (-3.21, 1.508)]),
    wing: None,
    bed: None,
};

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Multiplies a colour; values above one move it towards white.
fn shade(c: Color32, k: f32) -> Color32 {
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
fn white(alpha: f32) -> Color32 {
    Color32::from_white_alpha((alpha * 255.0) as u8)
}
fn black(alpha: f32) -> Color32 {
    Color32::from_black_alpha((alpha * 255.0) as u8)
}

/// Catmull-Rom outline through the smooth points, with straight tangents at corners.
fn smooth(path: Path) -> Vec<Pos2> {
    let at = |i: usize| pos2(path[i].0, path[i].1);
    let mut out = Vec::with_capacity(path.len() * 8);
    for i in 0..path.len() - 1 {
        let (a, b) = (at(i), at(i + 1));
        let before = if path[i].2 { a } else { at(i - 1) };
        let after = if path[i + 1].2 { b } else { at(i + 2) };
        // Limited tangents keep uneven spacing from overshooting.
        let length = (b - a).length();
        let tangent = |v: eframe::egui::Vec2| v.normalized() * length;
        let ta = tangent(b - before);
        let tb = tangent(after - a);
        for k in 0..8 {
            let t = k as f32 / 8.0;
            let (t2, t3) = (t * t, t * t * t);
            let p = a.to_vec2() * (2.0 * t3 - 3.0 * t2 + 1.0)
                + ta * (t3 - 2.0 * t2 + t)
                + b.to_vec2() * (3.0 * t2 - 2.0 * t3)
                + tb * (t3 - t2);
            out.push(p.to_pos2());
        }
    }
    out.push(at(path.len() - 1));
    out
}

/// Upper edge of a closed outline and its slope at x.
fn upper(outline: &[Pos2], x: f32) -> (f32, f32) {
    outline
        .windows(2)
        .filter(|w| (w[0].x - x) * (w[1].x - x) <= 0.0 && w[0].x != w[1].x)
        .map(|w| {
            let slope = (w[1].y - w[0].y) / (w[1].x - w[0].x);
            (w[0].y + slope * (x - w[0].x), slope)
        })
        .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
}

struct Canvas<'a> {
    p: &'a Painter,
    origin: Pos2,
    scale: f32,
    enabled: bool,
}

impl Canvas<'_> {
    fn at(&self, x: f32, z: f32) -> Pos2 {
        self.origin + vec2(x, -z) * self.scale
    }
    /// Unavailable vehicles are drawn dim and nearly grey.
    fn tone(&self, c: Color32) -> Color32 {
        if self.enabled {
            return c;
        }
        let [r, g, b, a] = c.to_array();
        let grey = 0.30 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b);
        let f = |v: u8, ground: f32| {
            mix(
                ground * f32::from(a) / 255.0,
                mix(grey, f32::from(v), 0.25),
                0.42,
            ) as u8
        };
        Color32::from_rgba_premultiplied(f(r, 26.0), f(g, 35.0), f(b, 46.0), a)
    }
    fn width(&self, metres: f32) -> f32 {
        (metres * self.scale).max(0.7)
    }
    fn line(&self, points: &[(f32, f32)], metres: f32, c: Color32) {
        self.p.add(Shape::line(
            points.iter().map(|p| self.at(p.0, p.1)).collect(),
            Stroke::new(self.width(metres), self.tone(c)),
        ));
    }
    fn convex(&self, points: &[(f32, f32)], c: Color32) {
        self.p.add(Shape::convex_polygon(
            points.iter().map(|p| self.at(p.0, p.1)).collect(),
            self.tone(c),
            Stroke::NONE,
        ));
    }
    fn disc(&self, x: f32, z: f32, r: f32, c: Color32) {
        self.p
            .circle_filled(self.at(x, z), r * self.scale, self.tone(c));
    }
    fn ring(&self, x: f32, z: f32, r: f32, metres: f32, c: Color32) {
        self.p.circle_stroke(
            self.at(x, z),
            r * self.scale,
            Stroke::new(self.width(metres), self.tone(c)),
        );
    }
    /// Grid of points with one colour each.
    fn patch(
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
                mesh.colored_vertex(self.at(x, z), self.tone(color));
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
    fn fill(&self, outline: &[Pos2], bands: usize, f: impl Fn(f32, f32) -> Color32) {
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

/// Paints the vehicle facing right, centred on the ground line of `rect`. Only shapes are added:
/// the caller owns the card, the name and the interaction.
pub fn paint(p: &Painter, rect: Rect, kind: VehicleKind, color: Color32, enabled: bool) {
    static OUTLINES: [OnceLock<Vec<Pos2>>; VehicleKind::ALL.len()] =
        [const { OnceLock::new() }; VehicleKind::ALL.len()];
    let a = art(kind);
    let outline = OUTLINES[kind as usize].get_or_init(|| smooth(a.outline));
    draw(p, rect, a, outline, kind.size(), color, enabled);
}

/// Paints the vehicle of these parameters like `paint`, in its default colour. The reference
/// vehicle has its own drawing, every other one that of its kind.
pub fn paint_params(p: &Painter, rect: Rect, params: &Params, enabled: bool) {
    static OUTLINE: OnceLock<Vec<Pos2>> = OnceLock::new();
    let kind = params.vehicle_kind();
    match params.design.and_then(|d| d.variant) {
        Some(Variant::Ioniq5) => {
            let a = &REFERENCE;
            let outline = OUTLINE.get_or_init(|| smooth(a.outline));
            let size = params.vehicle_size();
            draw(p, rect, a, outline, size, color(kind), enabled);
        }
        None => paint(p, rect, kind, color(kind), enabled),
    }
}

fn draw(
    p: &Painter,
    rect: Rect,
    a: &Art,
    outline: &[Pos2],
    size: Size,
    color: Color32,
    enabled: bool,
) {
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let (radius, rear) = (size.wheel_radius_m as f32, -size.wheelbase_m as f32);
    let (tail, nose, roof) = outline.iter().fold((f32::MAX, f32::MIN, 0.0_f32), |s, p| {
        (s.0.min(p.x), s.1.max(p.x), s.2.max(p.y))
    });
    // One scale for all kinds keeps their sizes comparable on neighbouring cards.
    let scale = (rect.width() * 0.94 / 5.60).min(rect.height() * 0.86 / 1.90);
    let height = 0.5 * (rect.height() + roof * scale);
    let c = Canvas {
        p,
        origin: pos2(
            rect.center().x - 0.5 * (nose + tail) * scale,
            rect.top() + height.min(rect.height() - 0.09 * scale),
        ),
        scale,
        enabled,
    };
    let fine = scale > 38.0;
    let belt = |x: f32| a.belt[0] + a.belt[1] * x;

    // Soft contact shadow
    let mut shadow = Mesh::default();
    let (middle, half) = (0.5 * (nose + tail), 0.5 * (nose - tail) + 0.12);
    c.patch(&mut shadow, 5, 41, |r, k| {
        let (s, t) = (k as f32 / 20.0 - 1.0, r as f32 / 2.0 - 1.0);
        let x = s.signum() * (1.0 - (1.0 - s.abs()).powi(2));
        let edge = (1.0 - x * x).max(0.0).sqrt();
        let alpha = if t == 0.0 {
            0.62 * edge.min(1.0)
        } else if t.abs() < 1.0 {
            0.38 * edge
        } else {
            0.0
        };
        (middle + half * x, 0.012 + 0.075 * edge * t, black(alpha))
    });
    p.add(Shape::mesh(shadow));

    // Dark floor and wheel housings behind the body
    let floor = a.trim.min(0.36);
    c.convex(
        &[
            (0.45, floor - 0.06),
            (0.45, floor + 0.1),
            (rear - 0.45, floor + 0.1),
            (rear - 0.45, floor - 0.06),
        ],
        Color32::from_rgb(9, 11, 14),
    );

    if let Some(wing) = &a.wing {
        let tone = Color32::from_rgb(74, 81, 91);
        c.convex(&wing.stand, tone);
        c.line(&wing.blade, 0.035, tone);
    }
    match &a.roof {
        Roof::Plain => {}
        Roof::Spoiler(line) => c.line(line, 0.036, shade(color, 0.80)),
        Roof::Rails => {
            let rail: Vec<(f32, f32)> = (0..=20)
                .map(|k| {
                    let t = k as f32 / 20.0;
                    let x = mix(-1.25, tail + 0.62, t);
                    let lift = 0.050 * (1.0 - (2.0 * t - 1.0).powi(10));
                    (x, upper(outline, x).0 + lift - 0.004)
                })
                .collect();
            c.line(&rail, 0.030, Color32::from_rgb(150, 158, 168));
        }
    }

    // Painted body. The bands imitate a sky reflection above and a dark road reflection below.
    let dark = Color32::from_rgb(40, 45, 52);
    let paint_at = |x: f32, z: f32| {
        let shoulder = belt(x) - 0.075;
        let t = (z - a.trim) / (shoulder - a.trim);
        let k = if t < 1.0 {
            let low = mix(0.46, 0.66, step(0.0, 0.42, t));
            let door = mix(low, 0.93, step(0.40, 0.74, t));
            mix(door, 1.10, step(0.80, 1.0, t))
        } else {
            mix(1.24, 1.02, step(0.0, 0.10, z - shoulder)) + 0.20 * step(0.12, 0.6, z - shoulder)
        };
        let ends = step(0.0, 0.42, nose - x) * step(0.0, 0.40, x - tail);
        shade(color, k * mix(0.74, 1.0, ends))
    };
    c.fill(outline, 40, paint_at);

    // Dark lower trim, clipped to the outline by filling the same bands again
    let lower: Vec<Pos2> = outline.iter().map(|q| pos2(q.x, q.y.min(a.trim))).collect();
    c.fill(&lower, 3, |_, z| {
        shade(dark, mix(0.72, 1.12, (z / a.trim).min(1.0)))
    });

    // Windows follow the roof edge and are cut by leaning pillars.
    let edge = |x: f32| {
        let (z, slope) = upper(outline, x);
        z - a.frame * (1.0 + slope * slope).sqrt()
    };
    let gap = 0.012;
    let mut glass = Mesh::default();
    let mut surrounds = Vec::new();
    for pane in a.panes {
        const N: usize = 17;
        let column = |k: usize| {
            let t = k as f32 / (N - 1) as f32;
            let (x, lean) = (mix(pane[0], pane[2], t), mix(pane[1], pane[3], t));
            let bottom = belt(x) + gap;
            // The leaning edge meets the roof line; bisection is safe on any slope.
            let (mut low, mut high) = (0.0, 1.2);
            for _ in 0..11 {
                let m = 0.5 * (low + high);
                if bottom + m < edge(x + lean * m) {
                    low = m;
                } else {
                    high = m;
                }
            }
            (x, lean, bottom, low)
        };
        let columns: Vec<_> = (0..N).map(column).collect();
        c.patch(&mut glass, N, 7, |r, k| {
            let (x, lean, bottom, rise) = columns[r];
            let h = rise * k as f32 / 6.0;
            let (x, z) = (x + lean * h, bottom + h);
            let up = (z - bottom) / 0.42;
            // Two slanted streaks of reflected sky across the whole side
            let s = x - 0.55 * z;
            let streak = step(0.10, 0.0, (s + 1.85).abs() - 0.10) * 0.55
                + step(0.08, 0.0, (s + 2.98).abs() - 0.12) * 0.45;
            let tone = mix(0.0, 1.0, up.clamp(0.0, 1.0));
            let v =
                |lo: f32, hi: f32| (mix(lo, hi, tone) + 62.0 * streak * mix(0.5, 1.0, tone)) as u8;
            (
                x,
                z,
                Color32::from_rgb(v(20.0, 58.0), v(27.0, 78.0), v(35.0, 94.0)),
            )
        });
        let mut around: Vec<Pos2> = columns.iter().map(|q| c.at(q.0, q.2)).collect();
        around.extend(
            columns
                .iter()
                .rev()
                .map(|q| c.at(q.0 + q.1 * q.3, q.2 + q.3)),
        );
        around.dedup_by(|a, b| a.distance(*b) < 0.15);
        surrounds.push(around);
    }
    p.add(Shape::mesh(glass));
    for around in surrounds {
        p.add(Shape::closed_line(
            around,
            Stroke::new(c.width(0.030), c.tone(Color32::from_rgb(12, 15, 19))),
        ));
    }

    // Shut lines, creases and handles
    let seam = shade(color, 0.34);
    for d in a.doors {
        // Rear doors next to a wheel end above its opening.
        let near = (d[0] - rear).abs() < radius + 0.16;
        let end = if near { radius + 0.36 } else { a.trim + 0.05 };
        let start = belt(d[0]);
        let mut points = vec![(d[0], start)];
        if near {
            // Bends forward around the wheel opening.
            let (x, z) = (rear + radius + 0.10, a.trim + 0.05);
            points.extend((0..=10).map(|k| {
                let t = k as f32 / 10.0;
                (
                    mix(d[0], x, step(0.0, 1.0, t)),
                    mix(mix(start, end, 0.55), z, t),
                )
            }));
        } else {
            points.push((d[0] - 0.012, mix(start, end, 0.6)));
            points.push((d[0] + 0.012, end));
        }
        c.line(&points, 0.011, seam);
    }
    let run = |from: f32, to: f32, drop: f32| -> Vec<(f32, f32)> {
        (0..=16)
            .map(|k| {
                let x = mix(from, to, k as f32 / 16.0);
                (x, belt(x) - drop)
            })
            .collect()
    };
    let light = if enabled { 0.50 } else { 0.16 };
    c.line(&run(0.42, tail + 0.30, 0.085), 0.013, white(light));
    if fine {
        c.line(&run(-0.50, rear + 0.50, 0.33), 0.010, white(0.5 * light));
        c.line(&run(-0.50, rear + 0.50, 0.346), 0.010, black(0.28));
        // Bonnet and boot lines
        let (z, _) = upper(outline, 0.30);
        c.line(&[(0.62, z - 0.085), (0.05, belt(0.0) - 0.005)], 0.008, seam);
    }
    for &x in a.handles {
        let z = belt(x) - 0.155;
        c.line(&[(x - 0.085, z), (x + 0.085, z)], 0.034, shade(color, 0.45));
        c.line(
            &[(x - 0.080, z + 0.008), (x + 0.080, z + 0.008)],
            0.016,
            shade(color, 1.45),
        );
    }
    if let Some(bed) = &a.bed {
        c.line(
            &[bed.gap, (bed.gap.0, a.trim)],
            0.026,
            Color32::from_rgb(13, 15, 19),
        );
        c.line(&[bed.rim, (tail + 0.06, bed.rim_rear)], 0.034, dark);
        c.line(
            &[(-0.62, 0.36), (rear + 0.72, 0.36)],
            0.055,
            Color32::from_rgb(48, 54, 62),
        );
        let bright = Color32::from_rgb(158, 166, 176);
        c.line(&[(nose - 0.12, 0.555), (nose, 0.56)], 0.13, bright);
        c.line(&[(tail, 0.60), (tail + 0.17, 0.595)], 0.12, bright);
    } else if fine {
        // Lower air intake seen edge-on
        c.line(
            &[
                (nose - 0.055, a.trim + 0.16),
                (nose - 0.012, a.trim + 0.165),
            ],
            0.055,
            dark,
        );
    }

    // Lamps
    c.convex(a.head, Color32::from_rgb(38, 45, 54));
    let inner = |points: &[(f32, f32)], k: f32| -> Vec<(f32, f32)> {
        let n = points.len() as f32;
        let (x, z) = points
            .iter()
            .fold((0.0, 0.0), |s, q| (s.0 + q.0 / n, s.1 + q.1 / n));
        points
            .iter()
            .map(|q| (mix(x, q.0, k), mix(z, q.1, k)))
            .collect()
    };
    c.convex(&inner(a.head, 0.74), Color32::from_rgb(196, 214, 230));
    c.convex(&inner(a.head, 0.40), Color32::from_rgb(250, 253, 255));
    c.convex(a.tail, Color32::from_rgb(122, 16, 24));
    c.convex(&inner(a.tail, 0.66), Color32::from_rgb(238, 52, 58));

    // Wheel openings, limited to the part above the lower edge of the body
    let arch = radius + 0.068;
    for x in [0.0, rear] {
        let from = ((a.trim - 0.07 - radius) / arch).clamp(-0.9, 0.9).asin();
        let points: Vec<(f32, f32)> = (0..=36)
            .map(|k| {
                let t = mix(from, PI - from, k as f32 / 36.0);
                (x + arch * t.cos(), radius + arch * t.sin())
            })
            .collect();
        if a.clad {
            let wide: Vec<_> = points
                .iter()
                .map(|q| (x + (q.0 - x) * 1.10, radius + (q.1 - radius) * 1.10))
                .collect();
            c.convex(&wide, dark);
        }
        c.convex(&points, Color32::from_rgb(8, 10, 12));
        if !a.clad {
            let lip: Vec<_> = points.into_iter().filter(|q| q.1 > a.trim).collect();
            c.line(&lip, 0.014, shade(color, 1.12));
        }
        wheel(&c, x, radius, a.spokes, fine);
    }

    // Mirror
    let [x, z] = a.mirror;
    c.convex(
        &[
            (x + 0.085, z + 0.015),
            (x + 0.055, z + 0.090),
            (x - 0.070, z + 0.105),
            (x - 0.085, z + 0.020),
            (x - 0.040, z - 0.010),
        ],
        shade(color, 0.80),
    );
    c.line(
        &[(x + 0.040, z + 0.088), (x - 0.064, z + 0.100)],
        0.012,
        white(light),
    );

    // The edge line also smooths the borders of the filled bands. It follows the colour of the trim.
    let split = |low: bool| -> Vec<(f32, f32)> {
        outline
            .iter()
            .filter(|q| (q.y <= a.trim) == low)
            .map(|q| (q.x, q.y))
            .collect()
    };
    let width = 0.018_f32.max(1.0 / scale);
    c.line(&split(false), width, shade(color, 0.62));
    let (front, back): (Vec<_>, Vec<_>) = split(true).into_iter().partition(|q| q.0 > 0.0);
    for part in [front, back] {
        c.line(&part, width, Color32::from_rgb(44, 50, 58));
    }
    let top: Vec<(f32, f32)> = outline
        .iter()
        .filter(|q| q.y > belt(q.x) - 0.06 && q.x < nose - 0.25 && q.x > tail + 0.2)
        .map(|q| (q.x, q.y - 0.016))
        .collect();
    c.line(&top, 0.014, white(0.9 * light));
}

fn wheel(c: &Canvas<'_>, x: f32, r: f32, spokes: usize, fine: bool) {
    c.disc(x, r, r, Color32::from_rgb(20, 22, 25));
    c.ring(x, r, r - 0.008, 0.012, Color32::from_rgb(58, 64, 72));
    let rim = r * 0.735;
    c.disc(x, r, rim, Color32::from_rgb(33, 37, 43));
    c.disc(x, r, rim * 0.70, Color32::from_rgb(84, 90, 97));
    c.disc(x, r, rim * 0.62, Color32::from_rgb(48, 53, 60));
    let polar = |radius: f32, angle: f32| (x + radius * angle.cos(), r + radius * angle.sin());
    let silver = Color32::from_rgb(196, 204, 213);
    for k in 0..spokes {
        let middle = PI / 2.0 + k as f32 / spokes as f32 * TAU;
        let wide = 1.0 / spokes as f32;
        let (hub, tip) = (0.95 * wide.min(0.22) / 0.2, 0.90 * wide.min(0.22));
        // Light falls from above, so spokes facing up are brighter.
        let k = 0.80 + 0.22 * middle.sin();
        c.convex(
            &[
                polar(rim * 0.16, middle - hub),
                polar(rim * 0.96, middle - tip),
                polar(rim * 0.96, middle + tip),
                polar(rim * 0.16, middle + hub),
            ],
            shade(silver, k),
        );
        if fine && spokes < 8 {
            c.convex(
                &[
                    polar(rim * 0.42, middle - 0.035),
                    polar(rim * 0.93, middle - 0.45 * tip),
                    polar(rim * 0.93, middle + 0.45 * tip),
                    polar(rim * 0.42, middle + 0.035),
                ],
                Color32::from_rgb(38, 42, 49),
            );
        }
    }
    c.ring(x, r, rim, 0.024, silver);
    c.disc(x, r, rim * 0.20, shade(silver, 0.72));
    c.disc(x, r, rim * 0.11, Color32::from_rgb(34, 38, 44));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Context, RawInput};

    #[test]
    fn the_reference_vehicle_has_its_own_drawing_in_its_listed_size() {
        let ctx = Context::default();
        let shapes = |rect: Rect, f: &dyn Fn(&Painter, Rect)| {
            let out = ctx.run(RawInput::default(), |ctx| {
                f(&ctx.layer_painter(egui::LayerId::background()), rect);
            });
            let shapes = out.shapes.into_iter().map(|s| s.shape);
            shapes.collect::<Vec<_>>()
        };
        let params = vms_vehicle::ioniq5();
        let size = params.vehicle_size();
        let outline = smooth(REFERENCE.outline);
        let (tail, nose, roof) = outline.iter().fold((0.0_f32, 0.0_f32, 0.0_f32), |s, p| {
            (s.0.min(p.x), s.1.max(p.x), s.2.max(p.y))
        });
        for (drawn, listed) in [
            (nose - tail, size.length_m),
            (roof, size.height_m),
            (nose, size.front_overhang_m),
        ] {
            assert!((drawn - listed as f32).abs() < 0.01, "{drawn} {listed}");
        }
        for (w, h) in [(160.0, 60.0), (280.0, 100.0), (90.0, 80.0), (104.0, 44.0)] {
            let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(w, h));
            for enabled in [false, true] {
                let own = shapes(rect, &|p, r| paint_params(p, r, &params, enabled));
                assert!(own.len() > 30);
                for shape in &own {
                    let bounds = shape.visual_bounding_rect();
                    assert!(rect.expand(1.0).contains_rect(bounds), "{bounds:?}");
                }
                let suv = VehicleKind::Suv;
                let shared = shapes(rect, &|p, r| paint(p, r, suv, color(suv), enabled));
                assert!(own != shared);
                // Without the variant the drawing of the kind is used, unchanged.
                for kind in VehicleKind::ALL {
                    let plain = vms_vehicle::catalog::Design::standard(kind).params();
                    let new = shapes(rect, &|p, r| paint_params(p, r, &plain, enabled));
                    let old = shapes(rect, &|p, r| paint(p, r, kind, color(kind), enabled));
                    assert!(new == old, "{kind:?}");
                }
            }
        }
    }

    #[test]
    fn drawings_match_the_catalog_and_stay_inside_their_card() {
        let ctx = Context::default();
        for kind in VehicleKind::ALL {
            let size = kind.size();
            let outline = smooth(art(kind).outline);
            let (tail, nose, roof) = outline.iter().fold((0.0_f32, 0.0_f32, 0.0_f32), |s, p| {
                (s.0.min(p.x), s.1.max(p.x), s.2.max(p.y))
            });
            for (drawn, listed) in [
                (nose - tail, size.length_m),
                (roof, size.height_m),
                (nose, size.front_overhang_m),
            ] {
                assert!(
                    (drawn - listed as f32).abs() < 0.03,
                    "{kind:?} {drawn} {listed}"
                );
            }
            for (w, h) in [(160.0, 60.0), (280.0, 100.0), (90.0, 80.0)] {
                for enabled in [false, true] {
                    let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(w, h));
                    let out = ctx.run(RawInput::default(), |ctx| {
                        let layer = egui::LayerId::background();
                        paint(&ctx.layer_painter(layer), rect, kind, color(kind), enabled);
                    });
                    assert!(out.shapes.len() > 30);
                    for shape in out.shapes {
                        let bounds = shape.shape.visual_bounding_rect();
                        assert!(bounds.is_finite(), "{kind:?}");
                        assert!(
                            rect.expand(1.0).contains_rect(bounds),
                            "{kind:?} {bounds:?}"
                        );
                    }
                }
            }
        }
    }
}
