//! Where the simple bump is drawn. In the model it has no lateral end, and a one-sided one lifts the
//! wheels of that side of the vehicle wherever they are. The drawn strip therefore follows the path.
use super::road::wheel;
use vms_runner::full::{Case, Sample};
use vms_vehicle::{Params, Road, State, Track, idx};

/// Right and left edge of a bump across the straight road, m.
pub const WHOLE_ROAD: (f32, f32) = (-2.2, 2.2);

/// What the driven path of a run says about the ground it needs.
pub struct Path {
    pub steered: bool,
    /// Outermost positions of the vehicle to the right and to the left of the start, m.
    pub low: f64,
    pub high: f64,
}

impl Path {
    pub fn new(samples: &[Sample]) -> Self {
        let sideways = samples.iter().map(|s| s.state[idx::Y]);
        Self {
            // Read the resolved angles, because steering can also follow a time program.
            steered: samples.iter().any(|s| s.obs.steer_rad != [0.; 4]),
            low: sideways.clone().fold(0.0, f64::min),
            high: sideways.fold(0.0, f64::max),
        }
    }
}

/// The place for the whole run. It never depends on the shown moment.
pub struct Strip {
    /// Right and left edge, m.
    pub band: (f32, f32),
    /// The left and right wheels cross the same places, so no fixed strip shows the input exactly.
    pub schematic: bool,
}

impl Strip {
    /// `open` is the ground without the straight road.
    pub fn new(case: &Case, samples: &[Sample], path: &Path, open: bool) -> Self {
        let (params, road) = (&case.params, &case.input.road);
        let mut strip = Self {
            band: WHOLE_ROAD,
            schematic: false,
        };
        let Some(first) = samples.first() else {
            return strip;
        };
        strip.band = edges(params, road, &first.state, path.steered);
        if road.track == Track::Both {
            if open {
                // The model's bump has no lateral end, so the drawn one spans the whole path.
                let margin = 4.0 + 0.05 * (path.high - path.low);
                strip.band.0 = strip.band.0.min((path.low - margin) as f32);
                strip.band.1 = strip.band.1.max((path.high + margin) as f32);
            }
            return strip;
        }
        if road.height_m == 0. || !path.steered {
            return strip;
        }
        let start = params.a_m + road.front_distance_m;
        let end = start + road.length_m;
        // Innermost and outermost path of the left and of the right wheels on the bump
        let mut near = [f64::INFINITY; 2];
        let mut far = [f64::NEG_INFINITY; 2];
        for sample in samples {
            for i in 0..4 {
                let [x, y] = wheel(params, sample, i);
                if (start..=end).contains(&x) {
                    near[i % 2] = near[i % 2].min(y);
                    far[i % 2] = far[i % 2].max(y);
                }
            }
        }
        let id = usize::from(road.track == Track::Right);
        if !near[id].is_finite() {
            return strip;
        }
        let half = (0.5 * params.track_m + 0.4).max(2.2);
        let boundary = if far[1].is_finite() && near[0].is_finite() {
            strip.schematic = near[0] - far[1] < 0.25;
            near[0].midpoint(far[1])
        } else if id == 0 {
            near[0] - 0.5 * params.track_m
        } else {
            far[1] + 0.5 * params.track_m
        };
        strip.band = if id == 0 {
            (
                (boundary + 0.12).min(near[0] - 0.13) as f32,
                (boundary + half).max(far[0] + 0.2) as f32,
            )
        } else {
            (
                (boundary - half).min(near[1] - 0.2) as f32,
                (boundary - 0.12).max(far[1] + 0.13) as f32,
            )
        };
        strip
    }
}

/// Lateral edges before the path is known. The model picks wheels by vehicle side, not by global
/// position, so a steered run needs a strip that stays under the wheels the model actually lifts.
pub fn edges(params: &Params, road: &Road, state: &State, steered: bool) -> (f32, f32) {
    let half = (0.5 * params.track_m + 0.4).max(2.2);
    let (right, left) = match road.track {
        Track::Both => (-half, half),
        Track::Left => (0.12, half),
        Track::Right => (-half, -0.12),
    };
    let (right, left) = match (steered, road.track) {
        (false, _) => (right, left),
        // `Strip::new` widens this to the driven path.
        (true, Track::Both) => (-11.2, 11.2),
        // Follow the vehicle centreline to where it meets the bump.
        (true, _) => {
            let middle = params.a_m + road.front_distance_m + 0.5 * road.length_m;
            let ahead = (middle - state[idx::X]).clamp(-params.b_m - 1.0, params.a_m + 1.0);
            let center = state[idx::Y] + ahead * state[idx::YAW].clamp(-0.8, 0.8).tan();
            (right + center, left + center)
        }
    };
    (right as f32, left as f32)
}
