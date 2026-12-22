//! Road profiles as a uniform table of left and right heights over distance.
//!
//! Distance is `X_wheel - a_m`: zero at the front axle at time zero, positive
//! ahead, independent of speed. Heights are up-positive metres and slopes are
//! derivatives along global x. `ROAD.md` holds the equations, the file format
//! and the limits.

mod spec;
mod synth;

pub use spec::{Component, ProfileSpec};

/// Largest number of table nodes.
pub const MAX_NODES: usize = 65_536;
/// Largest height magnitude anywhere on the profile, m.
pub const MAX_HEIGHT_M: f64 = 0.3;
/// Largest slope magnitude for the point-contact tire model.
pub const MAX_SLOPE: f64 = 0.5;
/// Allowance for rounding when comparing with the two limits above.
const ROUNDING: f64 = 1e-9;

/// Piecewise cubic Hermite road for the left and right wheels.
///
/// The road is flat at zero before the table and keeps the last height after
/// it. Height and slope come from the same polynomial, so both are continuous
/// and exactly consistent.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    spacing_m: f64,
    nodes: Vec<[f64; 4]>,
}

/// Cubic on one interval in `u` from 0 to 1: `a + u (b + u (c + u d))`.
struct Cubic {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
}

impl Cubic {
    fn new(from: &[f64; 4], to: &[f64; 4], left: bool, spacing_m: f64) -> Self {
        let i = if left { 0 } else { 2 };
        let rise = to[i] - from[i];
        let (b, end) = (spacing_m * from[i + 1], spacing_m * to[i + 1]);
        Self {
            a: from[i],
            b,
            c: 3.0 * rise - 2.0 * b - end,
            d: b + end - 2.0 * rise,
        }
    }

    fn height(&self, u: f64) -> f64 {
        self.a + u * (self.b + u * (self.c + u * self.d))
    }

    /// Derivative with respect to `u`.
    fn rate(&self, u: f64) -> f64 {
        self.b + u * (2.0 * self.c + u * 3.0 * self.d)
    }

    /// Largest magnitudes of the height and of the rate on the interval.
    fn peaks(&self) -> (f64, f64) {
        let inside = |u: &f64| *u > 0.0 && *u < 1.0;
        // Zeros of the rate, without subtracting nearly equal numbers.
        let root = self.c * self.c - 3.0 * self.d * self.b;
        let q = -(self.c + root.max(0.0).sqrt().copysign(self.c));
        let height = [0.0, 1.0, q / (3.0 * self.d), self.b / q]
            .iter()
            .filter(|u| **u == 0.0 || **u == 1.0 || inside(u))
            .fold(0.0, |peak: f64, u| peak.max(self.height(*u).abs()));
        let rate = [0.0, 1.0, -self.c / (3.0 * self.d)]
            .iter()
            .filter(|u| **u == 0.0 || **u == 1.0 || inside(u))
            .fold(0.0, |peak: f64, u| peak.max(self.rate(*u).abs()));
        (height, rate)
    }
}

/// Checks one named value against an inclusive range; rejects NaN.
fn within(name: &str, value: f64, low: f64, high: f64) -> Result<(), String> {
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "{name} must be between {low} and {high}, got {value}"
        ))
    }
}

fn check_spacing(spacing_m: f64) -> Result<(), String> {
    within("spacing_m", spacing_m, 0.001, 1.0)
}

