//! Drawable surface of a road table at true scale.
//!
//! The model reads the table by the global x of each wheel and by the side of the vehicle, not by
//! global y. One surface can stand for that only while the left and right wheels keep apart, so the
//! surface is built from the driven path and then compared with every height the model used.
use vms_runner::full::Sample;
use vms_vehicle::{Params, idx, profile::Profile};

/// Lateral section at one x: heights and slopes along x on both sides, and the line between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub x: f32,
    pub left: f32,
    pub left_slope: f32,
    pub right: f32,
    pub right_slope: f32,
    pub middle: f32,
}

impl Row {
    /// Floats per row in the vertex buffer.
    pub const LEN: usize = 6;
    pub fn floats(&self) -> [f32; Self::LEN] {
        [
            self.x,
            self.left,
            self.left_slope,
            self.right,
            self.right_slope,
            self.middle,
        ]
    }
}

/// Width over which the outer edges return to the flat ground.
pub const SKIRT: f32 = 0.6;
/// Flat outermost strip that overlaps the ground.
pub const LIP: f32 = 0.1;
/// Largest accepted difference from the model's road height, m.
const LIMIT: f64 = 1e-3;
/// Interpolation error between drawn rows near the vehicle and far away, m.
const NEAR_ERROR: f64 = 2e-4;
const FAR_ERROR: f64 = 1e-2;
/// The table is drawn this far beyond the driven path.
const REACH: f64 = 400.0;

pub struct Road {
    pub rows: Vec<Row>,
    /// Indices of the rows that are enough at a distance.
    pub coarse: Vec<u32>,
    /// First and last x, right and left edge.
    pub area: [f32; 4],
    /// Half width of the slope between the two sides.
    pub blend: f32,
    pub highest: f32,
    /// Largest difference from the model over all samples and wheels.
    #[cfg(test)]
    pub error: f64,
}

/// Position of a wheel exactly as in the vehicle model.
pub fn wheel(params: &Params, sample: &Sample, i: usize) -> [f64; 2] {
    let s = &sample.state;
    let (sin, cos) = s[idx::YAW].sin_cos();
    let x = if i < 2 { params.a_m } else { -params.b_m };
    let y = if i.is_multiple_of(2) { 0.5 } else { -0.5 } * params.track_m;
    [s[idx::X] + x * cos - y * sin, s[idx::Y] + x * sin + y * cos]
}

/// Line between the paths of the left and the right wheels.
struct Divide {
    start: f64,
    middle: Vec<f64>,
}

impl Divide {
    const STEP: f64 = 0.25;

    /// Also returns the smallest gap between the paths where the two sides differ in height.
    fn new(params: &Params, table: &Profile, samples: &[Sample], span: [f64; 2]) -> (Self, f64) {
        let start = span[0] - Self::STEP;
        let count = ((span[1] - start) / Self::STEP).ceil() as usize + 2;
        // Highest right wheel and lowest left wheel in each bin
        let mut bins = vec![[f64::NEG_INFINITY, f64::INFINITY]; count];
        for sample in samples {
            for i in 0..4 {
                let [x, y] = wheel(params, sample, i);
                let bin = ((x - start) / Self::STEP).round() as usize;
                // Neighbours too, because the line is interpolated between bins.
                for b in &mut bins[bin.saturating_sub(1)..=(bin + 1).min(count - 1)] {
                    if i.is_multiple_of(2) {
                        b[1] = b[1].min(y);
                    } else {
                        b[0] = b[0].max(y);
                    }
                }
            }
        }
        let mut gap = f64::INFINITY;
        let mut middle: Vec<Option<f64>> = Vec::with_capacity(count);
        for (k, [right, left]) in bins.into_iter().enumerate() {
            if !(right.is_finite() && left.is_finite()) {
                middle.push(None);
                continue;
            }
            middle.push(Some(0.5 * (right + left)));
            let at = start + k as f64 * Self::STEP - params.a_m;
            let differs = (-4..=4).any(|j| {
                let d = at + f64::from(j) * 0.25 * Self::STEP;
                (table.sample(d, true).0 - table.sample(d, false).0).abs() > 1e-5
            });
            if differs {
                gap = gap.min(left - right);
            }
        }
        // Places without wheels continue the nearest known line.
        let mut last = middle.iter().flatten().next().copied().unwrap_or(0.0);
        let middle = middle
            .into_iter()
            .map(|m| {
                last = m.unwrap_or(last);
                last
            })
            .collect();
        (Self { start, middle }, gap)
    }

