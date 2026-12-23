//! Accelerations of the car from the forces at its four corners.

use crate::types::idx::*;
use crate::{Params, State};

/// Forces and moments about the sprung centre of gravity in the heading
/// frame, summed over the wheels.
#[derive(Default)]
pub(super) struct Loads {
    pub fx: f64,
    pub fy: f64,
    /// Change of the suspension force from static equilibrium.
    pub lift: f64,
    pub roll: f64,
    pub pitch: f64,
    pub yaw: f64,
    /// Total suspension force and total contact load.
    pub suspension: f64,
    pub contact: f64,
}

/// Rates of the state from [`VX`] to [`R`].
#[inline]
pub(super) fn accelerations(v: &Params, s: &State, sum: Loads) -> [f64; 6] {
    let (vx, vy) = (s[VX], s[VY]);
    let (p, q, r) = (s[P], s[Q], s[R]);
    let radius = v.wheel_radius_m;
    let lever = v.cg_height_m - radius;
    let unsprung = 4.0 * v.unsprung_mass_kg;
    let mass = v.sprung_mass_kg + unsprung;
    // First moment of the unsprung masses about the sprung centre of gravity.
    let offset = 2.0 * v.unsprung_mass_kg * (v.a_m - v.b_m);
    let half = 0.5 * v.track_m;

    // Vertical loads act at wheels that shift sideways as the body leans.
    let roll_moment = sum.roll + s[ROLL] * (lever * sum.suspension + radius * sum.contact);
    let pitch_moment = sum.pitch + s[PITCH] * lever * sum.suspension;

    // Longitudinal and pitch accelerations: symmetric 2x2 system.
    let unsprung_px = unsprung * (vx - lever * q);
    let unsprung_py = unsprung * (vy + lever * p) + offset * r;
    let couple = unsprung * lever;
    // Applied through the sprung CG, so there is no direct pitch moment.
    let fx = v.aero.map_or(sum.fx, |aero| sum.fx + aero.drag_force_n(vx));
    let bx = fx + r * (v.sprung_mass_kg * vy + unsprung_py);
    let bq = pitch_moment - lever * r * unsprung_py;
    let pitch_inertia = v.pitch_inertia_kg_m2 + couple * lever;
    let det = mass * pitch_inertia - couple * couple;
    let dvx = (pitch_inertia * bx + couple * bq) / det;
    let dq = (couple * bx + mass * bq) / det;

    // Lateral, roll and yaw accelerations: symmetric 3x3 system, by
    // eliminating the lateral acceleration.
    let by = sum.fy - r * (v.sprung_mass_kg * vx + unsprung_px);
    let bp = roll_moment - lever * r * unsprung_px;
    let br = sum.yaw - offset * r * (vx - lever * q);
    let m22 = v.roll_inertia_kg_m2 + couple * lever - couple * couple / mass;
    let m23 = offset * lever - couple * offset / mass;
    let m33 = v.yaw_inertia_kg_m2
        + v.unsprung_mass_kg * 2.0 * (v.a_m * v.a_m + v.b_m * v.b_m + 2.0 * half * half)
        - offset * offset / mass;
    let cp = bp - couple * by / mass;
    let cr = br - offset * by / mass;
    let det = m22 * m33 - m23 * m23;
    let dp = (m33 * cp - m23 * cr) / det;
    let dr = (m22 * cr - m23 * cp) / det;
    let dvy = (by - couple * dp - offset * dr) / mass;
    let dvz = sum.lift / v.sprung_mass_kg;
    [dvx, dvy, dvz, dp, dq, dr]
}
