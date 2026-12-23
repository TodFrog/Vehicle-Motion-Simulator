//! Vehicle classes and reference cars.

use super::choices::choices;
use crate::Aero;
use serde::{Deserialize, Serialize};

choices! {
    /// Vehicle class: masses, dimensions and drive power.
    VehicleKind {
        Sedan = "sedan",
        Suv = "suv",
        Hatchback = "hatchback",
        Sport = "sport",
        Minivan = "minivan",
        Pickup = "pickup",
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

/// Class constants for a front-driven gasoline car.
pub(super) struct Class {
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

impl VehicleKind {
    /// Synthetic suggestions, independent of Design::params() for replay.
    pub const fn aero(self) -> Aero {
        let [cd, front_area_m2] = match self {
            Self::Sedan => [0.28, 2.20],
            Self::Suv => [0.34, 2.65],
            Self::Hatchback => [0.32, 2.15],
            Self::Sport => [0.30, 2.00],
            Self::Minivan => [0.35, 2.95],
            Self::Pickup => [0.40, 3.00],
        };
        Aero {
            cd,
            front_area_m2,
            density_kg_m3: 1.225,
        }
    }

    pub const fn size(self) -> Size {
        let [
            length_m,
            width_m,
            height_m,
            wheelbase_m,
            track_m,
            front_overhang_m,
            ground_clearance_m,
            wheel_radius_m,
            wheel_width_m,
        ] = match self {
            Self::Sedan => [4.75, 1.84, 1.45, 2.80, 1.60, 0.92, 0.14, 0.32, 0.215],
            Self::Suv => [4.65, 1.88, 1.68, 2.75, 1.63, 0.92, 0.19, 0.36, 0.235],
            Self::Hatchback => [4.10, 1.76, 1.48, 2.60, 1.54, 0.83, 0.14, 0.31, 0.195],
            Self::Sport => [4.50, 1.87, 1.32, 2.68, 1.60, 0.90, 0.12, 0.335, 0.255],
            Self::Minivan => [5.15, 1.98, 1.76, 3.05, 1.70, 0.98, 0.16, 0.35, 0.235],
            Self::Pickup => [5.60, 1.95, 1.85, 3.45, 1.70, 0.95, 0.23, 0.39, 0.265],
        };
        Size {
            length_m,
            width_m,
            height_m,
            wheelbase_m,
            track_m,
            front_overhang_m,
            ground_clearance_m,
            wheel_radius_m,
            wheel_width_m,
        }
    }

    pub(super) const fn class(self) -> Class {
        let [
            curb_kg,
            front,
            cg_height_m,
            unsprung_kg,
            tire_n_per_m,
            ride_hz,
            roll_deg_per_g,
            roll_front,
            power_w,
            torque_nm,
        ] = match self {
            Self::Sedan => [1480., 0.58, 0.55, 42., 215e3, 1.25, 5.5, 0.58, 125e3, 2600.],
            Self::Suv => [1720., 0.57, 0.66, 50., 240e3, 1.30, 6.5, 0.58, 140e3, 3500.],
            Self::Hatchback => [1260., 0.61, 0.54, 36., 205e3, 1.35, 5.5, 0.57, 85e3, 2000.],
            Self::Sport => [1520., 0.55, 0.48, 43., 240e3, 1.60, 3.8, 0.57, 220e3, 3900.],
            Self::Minivan => [2020., 0.57, 0.69, 48., 250e3, 1.25, 6.5, 0.58, 170e3, 4000.],
            Self::Pickup => [2120., 0.60, 0.72, 58., 265e3, 1.35, 7.0, 0.60, 160e3, 4800.],
        };
        Class {
            curb_kg,
            front,
            cg_height_m,
            unsprung_kg,
            tire_n_per_m,
            ride_hz,
            roll_deg_per_g,
            roll_front,
            power_w,
            torque_nm,
        }
    }
}

/// Versioned to keep the dimensions and torque curve of saved files unambiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Variant {
    #[serde(rename = "ioniq5-kr-lr-rwd-19-v1")]
    Ioniq5,
}
