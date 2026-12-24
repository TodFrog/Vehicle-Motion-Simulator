//! Vehicle classes and reference cars. Each one is a line in a table and the
//! record with everything the catalog knows about it.

use super::choices::choices;
use super::{Driven, Linkage, Power};
use crate::Aero;
use crate::powertrain::Powertrain;
use serde::{Deserialize, Serialize};

choices! {
    /// Vehicle class: masses, dimensions and drive power.
    VehicleKind: Class {
        Sedan = "sedan" => SEDAN,
        Suv = "suv" => SUV,
        Hatchback = "hatchback" => HATCHBACK,
        Sport = "sport" => SPORT,
        Coupe = "coupe" => COUPE,
        Minivan = "minivan" => MINIVAN,
        Pickup = "pickup" => PICKUP,
    }
}
choices! {
    /// Reference car. The identifier has a version, which keeps the dimensions
    /// and the torque curve of saved files unambiguous.
    Variant: Reference {
        Ioniq5 = "ioniq5-kr-lr-rwd-19-v1" => IONIQ5,
    }
}

/// Outer dimensions for drawing. Only the wheelbase, track and wheel radius
/// also enter the physics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub length_m: f64,
    /// Without mirrors.
    pub width_m: f64,
    pub height_m: f64,
    pub wheelbase_m: f64,
    pub track_m: f64,
    /// Front bumper to front axle.
    pub front_overhang_m: f64,
    pub ground_clearance_m: f64,
    pub wheel_radius_m: f64,
    pub wheel_width_m: f64,
}

/// One vehicle class. Masses, power and torque are those of a front-driven
/// gasoline car, whatever the common equipment is.
pub(super) struct Class {
    pub(super) size: Size,
    pub(super) aero: Aero,
    /// Common equipment.
    pub(super) linkage: [Linkage; 2],
    pub(super) power: Power,
    pub(super) driven: Driven,
    pub(super) curb_kg: f64,
    /// Static load share of the front axle.
    pub(super) front: f64,
    pub(super) cg_height_m: f64,
    pub(super) unsprung_kg: f64,
    pub(super) tire_n_per_m: f64,
    /// Undamped ride frequency of the front axle on a rigid tire.
    pub(super) ride_hz: f64,
    /// Steady roll per g of lateral acceleration, tires included.
    pub(super) roll_deg_per_g: f64,
    /// Front share of the roll stiffness.
    pub(super) roll_front: f64,
    pub(super) power_w: f64,
    pub(super) torque_nm: f64,
}

/// A real car. Its data replace those of its class, which still supplies the
/// unsprung mass, the tires, the ride and the roll stiffness.
pub(super) struct Reference {
    /// Name on a command line, without the version.
    short: &'static str,
    /// A design that changes one of these is refused with `mismatch`.
    pub(super) kind: VehicleKind,
    pub(super) power: Power,
    pub(super) driven: Driven,
    pub(super) mismatch: &'static str,
    pub(super) size: Size,
    pub(super) aero: Aero,
    /// Complete car. Neither a battery nor [`super::PAYLOAD_KG`] is added.
    pub(super) curb_kg: f64,
    /// Static load share of the front axle.
    pub(super) front: f64,
    pub(super) cg_height_m: f64,
    pub(super) powertrain: Powertrain,
}

impl VehicleKind {
    /// Synthetic suggestions, independent of Design::params() for replay.
    pub const fn aero(self) -> Aero {
        self.row().aero
    }

    pub const fn size(self) -> Size {
        self.row().size
    }
}

impl Variant {
    /// Name on a command line. [`Self::id`] is the one for files.
    pub const fn short(self) -> &'static str {
        self.row().short
    }
}

const fn drag(cd: f64, front_area_m2: f64) -> Aero {
    Aero {
        cd,
        front_area_m2,
        density_kg_m3: 1.225,
    }
}

