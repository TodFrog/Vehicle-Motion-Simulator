//! Tire models. Each one is a file under `tire/` and a variant of [`Model`],
//! whose `match` arms list everything the solver asks of a model. The GPU, the
//! descriptions and the scenarios match on it as well, so that none of them
//! takes a new model for one that it knows.

mod brush;
mod transient;

use crate::{Input, Params};

pub use transient::{Contact, LOAD_FLOOR, ROLLING_SPIN, Response, SMALL_SLIP, Tire};

/// The model a car uses, with its coefficients.
#[derive(Clone, Copy, Debug)]
pub enum Model<'a> {
    /// Steady isotropic brush, described by `Params` itself.
    Brush(&'a Params),
    /// Front and rear transient tires.
    Transient(&'a [Tire; 2]),
}

/// One wheel at one instant.
pub(crate) struct Wheel {
    /// FL, FR, RL, RR.
    pub index: usize,
    pub contact: Contact,
    /// Slip ratio and tan(slip angle), regularized by `reference_mps`.
    pub slip: [f64; 2],
    pub reference_mps: f64,
}

/// What the tire does to the car and to the wheel, and how that changes with
/// the two states the W-method couples: spin and longitudinal deflection.
pub(crate) struct Reaction {
    /// Friction force on the car, along and to the left of the wheel.
    pub force_n: [f64; 2],
    /// Moment on the wheel besides the one of the longitudinal force, and its
    /// decrease per spin.
    pub rolling_nm: f64,
    pub rolling_slope: f64,
    /// Decrease per spin of the moment of the longitudinal force on the
    /// wheel, never negative, N m s/rad.
    pub friction_slope: f64,
    /// Change of that moment per longitudinal deflection, N.
    pub deflection_slope: f64,
    pub deflection_rate_mps: [f64; 2],
    /// Change of the longitudinal deflection rate per spin, m.
    pub deflection_spin_m: f64,
    /// Relaxation rate of each deflection, never negative.
    pub decay_per_s: [f64; 2],
}

impl Params {
    pub fn tire_model(&self) -> Model<'_> {
        match &self.tire {
            None => Model::Brush(self),
            Some(axles) => Model::Transient(axles),
        }
    }
}

impl Model<'_> {
    /// Name in plans and results.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Brush(_) => "brush",
            Self::Transient(_) => "transient_combined",
        }
    }

    #[inline]
    pub(crate) fn react(self, wheel: &Wheel) -> Reaction {
        match self {
            Self::Brush(params) => brush::react(params, wheel),
            Self::Transient(axles) => axles[wheel.index / 2].react(&wheel.contact),
        }
    }

    /// Rejects coefficients of axle `i` outside the model range.
    pub(crate) fn check_axle(self, v: &Params, i: usize, axle: &str) -> Result<(), String> {
        match self {
            // The ranges of `Params` cover it.
            Self::Brush(_) => Ok(()),
            Self::Transient(axles) => axles[i].check(v, axle),
        }
    }

    /// Rejects a step of `dt` seconds that cannot resolve the contact.
    /// `yielding` is the contact velocity per unit friction impulse, 1/kg,
    /// summed over the wheels.
    pub(crate) fn check_step(self, v: &Params, dt: f64, yielding: f64) -> Result<(), String> {
        match self {
            Self::Brush(_) => brush::check_step(v, dt, yielding),
            Self::Transient(axles) => transient::check_step(axles, dt, yielding),
        }
    }

    /// Rejects an internal step of `h` seconds in which the explicit
    /// reference could become unstable.
    pub(crate) fn check_rk4(self, v: &Params, input: &Input, h: f64) -> Result<(), String> {
        match self {
            Self::Brush(_) => brush::check_rk4(v, input, h),
            Self::Transient(axles) => axles.iter().try_for_each(|t| t.check_rk4(v, input, h)),
        }
    }

    /// Whether the model integrates the contact deflections. The W-method then
    /// solves them with the spin and halves steps in which the contact changes.
    pub const fn deflects(self) -> bool {
        match self {
            Self::Brush(_) => false,
            Self::Transient(_) => true,
        }
    }
}
