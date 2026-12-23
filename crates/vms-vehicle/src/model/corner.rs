//! Geometry of the corners in FL, FR, RL, RR order.

use crate::types::idx::*;
use crate::{GRAVITY, Params, State};

/// Wheel positions from the sprung centre of gravity, m: ahead and to the left.
#[inline]
pub(crate) fn positions(v: &Params) -> [[f64; 2]; 4] {
    let half = 0.5 * v.track_m;
    [
        [v.a_m, half],
        [v.a_m, -half],
        [-v.b_m, half],
        [-v.b_m, -half],
    ]
}

/// Suspension compression from static equilibrium at wheel `i`, m.
#[inline]
pub(crate) fn compression(s: &State, i: usize, [x, y]: [f64; 2]) -> f64 {
    s[WHEEL_Z + i] - (s[Z] + y * s[ROLL] - x * s[PITCH])
}

/// Static load on the more heavily loaded wheel, N.
pub(crate) fn heavier_load(v: &Params) -> f64 {
    let heavier_axle = v.a_m.max(v.b_m) / (v.a_m + v.b_m);
    GRAVITY * (0.5 * v.sprung_mass_kg * heavier_axle + v.unsprung_mass_kg)
}