    fn at(&self, x: f64) -> f64 {
        let t = ((x - self.start) / Self::STEP).clamp(0.0, (self.middle.len() - 1) as f64);
        let k = (t as usize).min(self.middle.len() - 2);
        self.middle[k] + (self.middle[k + 1] - self.middle[k]) * (t - k as f64)
    }
}

/// Drops rows that a straight line between the kept ones reproduces within `error`.
fn thin(rows: &[Row], error: f64) -> Vec<u32> {
    // The line between the sides needs centimetres only.
    let values = |r: &Row| [r.left, r.right, 0.02 * r.middle].map(f64::from);
    let mut kept = vec![0_u32];
    let mut open = [[f64::NEG_INFINITY, f64::INFINITY]; 3];
    let mut from = 0;
    let mut k = 1;
    while k < rows.len() {
        let run = f64::from(rows[k].x) - f64::from(rows[from].x);
        let (a, b) = (values(&rows[from]), values(&rows[k]));
        let fits = (0..3).all(|j| {
            let slope = (b[j] - a[j]) / run;
            slope >= open[j][0] && slope <= open[j][1]
        });
        if (fits && run < 20.0) || k == from + 1 {
            for j in 0..3 {
                open[j][0] = open[j][0].max((b[j] - a[j] - error) / run);
                open[j][1] = open[j][1].min((b[j] - a[j] + error) / run);
            }
            k += 1;
        } else {
            from = k - 1;
            kept.push(from as u32);
            open = [[f64::NEG_INFINITY, f64::INFINITY]; 3];
        }
    }
    if rows.len() > 1 {
        kept.push(rows.len() as u32 - 1);
    }
    kept
}

impl Road {
    /// Returns nothing when a single surface would differ from what the model used.
    pub fn new(
        params: &Params,
        table: &Profile,
        samples: &[Sample],
        tyre_width: f64,
        open: bool,
    ) -> Option<Self> {
        let mut path = [f64::INFINITY, f64::NEG_INFINITY];
        let mut side = path;
        let mut turned = 0.0_f64;
        for sample in samples {
            turned = turned.max(sample.state[idx::YAW].abs());
            for i in 0..4 {
                let [x, y] = wheel(params, sample, i);
                path = [path[0].min(x), path[1].max(x)];
                side = [side[0].min(y), side[1].max(y)];
            }
        }
        // Not a number or no sample at all, or a path that no table covers sensibly
        if !(path[1] - path[0]).is_finite() || !turned.is_finite() || path[1] - path[0] > 2e4 {
            return None;
        }
        let half = 0.5 * tyre_width;
        let (divide, gap) = Divide::new(params, table, samples, path);
        let blend = if gap.is_finite() {
            // The tyres need level ground across their width, and "left" loses its meaning in a
            // sharp turn.
            let room = 0.5 * gap - half - 0.02;
            if room < 0.08 || turned > std::f64::consts::FRAC_PI_4 {
                return None;
            }
            room.min(0.30)
        } else {
            0.10
        };
        let rows = Self::rows(params, table, &divide, path);
        let kept = thin(&rows, NEAR_ERROR);
        let mut rows: Vec<Row> = kept.into_iter().map(|k| rows[k as usize]).collect();
        let last = *rows.last()?;
        if last.left != 0.0 || last.right != 0.0 {
            // The model keeps the last height for ever.
            if f64::from(last.x) >= table.length_m() + params.a_m - 1e-3 {
                let far = Row {
                    x: last.x + 3000.0,
                    left_slope: 0.0,
                    right_slope: 0.0,
                    ..last
                };
                rows.push(far);
            }
            let end = *rows.last()?;
            rows.push(Row {
                x: end.x + 0.05,
                left: 0.0,
                right: 0.0,
                ..end
            });
        }
        let coarse = thin(&rows, FAR_ERROR);
        let margin = f64::from(SKIRT + LIP) + half;
        let (right, left) = if open {
            (side[0] - margin - 3.0, side[1] + margin + 3.0)
        } else {
            // One lane of the straight road
            (
                (side[0] - margin - 0.1).min(-3.3),
                (side[1] + margin + 0.1).max(3.3),
            )
        };
        let road = Self {
            area: [rows[0].x, rows.last()?.x, right as f32, left as f32],
            highest: rows.iter().map(|r| r.left.max(r.right)).fold(0.0, f32::max),
            rows,
            coarse,
            blend: blend as f32,
            #[cfg(test)]
            error: 0.0,
        };
        let error = road.worst(params, samples, half);
        #[cfg(test)]
        let road = Self { error, ..road };
        (error <= LIMIT).then_some(road)
    }

