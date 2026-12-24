//! Paints the record of a side view from the shadow to the edge line.
use super::{
    super::Vehicle,
    Roof, SideView,
    canvas::{Canvas, black, mix, shade, step, white},
};
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2};
use std::f32::consts::{PI, TAU};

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

/// Trim, cladding and other dark parts.
const DARK: Color32 = Color32::from_rgb(40, 45, 52);
/// Opacity of the lines on which light falls.
const LIGHT: f32 = 0.50;

pub fn paint(p: &Painter, rect: Rect, vehicle: &Vehicle) {
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let a = &vehicle.side;
    let (tail, nose, roof) = a.outline.extent();
    // One scale for all kinds keeps their sizes comparable on neighbouring cards.
    let scale = (rect.width() * 0.94 / 5.60).min(rect.height() * 0.86 / 1.90);
    let height = 0.5 * (rect.height() + roof * scale);
    let drawing = Drawing {
        c: Canvas {
            p,
            origin: pos2(
                rect.center().x - 0.5 * (nose + tail) * scale,
                rect.top() + height.min(rect.height() - 0.09 * scale),
            ),
            scale,
        },
        a,
        outline: a.outline.smooth(),
        color: vehicle.color,
        tail,
        nose,
        rear: -vehicle.size.wheelbase_m as f32,
        radius: vehicle.size.wheel_radius_m as f32,
        fine: scale > 38.0,
    };
    // From the back to the front
    drawing.shadow();
    drawing.roof();
    drawing.body();
    drawing.windows();
    drawing.doors();
    drawing.bed();
    drawing.lamps();
    drawing.wheels();
    drawing.mirror();
    drawing.edges();
}

/// What the parts of one drawing share. x is 0 at the front axle.
#[derive(Clone, Copy)]
struct Drawing<'a> {
    c: Canvas<'a>,
    a: &'a SideView,
    outline: &'a [Pos2],
    color: Color32,
    /// Ends of the outline.
    tail: f32,
    nose: f32,
    /// Rear axle.
    rear: f32,
    /// Radius of the wheels.
    radius: f32,
    /// Large enough for thin lines.
    fine: bool,
}

