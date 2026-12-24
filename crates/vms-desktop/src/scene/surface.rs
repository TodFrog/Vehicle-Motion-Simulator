//! Where the two sides of the road divide, and where wheels have passed.
use super::road::wheel;
use vms_runner::full::{Case, Sample};
use vms_vehicle::Params;

/// Line between the left and the right wheels along x.
pub struct Divide {
    pub start: f32,
    pub step: f32,
    pub y: [f32; Self::LEN],
    /// Every wheel of the run is on its own side of the line.
    pub exact: bool,
}

impl Divide {
    pub const LEN: usize = 256;
    /// Soft edge between the two looks, m.
    const EDGE: f64 = 0.2;

    /// Returns nothing while both sides always have the same friction.
    pub fn new(case: &Case, samples: &[Sample]) -> Option<Self> {
        let program = case.input.controls.program.as_ref()?;
        let differs = |g: [f64; 2]| g[0] != g[1];
        if !differs(program.grip) && !program.grip_after.is_some_and(|c| differs(c.grip)) {
            return None;
        }
        Some(Self::along(&case.params, samples))
    }

    fn along(params: &Params, samples: &[Sample]) -> Self {
        let middle = |s: &Sample, front: bool| {
            let k = if front { 0 } else { 2 };
            let (a, b) = (wheel(params, s, k), wheel(params, s, k + 1));
            [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])]
        };
        let mut span = [f64::INFINITY, f64::NEG_INFINITY];
        for s in samples {
            for front in [true, false] {
                let x = middle(s, front)[0];
                span = [span[0].min(x), span[1].max(x)];
            }
        }
        if !(span[1] - span[0]).is_finite() {
            return Self {
                start: 0.0,
                step: 1.0,
                y: [0.0; Self::LEN],
                exact: false,
            };
        }
        let step = ((span[1] - span[0]) / (Self::LEN - 1) as f64).max(0.05);
        let mut sum = [[0.0_f64; 2]; Self::LEN];
        let last = Self::LEN - 1;
        for front in [true, false] {
            let mut add = |a: [f64; 2], b: [f64; 2]| {
                let (low, high) = if a[0] <= b[0] { (a, b) } else { (b, a) };
                let from = ((low[0] - span[0]) / step).ceil().max(0.0) as usize;
                let to = ((high[0] - span[0]) / step).floor().max(0.0) as usize;
                for (k, node) in sum.iter_mut().enumerate().take(to.min(last) + 1).skip(from) {
                    let run = high[0] - low[0];
                    let t = if run > 1e-9 {
                        (span[0] + k as f64 * step - low[0]) / run
                    } else {
                        0.0
                    };
                    node[0] += low[1] + (high[1] - low[1]) * t;
                    node[1] += 1.0;
                }
            };
            let first = middle(&samples[0], front);
            add(first, first);
            for pair in samples.windows(2) {
                add(middle(&pair[0], front), middle(&pair[1], front));
            }
        }
        let known = |k: usize| (sum[k][1] > 0.0).then(|| sum[k][0] / sum[k][1]);
        let mut near = (0..Self::LEN).find_map(known).unwrap_or(0.0);
        let y: [f64; Self::LEN] = std::array::from_fn(|k| {
            near = known(k).unwrap_or(near);
            near
        });
        let at = |x: f64| {
            let t = ((x - span[0]) / step).clamp(0.0, last as f64);
            let k = (t as usize).min(last - 1);
            y[k] + (y[k + 1] - y[k]) * (t - k as f64)
        };
        let exact = samples.iter().all(|s| {
            (0..4).all(|i| {
                let [x, w] = wheel(params, s, i);
                let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                side * (w - at(x)) > Self::EDGE
            })
        });
        Self {
            start: span[0] as f32,
            step: step as f32,
            y: y.map(|v| v as f32),
            exact,
        }
    }
}

/// Tracks of the four wheels over the whole run. Drawn up to the current time only.
pub struct Trail {
    /// Position, distance along the track, unit vector to the left, half width, time, contact
    /// (0 off the ground) and side (1 left, -1 right) of every cross line.
    pub rows: Vec<f32>,
    /// First row of every wheel and the end.
    first: [usize; 5],
    times: Vec<f64>,
}

impl Trail {
    /// Floats per row in the vertex buffer.
    pub const LEN: usize = 10;
    /// Longest piece on level ground, m.
    const STEP: f64 = 0.15;
    /// Rows per wheel at most.
    const MOST: f64 = 20_000.0;