    /// Table intervals split until straight pieces follow the cubic.
    fn rows(params: &Params, table: &Profile, divide: &Divide, path: [f64; 2]) -> Vec<Row> {
        let (h, nodes) = (table.spacing_m(), table.nodes());
        let row = |d: f64| {
            let ((left, left_slope), (right, right_slope)) =
                (table.sample(d, true), table.sample(d, false));
            let x = d + params.a_m;
            Row {
                x: x as f32,
                left: left as f32,
                left_slope: left_slope as f32,
                right: right as f32,
                right_slope: right_slope as f32,
                middle: divide.at(x) as f32,
            }
        };
        // Starts on the flat ground just before the table.
        let mut rows = vec![row(-0.2), row(0.0)];
        let last = nodes.len() - 1;
        let end = ((path[1] + REACH - params.a_m) / h).ceil().max(1.0) as usize;
        for (i, pair) in nodes.windows(2).enumerate().take(end.min(last)) {
            let at = i as f64 * h;
            let near = at + h + params.a_m > path[0] - 5.0 && at + params.a_m < path[1] + 5.0;
            let bend = [0, 2]
                .into_iter()
                .map(|j| {
                    let rise = pair[1][j] - pair[0][j];
                    let (b, e) = (h * pair[0][j + 1], h * pair[1][j + 1]);
                    let (c, d) = (3.0 * rise - 2.0 * b - e, b + e - 2.0 * rise);
                    (2.0 * c).abs().max((2.0 * c + 6.0 * d).abs())
                })
                .fold(0.0, f64::max);
            let error = if near {
                0.5 * NEAR_ERROR
            } else {
                0.2 * FAR_ERROR
            };
            let pieces = (bend / (8.0 * error)).sqrt().ceil().clamp(1.0, 64.0) as usize;
            rows.extend((1..=pieces).map(|k| row(at + h * k as f64 / pieces as f64)));
        }
        rows
    }

    /// Drawn height, by the same rule as `vs_road` in the shader.
    pub fn height(&self, x: f64, y: f64) -> f64 {
        let k = self.rows.partition_point(|r| f64::from(r.x) <= x);
        if k == 0 || k == self.rows.len() {
            return 0.0;
        }
        let (a, b) = (&self.rows[k - 1], &self.rows[k]);
        let t = (x - f64::from(a.x)) / (f64::from(b.x) - f64::from(a.x));
        let mix = |a: f32, b: f32| f64::from(a) + (f64::from(b) - f64::from(a)) * t;
        let step = |v: f64| {
            let v = v.clamp(0.0, 1.0);
            v * v * (3.0 - 2.0 * v)
        };
        let blend = f64::from(self.blend);
        let part = step((y - mix(a.middle, b.middle) + blend) / (2.0 * blend));
        let (left, right) = (mix(a.left, b.left), mix(a.right, b.right));
        let edge = (y - f64::from(self.area[2])).min(f64::from(self.area[3]) - y);
        let skirt = step((edge - f64::from(LIP)) / f64::from(SKIRT));
        (right + (left - right) * part) * skirt
    }

    /// Largest difference from the model under the middle and both edges of every tyre.
    fn worst(&self, params: &Params, samples: &[Sample], half: f64) -> f64 {
        let mut worst = 0.0_f64;
        for sample in samples {
            let used = sample.obs.road_m;
            for (i, used) in used.into_iter().enumerate() {
                let [x, y] = wheel(params, sample, i);
                for across in [-half, 0.0, half] {
                    worst = worst.max((self.height(x, y + across) - used).abs());
                }
            }
        }
        worst
    }

    /// Rows to draw for a camera at `x`: coarse, fine, coarse. The parts share their end rows.
    pub fn parts(&self, x: f32) -> [std::ops::Range<u32>; 3] {
        let last = self.coarse.len() - 1;
        let at = |k: usize| self.rows[self.coarse[k] as usize].x;
        let mut reach = 120.0;
        loop {
            let from = self
                .coarse
                .partition_point(|&k| self.rows[k as usize].x <= x - reach)
                .saturating_sub(1);
            let to = self
                .coarse
                .partition_point(|&k| self.rows[k as usize].x < x + reach)
                .min(last);
            // Very fine tables get a shorter detailed part.
            if self.coarse[to] - self.coarse[from] <= 24_000 || reach < 15.0 {
                debug_assert!(at(from) <= at(to));
                return [
                    0..from as u32,
                    self.coarse[from]..self.coarse[to],
                    to as u32..last as u32,
                ];
            }
            reach *= 0.5;
        }
    }
}
