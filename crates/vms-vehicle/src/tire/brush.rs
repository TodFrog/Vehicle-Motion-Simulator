//! Isotropic brush characteristic of the combined normalized slip, without
//! states of its own. `MODEL.md` holds the equations.

use super::{Reaction, Wheel};
use crate::check::resolves;
use crate::model::heavier_load;
use crate::{BRAKE_SPIN, GRAVITY, Input, Params};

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

pub(super) fn check_step(v: &Params, dt: f64, yielding: f64) -> Result<(), String> {
    let mass = v.sprung_mass_kg + 4.0 * v.unsprung_mass_kg;
    let grip = v
        .front_cornering_stiffness_per_load
        .max(v.rear_cornering_stiffness_per_load)
        .max(v.longitudinal_stiffness_per_load);
    let slip = dt * grip * mass * GRAVITY / v.slip_speed_mps * yielding;
    resolves("low-speed tire slip", slip, 1.0)
}

pub(super) fn check_rk4(v: &Params, input: &Input, h: f64) -> Result<(), String> {
    let load = heavier_load(v);
    // Three times the static load allows for load transfer and road impacts.
    // The slip term is largest at rest; stability ends near 2.78.
    let slip = 3.0 * load * v.longitudinal_stiffness_per_load * v.wheel_radius_m.powi(2)
        / v.slip_speed_mps;
    let value = h * (slip + input.controls.brake_nm / BRAKE_SPIN) / v.wheel_spin_inertia_kg_m2;
    if value > 2.0 {
        return Err(format!(
            "wheel spin is too stiff for rk4: rate times internal step is {value:.3}, limit 2; \
             use the default integrator, a smaller brake_nm or a larger slip_speed_mps"
        ));
    }
    Ok(())
}