    pub fn new(params: &Params, samples: &[Sample], width: f64) -> Self {
        let mut out = Self {
            rows: Vec::new(),
            first: [0; 5],
            times: Vec::new(),
        };
        for i in 0..4 {
            let path: Vec<[f64; 2]> = samples.iter().map(|s| wheel(params, s, i)).collect();
            let length: f64 = path
                .windows(2)
                .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
                .sum();
            let least = length / Self::MOST;
            let (mut along, mut kept) = (0.0, None::<usize>);
            for (k, s) in samples.iter().enumerate() {
                let height = s.obs.road_m[i];
                let depth = f64::from(u8::from(s.obs.tire_fz_n[i] > 0.0));
                let mut across = {
                    let yaw = s.state[vms_vehicle::idx::YAW];
                    [-yaw.sin(), yaw.cos()]
                };
                if let Some(j) = kept {
                    let (dx, dy) = (path[k][0] - path[j][0], path[k][1] - path[j][1]);
                    let run = dx.hypot(dy);
                    let uneven = height != 0.0 || samples[j].obs.road_m[i] != 0.0;
                    let step = if uneven { 0.04 } else { Self::STEP };
                    if run.is_nan() || run < step.max(least) {
                        continue;
                    }
                    along += run;
                    // The wheel may slide, but it always leaves its width along the path.
                    let left = [-dy / run, dx / run];
                    let turn = left[0] * across[0] + left[1] * across[1];
                    across = if turn < 0.0 {
                        [-left[0], -left[1]]
                    } else {
                        left
                    };
                }
                kept = Some(k);
                let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                let [x, y] = path[k];
                let [left_x, left_y] = across;
                let half = 0.5 * width;
                out.rows.extend(
                    [
                        x, y, height, along, left_x, left_y, half, s.time_s, depth, side,
                    ]
                    .map(|v| v as f32),
                );
                out.times.push(s.time_s);
            }
            out.first[i + 1] = out.times.len();
        }
        out
    }

    /// Pieces of every wheel's track that lie behind it at this time.
    pub fn parts(&self, time_s: f64) -> [std::ops::Range<u32>; 4] {
        std::array::from_fn(|i| {
            let (from, to) = (self.first[i], self.first[i + 1]);
            let passed = self.times[from..to].partition_point(|&t| t <= time_s);
            from as u32..(from + passed.saturating_sub(1)) as u32
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::case_with_grip as case, *};
    use vms_runner::full;

    #[test]
    fn the_line_keeps_every_wheel_on_the_side_whose_friction_it_has() {
        assert!(Divide::new(&case([0.5, 0.5], None), &[]).is_none());
        let mut c = case([1.0, 0.3], None);
        for steer in [0.0, 3.0, -3.0] {
            c.input.controls.front_steer_deg = steer;
            let samples = full::preview(&c).unwrap();
            assert!(Divide::new(&c, &samples).unwrap().exact, "{steer}");
        }
        // Driving back over the own path cannot be divided along x.
        let mut samples = full::preview(&c).unwrap();
        let half = samples.len() / 2;
        for s in &mut samples[half..] {
            s.state[vms_vehicle::idx::YAW] = 3.0;
        }
        assert!(!Divide::new(&c, &samples).unwrap().exact);
    }

    #[test]
    fn tracks_grow_with_time_and_end_at_the_wheels() {
        let c = Case::default();
        let samples = full::preview(&c).unwrap();
        let trail = Trail::new(&c.params, &samples, 0.2);
        assert_eq!(trail.rows.len(), trail.times.len() * Trail::LEN);
        assert!(trail.parts(-1.0).iter().all(|r| r.is_empty()));
        let mut before = 0;
        for s in samples.iter().step_by(40) {
            let parts = trail.parts(s.time_s);
            for (i, part) in parts.iter().enumerate() {
                let row = &trail.rows[part.end as usize * Trail::LEN..][..3];
                let [x, y] = wheel(&c.params, s, i);
                let gap = (f64::from(row[0]) - x).hypot(f64::from(row[1]) - y);
                assert!(gap < 0.3, "{gap}");
            }
            let count = parts.iter().map(|r| r.len()).sum();
            assert!(count >= before);
            before = count;
        }
        assert!(before > 100);
    }
}
