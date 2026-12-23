//! What the road looks like for the friction the model uses, and where wheels have passed.
//!
//! This only selects a picture. Road heights come from the road table and never from here.
use super::road::wheel;
use vms_runner::full::{Case, Sample};
use vms_vehicle::Params;

/// Weights of water, snow and ice. The rest is dry.
pub type Cover = [f32; 3];

/// Friction coefficients at which a look is complete. Between two of them both are mixed.
const DRY: f64 = 0.80;
const WET: [f64; 2] = [0.44, 0.70];
const SNOW: [f64; 2] = [0.24, 0.38];
const ICE: f64 = 0.20;

fn ramp(from: f64, to: f64, x: f64) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0) as f32
}

/// Look of one friction coefficient.
pub fn cover(mu: f64) -> Cover {
    let ice = ramp(SNOW[0], ICE, mu);
    let snow = ramp(WET[0], SNOW[1], mu) - ice;
    let wet = (ramp(DRY, WET[1], mu) - snow - ice).max(0.0);
    [wet, snow, ice]
}

/// Looks left and right of the vehicle at a time. A programmed change goes directly from the first
/// look to the last one, so a dry road that freezes does not pass through snow.
pub fn covers(case: &Case, time_s: f64) -> [Cover; 2] {
    let mu = case.params.mu;
    let Some(program) = &case.input.controls.program else {
        return [cover(mu); 2];
    };
    let now = program.grip_at(time_s);
    std::array::from_fn(|i| {
        let first = program.grip[i];
        let last = program.grip_after.map_or(first, |c| c.grip[i]);
        if first == last {
            return cover(mu * first);
        }
        let part = ((now[i] - first) / (last - first)).clamp(0.0, 1.0) as f32;
        let (a, b) = (cover(mu * first), cover(mu * last));
        std::array::from_fn(|k| a[k] + (b[k] - a[k]) * part)
    })
}

pub fn name([wet, snow, ice]: Cover) -> &'static str {
    let all = [
        (1.0 - wet - snow - ice, "마른 길"),
        (wet, "젖은 길"),
        (snow, "눈길"),
        (ice, "빙판"),
    ];
    let first = all[0];
    all.into_iter()
        .fold(first, |a, b| if b.0 > a.0 { b } else { a })
        .1
}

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
    use super::*;
    use vms_runner::full;
    use vms_vehicle::wave::{GripChange, Program};

    fn case(grip: [f64; 2], after: Option<[f64; 2]>) -> Case {
        let mut case = Case::default();
        case.input.controls.program = Some(Program {
            grip,
            grip_after: after.map(|grip| GripChange {
                start_s: 0.2,
                rise_s: 0.2,
                grip,
            }),
            ..Default::default()
        });
        case
    }

    #[test]
    fn friction_selects_the_look() {
        for (mu, expected) in [
            (1.2, "마른 길"),
            (0.95, "마른 길"),
            (0.6, "젖은 길"),
            (0.475, "젖은 길"),
            (0.3, "눈길"),
            (0.285, "눈길"),
            (0.19, "빙판"),
            (0.05, "빙판"),
        ] {
            let c = cover(mu);
            assert_eq!(name(c), expected, "{mu}");
            assert!(c.contains(&1.0) || mu > 0.8, "{mu} {c:?}");
        }
        let mut last = cover(0.0);
        for k in 0..=1000 {
            let c = cover(f64::from(k) * 0.001);
            assert!(c.iter().all(|w| (0.0..=1.0).contains(w)), "{k} {c:?}");
            assert!(c.iter().sum::<f32>() <= 1.0 + 1e-5);
            assert!((0..3).all(|i| (c[i] - last[i]).abs() < 0.04), "{k}");
            last = c;
        }
    }

    #[test]
    fn a_change_follows_the_programmed_friction_on_each_side() {
        let c = case([1.0, 1.0], Some([0.2, 0.6]));
        let names = |t| covers(&c, t).map(name);
        assert_eq!(names(0.0), ["마른 길"; 2]);
        assert_eq!(names(0.4), ["빙판", "젖은 길"]);
        let half = covers(&c, 0.3);
        assert!((half[0][2] - 0.5).abs() < 1e-5 && half[0][1] == 0.0);
        // Without a program the vehicle's own coefficient decides.
        let mut plain = Case::default();
        plain.params.mu = 0.3;
        assert_eq!(covers(&plain, 0.0).map(name), ["눈길"; 2]);
    }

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
