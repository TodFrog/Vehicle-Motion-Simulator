//! Beginner choices resolved to ordinary [`Params`]. Generic classes are
//! synthetic. Reference variants document their sources and assumptions separately.
//!
//! [`Design::params`] is deterministic, so a user interface needs to keep only
//! the choice and the possibly edited parameters. [`rebase`] moves the edits
//! to another choice.

mod choices;
mod design;
mod edits;
mod vehicles;

use crate::{Aero, Params};

pub use choices::{Driven, Linkage, Power, Ride};
pub use design::Design;
pub use edits::{edited_fields, rebase};
pub use vehicles::{Size, Variant, VehicleKind};

/// Changes whenever a vehicle is added, and whenever [`Design::params`] or
/// [`Design::powertrain`] would give different numbers for the same choice.
/// A test of vms-runner notices both.
pub const VERSION: &str = "vms-catalog@2";

/// Occupants and luggage included in the sprung mass, kg.
pub const PAYLOAD_KG: f64 = 150.0;

impl Params {
    pub fn vehicle_size(&self) -> Size {
        self.design
            .map_or_else(|| self.vehicle_kind().size(), |d| d.size())
    }

    pub fn suggested_aero(&self) -> Aero {
        self.design
            .map_or_else(|| self.vehicle_kind().aero(), |d| d.aero())
    }

    /// Class for drawing; parameters without a design are the original sedan.
    pub fn vehicle_kind(&self) -> VehicleKind {
        self.design.map_or(VehicleKind::Sedan, |d| d.kind)
    }
}