const SEDAN: Class = Class {
    size: Size {
        length_m: 4.75,
        width_m: 1.84,
        height_m: 1.45,
        wheelbase_m: 2.80,
        track_m: 1.60,
        front_overhang_m: 0.92,
        ground_clearance_m: 0.14,
        wheel_radius_m: 0.32,
        wheel_width_m: 0.215,
    },
    aero: drag(0.28, 2.20),
    linkage: [Linkage::MacPherson, Linkage::MultiLink],
    power: Power::Gasoline,
    driven: Driven::Front,
    curb_kg: 1480.0,
    front: 0.58,
    cg_height_m: 0.55,
    unsprung_kg: 42.0,
    tire_n_per_m: 215e3,
    ride_hz: 1.25,
    roll_deg_per_g: 5.5,
    roll_front: 0.58,
    power_w: 125e3,
    torque_nm: 2600.0,
};

const SUV: Class = Class {
    size: Size {
        length_m: 4.65,
        width_m: 1.88,
        height_m: 1.68,
        wheelbase_m: 2.75,
        track_m: 1.63,
        front_overhang_m: 0.92,
        ground_clearance_m: 0.19,
        wheel_radius_m: 0.36,
        wheel_width_m: 0.235,
    },
    aero: drag(0.34, 2.65),
    linkage: [Linkage::MacPherson, Linkage::MultiLink],
    power: Power::Gasoline,
    driven: Driven::All,
    curb_kg: 1720.0,
    front: 0.57,
    cg_height_m: 0.66,
    unsprung_kg: 50.0,
    tire_n_per_m: 240e3,
    ride_hz: 1.30,
    roll_deg_per_g: 6.5,
    roll_front: 0.58,
    power_w: 140e3,
    torque_nm: 3500.0,
};

const HATCHBACK: Class = Class {
    size: Size {
        length_m: 4.10,
        width_m: 1.76,
        height_m: 1.48,
        wheelbase_m: 2.60,
        track_m: 1.54,
        front_overhang_m: 0.83,
        ground_clearance_m: 0.14,
        wheel_radius_m: 0.31,
        wheel_width_m: 0.195,
    },
    aero: drag(0.32, 2.15),
    linkage: [Linkage::MacPherson, Linkage::TorsionBeam],
    power: Power::Gasoline,
    driven: Driven::Front,
    curb_kg: 1260.0,
    front: 0.61,
    cg_height_m: 0.54,
    unsprung_kg: 36.0,
    tire_n_per_m: 205e3,
    ride_hz: 1.35,
    roll_deg_per_g: 5.5,
    roll_front: 0.57,
    power_w: 85e3,
    torque_nm: 2000.0,
};

const SPORT: Class = Class {
    size: Size {
        length_m: 4.50,
        width_m: 1.87,
        height_m: 1.32,
        wheelbase_m: 2.68,
        track_m: 1.60,
        front_overhang_m: 0.90,
        ground_clearance_m: 0.12,
        wheel_radius_m: 0.335,
        wheel_width_m: 0.255,
    },
    aero: drag(0.30, 2.00),
    linkage: [Linkage::DoubleWishbone, Linkage::MultiLink],
    power: Power::Gasoline,
    driven: Driven::Rear,
    curb_kg: 1520.0,
    front: 0.55,
    cg_height_m: 0.48,
    unsprung_kg: 43.0,
    tire_n_per_m: 240e3,
    ride_hz: 1.60,
    roll_deg_per_g: 3.8,
    roll_front: 0.57,
    power_w: 220e3,
    torque_nm: 3900.0,
};

