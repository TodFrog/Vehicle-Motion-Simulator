//! The road of the open-loop input: flat with one bump. Longer roads are
//! tables in `profile`.

use crate::range::check_ranges;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Wheels that meet the bump. Assigned by vehicle side, not by global y.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Track {
    Left,
    Right,
    #[default]
    Both,
}

/// Flat road with one raised-cosine bump across global x.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Road {
    pub track: Track,
    /// From the front axle at time zero to the start of the bump.
    pub front_distance_m: f64,
    /// Peak height; negative values describe a dip.
    pub height_m: f64,
    pub length_m: f64,
}

impl Default for Road {
    fn default() -> Self {
        Self {
            track: Track::Both,
            front_distance_m: 5.0,
            height_m: 0.05,
            length_m: 1.0,
        }
    }
}

impl Road {
    pub(crate) fn check_ranges(&self) -> Result<(), String> {
        check_ranges! { self, "", Road {
            front_distance_m: 0.0..=10_000.0,
            height_m: -0.15..=0.15,
            length_m: 0.2..=1_000.0;
            skip track
        } }
    }

    /// Height in m and slope along global x under a left or right wheel.
    /// `ahead_m` counts from the front axle at time zero.
    #[inline]
    pub(crate) fn sample(&self, ahead_m: f64, left: bool) -> (f64, f64) {
        let hit = match self.track {
            Track::Both => true,
            Track::Left => left,
            Track::Right => !left,
        };
        let along = ahead_m - self.front_distance_m;
        if !hit || along <= 0.0 || along >= self.length_m {
            return (0.0, 0.0);
        }
        let wave = 2.0 * PI / self.length_m;
        let (sin, cos) = (wave * along).sin_cos();
        let amplitude = 0.5 * self.height_m;
        (amplitude * (1.0 - cos), amplitude * wave * sin)
    }
}