impl Drawing<'_> {
    /// Soft contact shadow, and the dark floor and wheel housings behind the body.
    fn shadow(self) {
        let Self {
            c,
            a,
            tail,
            nose,
            rear,
            ..
        } = self;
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
        c.p.add(Shape::mesh(shadow));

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
    }

    /// Wing, spoiler or rails, which the body partly hides.
    fn roof(self) {
        let Self {
            c,
            a,
            outline,
            color,
            tail,
            ..
        } = self;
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
    }

    /// Painted body. The bands imitate a sky reflection above and a dark road reflection below.
    fn body(self) {
        let Self {
            c,
            a,
            outline,
            color,
            tail,
            nose,
            ..
        } = self;
        let paint_at = |x: f32, z: f32| {
            let shoulder = a.window_line(x) - 0.075;
            let t = (z - a.trim) / (shoulder - a.trim);
            let k = if t < 1.0 {
                let low = mix(0.46, 0.66, step(0.0, 0.42, t));
                let door = mix(low, 0.93, step(0.40, 0.74, t));
                mix(door, 1.10, step(0.80, 1.0, t))
            } else {
                mix(1.24, 1.02, step(0.0, 0.10, z - shoulder))
                    + 0.20 * step(0.12, 0.6, z - shoulder)
            };
            let ends = step(0.0, 0.42, nose - x) * step(0.0, 0.40, x - tail);
            shade(color, k * mix(0.74, 1.0, ends))
        };
        c.fill(outline, 40, paint_at);

        // Dark lower trim, clipped to the outline by filling the same bands again
        let lower: Vec<Pos2> = outline.iter().map(|q| pos2(q.x, q.y.min(a.trim))).collect();
        c.fill(&lower, 3, |_, z| {
            shade(DARK, mix(0.72, 1.12, (z / a.trim).min(1.0)))
        });
    }

    /// Windows follow the roof edge and are cut by leaning pillars.
    fn windows(self) {
        let Self { c, a, outline, .. } = self;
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
                let bottom = a.window_line(x) + gap;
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
                let v = |lo: f32, hi: f32| {
                    (mix(lo, hi, tone) + 62.0 * streak * mix(0.5, 1.0, tone)) as u8
                };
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
        c.p.add(Shape::mesh(glass));
        for around in surrounds {
            c.p.add(Shape::closed_line(
                around,
                Stroke::new(c.width(0.030), Color32::from_rgb(12, 15, 19)),
            ));
        }
    }

    /// Shut lines, creases and handles.
    fn doors(self) {
        let Self {
            c,
            a,
            outline,
            color,
            tail,
            rear,
            radius,
            fine,
            ..
        } = self;
        let seam = shade(color, 0.34);
        for d in a.doors {
            // Rear doors next to a wheel end above its opening.
            let near = (d[0] - rear).abs() < radius + 0.16;
            let end = if near { radius + 0.36 } else { a.trim + 0.05 };
            let start = a.window_line(d[0]);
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
                    (x, a.window_line(x) - drop)
                })
                .collect()
        };
        c.line(&run(0.42, tail + 0.30, 0.085), 0.013, white(LIGHT));
        if fine {
            c.line(&run(-0.50, rear + 0.50, 0.33), 0.010, white(0.5 * LIGHT));
            c.line(&run(-0.50, rear + 0.50, 0.346), 0.010, black(0.28));
            // Bonnet and boot lines
            let (z, _) = upper(outline, 0.30);
            c.line(
                &[(0.62, z - 0.085), (0.05, a.window_line(0.0) - 0.005)],
                0.008,
                seam,
            );
        }
        for &x in a.handles {
            let z = a.window_line(x) - 0.155;
            c.line(&[(x - 0.085, z), (x + 0.085, z)], 0.034, shade(color, 0.45));
            c.line(
                &[(x - 0.080, z + 0.008), (x + 0.080, z + 0.008)],
                0.016,
                shade(color, 1.45),
            );
        }
    }

    /// Cargo bed with side steps and bumpers, or the lower air intake seen edge-on.
    fn bed(self) {
        let Self {
            c,
            a,
            tail,
            nose,
            rear,
            fine,
            ..
        } = self;
        if let Some(bed) = &a.bed {
            c.line(
                &[bed.gap, (bed.gap.0, a.trim)],
                0.026,
                Color32::from_rgb(13, 15, 19),
            );
            c.line(&[bed.rim, (tail + 0.06, bed.rim_rear)], 0.034, DARK);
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
                DARK,
            );
        }
    }

    fn lamps(self) {
        let Self { c, a, .. } = self;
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
    }

    /// Wheel openings, limited to the part above the lower edge of the body, and the wheels.
    fn wheels(self) {
        let Self {
            c,
            a,
            color,
            rear,
            radius,
            fine,
            ..
        } = self;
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
                c.convex(&wide, DARK);
            }
            c.convex(&points, Color32::from_rgb(8, 10, 12));
            if !a.clad {
                let lip: Vec<_> = points.into_iter().filter(|q| q.1 > a.trim).collect();
                c.line(&lip, 0.014, shade(color, 1.12));
            }
            wheel(&c, x, radius, a.spokes, fine);
        }
    }

    fn mirror(self) {
        let Self { c, a, color, .. } = self;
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
            white(LIGHT),
        );
    }

    /// The edge line also smooths the borders of the filled bands. It follows the colour of the trim.
    fn edges(self) {
        let Self {
            c,
            a,
            outline,
            color,
            tail,
            nose,
            ..
        } = self;
        let split = |low: bool| -> Vec<(f32, f32)> {
            outline
                .iter()
                .filter(|q| (q.y <= a.trim) == low)
                .map(|q| (q.x, q.y))
                .collect()
        };
        let width = 0.018_f32.max(1.0 / c.scale);
        c.line(&split(false), width, shade(color, 0.62));
        let (front, back): (Vec<_>, Vec<_>) = split(true).into_iter().partition(|q| q.0 > 0.0);
        for part in [front, back] {
            c.line(&part, width, Color32::from_rgb(44, 50, 58));
        }
        let top: Vec<(f32, f32)> = outline
            .iter()
            .filter(|q| q.y > a.window_line(q.x) - 0.06 && q.x < nose - 0.25 && q.x > tail + 0.2)
            .map(|q| (q.x, q.y - 0.016))
            .collect();
        c.line(&top, 0.014, white(0.9 * LIGHT));
    }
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