/// Two doors, two small rear seats, engine in front and driven rear wheels:
/// longer and heavier than [`SPORT`], softer and with less power.
const COUPE: Class = Class {
    size: Size {
        length_m: 4.82,
        width_m: 1.90,
        height_m: 1.35,
        wheelbase_m: 2.86,
        track_m: 1.62,
        front_overhang_m: 0.86,
        ground_clearance_m: 0.13,
        wheel_radius_m: 0.345,
        wheel_width_m: 0.245,
    },
    aero: drag(0.27, 2.10),
    linkage: [Linkage::MacPherson, Linkage::MultiLink],
    power: Power::Gasoline,
    driven: Driven::Rear,
    curb_kg: 1640.0,
    front: 0.56,
    cg_height_m: 0.51,
    unsprung_kg: 45.0,
    tire_n_per_m: 235e3,
    ride_hz: 1.48,
    roll_deg_per_g: 4.6,
    roll_front: 0.57,
    power_w: 180e3,
    torque_nm: 3500.0,
};

const MINIVAN: Class = Class {
    size: Size {
        length_m: 5.15,
        width_m: 1.98,
        height_m: 1.76,
        wheelbase_m: 3.05,
        track_m: 1.70,
        front_overhang_m: 0.98,
        ground_clearance_m: 0.16,
        wheel_radius_m: 0.35,
        wheel_width_m: 0.235,
    },
    aero: drag(0.35, 2.95),
    linkage: [Linkage::MacPherson, Linkage::MultiLink],
    power: Power::Hybrid,
    driven: Driven::Front,
    curb_kg: 2020.0,
    front: 0.57,
    cg_height_m: 0.69,
    unsprung_kg: 48.0,
    tire_n_per_m: 250e3,
    ride_hz: 1.25,
    roll_deg_per_g: 6.5,
    roll_front: 0.58,
    power_w: 170e3,
    torque_nm: 4000.0,
};

const PICKUP: Class = Class {
    size: Size {
        length_m: 5.60,
        width_m: 1.95,
        height_m: 1.85,
        wheelbase_m: 3.45,
        track_m: 1.70,
        front_overhang_m: 0.95,
        ground_clearance_m: 0.23,
        wheel_radius_m: 0.39,
        wheel_width_m: 0.265,
    },
    aero: drag(0.40, 3.00),
    linkage: [Linkage::DoubleWishbone, Linkage::LeafAxle],
    power: Power::Diesel,
    driven: Driven::Rear,
    curb_kg: 2120.0,
    front: 0.60,
    cg_height_m: 0.72,
    unsprung_kg: 58.0,
    tire_n_per_m: 265e3,
    ride_hz: 1.35,
    roll_deg_per_g: 7.0,
    roll_front: 0.60,
    power_w: 160e3,
    torque_nm: 4800.0,
};

/// 235/55 R19.
const IONIQ5_RADIUS_M: f64 = 0.235 * 0.55 + 19. * 0.0254 / 2.;

/// `docs/ioniq5.md` separates the published values from the estimates.
const IONIQ5: Reference = Reference {
    short: "ioniq5",
    kind: VehicleKind::Suv,
    power: Power::Electric,
    driven: Driven::Rear,
    mismatch: "IONIQ 5 reference needs the electric rear-driven SUV design",
    size: Size {
        length_m: 4.655,
        width_m: 1.890,
        height_m: 1.605,
        wheelbase_m: 3.0,
        track_m: (1.638 + 1.647) / 2.,
        front_overhang_m: 0.865,
        ground_clearance_m: 0.16,
        wheel_radius_m: IONIQ5_RADIUS_M,
        wheel_width_m: 0.235,
    },
    aero: drag(0.288, 1.890 * 1.605 * 0.84),
    // Published mass. The location of the centre of gravity is an estimate.
    curb_kg: 2015.0,
    front: 0.49,
    cg_height_m: 0.54,
    // Manufacturer motor ratings. Reduction, efficiency and the speed limiter
    // are explicit VMS assumptions.
    powertrain: Powertrain {
        torque_nm: [0., 350.0 * 10.5 * 0.95],
        power_w: [0., 168000.0 * 0.95],
        total_power_w: 168000.0 * 0.95,
        fade_start_rad_s: 48.0 / IONIQ5_RADIUS_M,
        fade_end_rad_s: 51.0 / IONIQ5_RADIUS_M,
        front_share: 0.,
    },
};
