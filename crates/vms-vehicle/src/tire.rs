//! Tire models. Each one is a file under `tire/` and a variant of `Model`,
//! whose `match` arms list everything the solver asks of a model.

mod brush;
mod transient;

use crate::Params;

pub use transient::{Contact, LOAD_FLOOR, ROLLING_SPIN, Response, SMALL_SLIP, Tire};

/// The model a car uses, with its coefficients.
#[derive(Clone, Copy)]
pub(crate) enum Model<'a> {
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
    pub(crate) fn tire_model(&self) -> Model<'_> {
        match &self.tire {
            None => Model::Brush(self),
            Some(axles) => Model::Transient(axles),
        }
    }
}

impl Model<'_> {
    #[inline]
    pub fn react(self, wheel: &Wheel) -> Reaction {
        match self {
            Self::Brush(params) => brush::react(params, wheel),
            Self::Transient(axles) => axles[wheel.index / 2].react(&wheel.contact),
        }
    }

    /// Whether the model integrates the contact deflections. The W-method then
    /// solves them with the spin and halves steps in which the contact changes.
    pub fn deflects(self) -> bool {
        match self {
            Self::Brush(_) => false,
            Self::Transient(_) => true,
        }
    }
}