impl Profile {
    /// Builds a profile from `[left height, left slope, right height, right
    /// slope]` nodes, for example to reload [`Profile::nodes`]. Applies every
    /// height, slope and end condition, also between the nodes.
    pub fn from_nodes(spacing_m: f64, nodes: Vec<[f64; 4]>) -> Result<Self, String> {
        check_spacing(spacing_m)?;
        if !(2..=MAX_NODES).contains(&nodes.len()) {
            return Err(format!(
                "the road table needs 2 to {MAX_NODES} nodes, got {}",
                nodes.len()
            ));
        }
        if let Some(i) = nodes
            .iter()
            .position(|node| node.iter().any(|value| !value.is_finite()))
        {
            return Err(format!("road node {i} is not finite"));
        }
        if nodes[0] != [0.0; 4] {
            return Err("the road must start with zero height and slope at distance 0".into());
        }
        // Reject impossible endpoints before forming the polynomial.
        // Very large but finite values can overflow coefficient arithmetic.
        for (i, node) in nodes.iter().enumerate() {
            for (j, side) in [(0, "left"), (2, "right")] {
                if node[j].abs() > MAX_HEIGHT_M + ROUNDING {
                    return Err(format!(
                        "the {side} road height exceeds {MAX_HEIGHT_M} m at node {i}"
                    ));
                }
                if node[j + 1].abs() > MAX_SLOPE + ROUNDING {
                    return Err(format!(
                        "the {side} road is too steep at node {i}, slope limit {MAX_SLOPE}"
                    ));
                }
            }
        }
        let last = nodes[nodes.len() - 1];
        if last[1] != 0.0 || last[3] != 0.0 {
            return Err("the road must end with zero slope".into());
        }
        for (i, pair) in nodes.windows(2).enumerate() {
            for (left, side) in [(true, "left"), (false, "right")] {
                let (height, rate) = Cubic::new(&pair[0], &pair[1], left, spacing_m).peaks();
                let slope = rate / spacing_m;
                let at = i as f64 * spacing_m;
                if height > MAX_HEIGHT_M + ROUNDING {
                    return Err(format!(
                        "the {side} road height reaches {height:.4} m near {at:.3} m, limit {MAX_HEIGHT_M}"
                    ));
                }
                if slope > MAX_SLOPE + ROUNDING {
                    return Err(format!(
                        "the {side} road is too steep for point contact: slope {slope:.4} near {at:.3} m, limit {MAX_SLOPE}"
                    ));
                }
            }
        }
        Ok(Self { spacing_m, nodes })
    }

    /// Height in m and slope at `distance_m` under a left or right wheel.
    pub fn sample(&self, distance_m: f64, left: bool) -> (f64, f64) {
        if distance_m <= 0.0 {
            return (0.0, 0.0);
        }
        let last = self.nodes.len() - 1;
        if distance_m >= self.length_m() {
            return (self.nodes[last][if left { 0 } else { 2 }], 0.0);
        }
        let position = distance_m / self.spacing_m;
        let i = (position as usize).min(last - 1);
        let u = position - i as f64;
        let cubic = Cubic::new(&self.nodes[i], &self.nodes[i + 1], left, self.spacing_m);
        (cubic.height(u), cubic.rate(u) / self.spacing_m)
    }

    /// `[left height, left slope, right height, right slope]` per node.
    pub fn nodes(&self) -> &[[f64; 4]] {
        &self.nodes
    }

    pub fn spacing_m(&self) -> f64 {
        self.spacing_m
    }

    /// Distance of the last node. The road is level from here on.
    pub fn length_m(&self) -> f64 {
        (self.nodes.len() - 1) as f64 * self.spacing_m
    }

    /// Rejects steps in which a wheel would pass more than one table interval.
    /// Use the highest speed expected in the run.
    pub fn validate_step(&self, speed_mps: f64, dt_s: f64) -> Result<(), String> {
        if !speed_mps.is_finite() {
            return Err(format!("speed must be finite, got {speed_mps} m/s"));
        }
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return Err(format!("step must be positive, got {dt_s} s"));
        }
        let travel = speed_mps.abs() * dt_s;
        if travel > self.spacing_m * (1.0 + ROUNDING) {
            return Err(format!(
                "step_us is too large for the road: {travel:.4} m per step exceeds spacing_m {}",
                self.spacing_m
            ));
        }
        Ok(())
    }
}
