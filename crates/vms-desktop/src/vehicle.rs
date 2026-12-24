//! Names and drawn shapes of all vehicles, one file for each: the body of the 3D view and the side
//! view of the cards. The shapes are original designs, not scans or tracings of any production vehicle,
//! and they do not feed the vehicle model.
//!
//! A new vehicle is an entry in `catalog/vehicles.rs` of `vms-vehicle`, a file here and its line in
//! [`Vehicle::of`] or [`Vehicle::reference`]. Nothing compiles before they are complete, and the
//! pickers and `--vehicle` list it. By hand: the garage recommends one car, see `garage.rs`.
mod body;
mod coupe;
mod hatchback;
mod ioniq5;
mod look;
mod minivan;
mod pickup;
mod sedan;
mod side_view;
mod sport;
mod suv;

pub use body::Body;
use eframe::egui::{Color32, Painter, Rect};
pub use look::{Bed, Look};
use side_view::SideView;
use vms_vehicle::{
    Params, VehicleKind,
    catalog::{Size, Variant},
};

/// Names and drawings of one vehicle.
pub struct Vehicle {
    pub name: &'static str,
    /// What is special about it: a few words on the card of a class, a sentence for a reference car.
    pub note: &'static str,
    /// Listed dimensions, for which the shapes were drawn.
    pub size: Size,
    /// Default paint.
    pub color: Color32,
    pub body: Body,
    side: SideView,
}

impl Vehicle {
    pub fn of(kind: VehicleKind) -> &'static Self {
        match kind {
            VehicleKind::Sedan => &sedan::SEDAN,
            VehicleKind::Suv => &suv::SUV,
            VehicleKind::Hatchback => &hatchback::HATCHBACK,
            VehicleKind::Sport => &sport::SPORT,
            VehicleKind::Coupe => &coupe::COUPE,
            VehicleKind::Minivan => &minivan::MINIVAN,
            VehicleKind::Pickup => &pickup::PICKUP,
        }
    }

    pub fn reference(variant: Variant) -> &'static Self {
        match variant {
            Variant::Ioniq5 => &ioniq5::IONIQ5,
        }
    }

    /// Reference cars have their own shape, every other vehicle has that of its class.
    pub fn for_params(params: &Params) -> &'static Self {
        match params.design.and_then(|d| d.variant) {
            Some(variant) => Self::reference(variant),
            None => Self::of(params.vehicle_kind()),
        }
    }

    /// Side view facing right in the default colour, centred on the ground line of `rect`. Only shapes
    /// are added: the caller owns the card, the name and the interaction.
    pub fn paint(&self, p: &Painter, rect: Rect) {
        side_view::paint(p, rect, self);
    }

    #[cfg(test)]
    pub fn all() -> impl Iterator<Item = (&'static str, &'static Self)> {
        let kinds = VehicleKind::ALL.map(|k| (k.id(), Self::of(k)));
        let references = Variant::ALL.map(|v| ("reference", Self::reference(v)));
        kinds.into_iter().chain(references)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two classes with one name could not be told apart in the garage or in traffic.
    #[test]
    fn every_vehicle_has_a_name_of_its_own() {
        let mut names: Vec<_> = Vehicle::all().map(|(_, v)| v.name).collect();
        assert!(names.contains(&"스포츠카") && names.contains(&"스포츠 쿠페"));
        let count = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
