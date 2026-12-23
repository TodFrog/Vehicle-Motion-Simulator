//! Drawn shapes of all vehicles: the body of the 3D view and the side view of the cards. They are
//! original designs, not scans or tracings of any production vehicle, and they do not feed the vehicle
//! model.
mod body;
mod look;
mod side_view;

pub use body::Body;
use eframe::egui::{Color32, Painter, Pos2, Rect};
pub use look::Look;
use side_view::SideView;
use std::sync::OnceLock;
use vms_vehicle::{
    Params, VehicleKind,
    catalog::{Design, Size, Variant},
};

/// Everything that is drawn for one vehicle.
pub struct Vehicle {
    /// Listed dimensions, for which the shapes were drawn.
    pub size: Size,
    /// Default paint.
    pub color: Color32,
    pub body: Body,
    side: SideView,
    /// Outline of the side view, smoothed when it is first painted.
    outline: OnceLock<Vec<Pos2>>,
}

impl Vehicle {
    pub fn of(kind: VehicleKind) -> &'static Self {
        match kind {
            VehicleKind::Sedan => &SEDAN,
            VehicleKind::Suv => &SUV,
            VehicleKind::Hatchback => &HATCHBACK,
            VehicleKind::Sport => &SPORT,
            VehicleKind::Minivan => &MINIVAN,
            VehicleKind::Pickup => &PICKUP,
        }
    }

    pub fn reference(variant: Variant) -> &'static Self {
        match variant {
            Variant::Ioniq5 => &IONIQ5,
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
        side_view::paint(p, rect, self, true);
    }

    #[cfg(test)]
    pub fn all() -> impl Iterator<Item = (&'static str, &'static Self)> {
        let kinds = VehicleKind::ALL.map(|k| (k.id(), Self::of(k)));
        let references = Variant::ALL.map(|v| ("reference", Self::reference(v)));
        kinds.into_iter().chain(references)
    }
}

static SEDAN: Vehicle = Vehicle {
    size: VehicleKind::Sedan.size(),
    color: Color32::from_rgb(174, 182, 193),
    body: body::SEDAN,
    side: side_view::SEDAN,
    outline: OnceLock::new(),
};

static SUV: Vehicle = Vehicle {
    size: VehicleKind::Suv.size(),
    color: Color32::from_rgb(74, 130, 116),
    body: body::SUV,
    side: side_view::SUV,
    outline: OnceLock::new(),
};

static HATCHBACK: Vehicle = Vehicle {
    size: VehicleKind::Hatchback.size(),
    color: Color32::from_rgb(70, 132, 214),
    body: body::HATCHBACK,
    side: side_view::HATCHBACK,
    outline: OnceLock::new(),
};

static SPORT: Vehicle = Vehicle {
    size: VehicleKind::Sport.size(),
    color: Color32::from_rgb(208, 48, 58),
    body: body::SPORT,
    side: side_view::SPORT,
    outline: OnceLock::new(),
};

static MINIVAN: Vehicle = Vehicle {
    size: VehicleKind::Minivan.size(),
    color: Color32::from_rgb(222, 219, 208),
    body: body::MINIVAN,
    side: side_view::MINIVAN,
    outline: OnceLock::new(),
};

static PICKUP: Vehicle = Vehicle {
    size: VehicleKind::Pickup.size(),
    color: Color32::from_rgb(112, 124, 160),
    body: body::PICKUP,
    side: side_view::PICKUP,
    outline: OnceLock::new(),
};

/// In the colour of its class.
static IONIQ5: Vehicle = Vehicle {
    size: Design::ioniq5().size(),
    color: Color32::from_rgb(74, 130, 116),
    body: body::REFERENCE,
    side: side_view::REFERENCE,
    outline: OnceLock::new(),
};
