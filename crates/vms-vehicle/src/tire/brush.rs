//! Isotropic brush characteristic of the combined normalized slip, without
//! states of its own. `MODEL.md` holds the equations.

use super::{Reaction, Wheel};
use crate::Params;

#[inline]
pub(super) fn react(v: &Params, wheel: &Wheel) -> Reaction {
    let at = &wheel.contact;
    let [slip, tan_angle] = wheel.slip;
    let (load, mu, radius) = (at.load_n, at.friction, at.radius_m);
    let stiffness = v.longitudinal_stiffness_per_load;
    let cornering = if wheel.index < 2 {
        v.front_cornering_stiffness_per_load
    } else {
        v.rear_cornering_stiffness_per_load
    };
    let nx = stiffness * slip / mu;
    let ny = cornering * tan_angle / mu;
    let demand = nx.hypot(ny);
    let secant = if demand < 3.0 {
        1.0 - demand / 3.0 + demand * demand / 27.0
    } else {
        1.0 / demand
    };
    let grip = mu * load * secant;
    Reaction {
        force_n: [grip * nx, grip * ny],
        // Unlike 0.0, this keeps the sign of any zero it is added to.
        rolling_nm: -0.0,
        rolling_slope: 0.0,
        friction_slope: load * secant * stiffness * radius * radius / wheel.reference_mps,
        deflection_slope: 0.0,
        deflection_rate_mps: [0.0; 2],
        deflection_spin_m: 0.0,
        decay_per_s: [0.0; 2],
    }
}
