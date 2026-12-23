//! 14-degree-of-freedom full-car physics kernel (CPU, `f64`).
//!
//! Six sprung-body coordinates, four wheel heave and four wheel spin
//! coordinates. `MODEL.md` holds the equations, the state layout and the
//! limits, and is the contract that other backends implement. The hot path
//! ([`step`], [`step_rk4`], [`observe`]) neither allocates nor keeps hidden state.

pub mod catalog;
mod check;
mod model;
pub mod ports;
pub mod powertrain;
pub mod profile;
mod range;
mod road;
mod run;
mod serde_util;
pub mod suspension;
pub mod tire;
mod types;
pub mod wave;

pub use catalog::VehicleKind;

/// Korean Long Range RWD, 19-inch wheels. See docs/ioniq5.md for estimated inputs.
pub fn ioniq5() -> Params {
    catalog::Design::ioniq5().params()
}

pub use check::{bound, check_state, validate, validate_rk4};
pub use model::{
    MAX_SUBDIVISIONS, StepReport, observe_with, split, step_with, try_step_rk4_with, try_step_with,
};
pub use model::{initial, observe, rk4_substeps, step, step_rk4};
pub use ports::Environment;
pub use road::{Road, Track};
pub use run::{Method, Outcome, Stage, Stepper};
pub use suspension::Suspension;
pub use tire::Tire;
pub use types::{Aero, Controls, Input, Observations, Params, State, idx};

/// Gravitational acceleration, m/s².
pub const GRAVITY: f64 = 9.80665;
/// Spin speed over which the brake torque changes sign, rad/s.
pub const BRAKE_SPIN: f64 = 0.5;
/// Longest internal step of the explicit reference path, µs.
pub const RK4_MAX_STEP_US: u32 = 50;
/// Integrator coefficient, 1 - 1/sqrt(2).
pub const GAMMA: f64 = 1.0 - std::f64::consts::FRAC_1_SQRT_2;
