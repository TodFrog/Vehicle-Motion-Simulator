//! The choices besides the vehicle: suspension, ride, power and driven axles.

use serde::{Deserialize, Serialize};

/// An enum with one line per variant: its name, its identifier in JSON and,
/// after `=>`, the row of data that `row()` returns.
macro_rules! choices {
    ($(#[$meta:meta])* $name:ident: $row:ty {
        $($variant:ident = $id:literal => $data:expr),+ $(,)?
    }) => {
        choices! { $(#[$meta])* $name { $($variant = $id),+ } }

        impl $name {
            pub(super) const fn row(self) -> &'static $row {
                match self {
                    $(Self::$variant => {
                        const ROW: $row = $data;
                        &ROW
                    })+
                }
            }
        }
    };
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $id:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $id)] $variant),+ }

        impl $name {
            pub const ALL: [Self; [$($id),+].len()] = [$(Self::$variant),+];

            /// Stable identifier, the same as in JSON.
            pub const fn id(self) -> &'static str {
                match self { $(Self::$variant => $id),+ }
            }
        }
    };
}
pub(super) use choices;

choices! {
    /// Suspension layout of one axle.
    Linkage {
        MacPherson = "mac_pherson",
        DoubleWishbone = "double_wishbone",
        MultiLink = "multi_link",
        TorsionBeam = "torsion_beam",
        LeafAxle = "leaf_axle",
    }
}
choices! {
    /// Ride frequency, damping ratio and roll stiffness.
    Ride { Soft = "soft", Balanced = "balanced", Firm = "firm" }
}
choices! {
    /// Energy source: torque envelope, mass and its distribution.
    Power { Gasoline = "gasoline", Diesel = "diesel", Electric = "electric", Hybrid = "hybrid" }
}
choices! {
    /// Driven axles.
    Driven { Front = "front", Rear = "rear", All = "all" }
}

impl Linkage {
    /// Spring travel per wheel travel. Informative: the catalog chooses wheel
    /// rates, and the model never applies this ratio again.
    pub const fn spring_ratio(self) -> f64 {
        match self {
            Self::MacPherson => 0.95,
            Self::DoubleWishbone => 0.65,
            Self::MultiLink => 0.75,
            Self::TorsionBeam => 0.90,
            Self::LeafAxle => 1.0,
        }
    }

    /// Damper travel per wheel travel.
    pub const fn damper_ratio(self) -> f64 {
        match self {
            Self::MacPherson => 0.95,
            Self::DoubleWishbone => 0.70,
            Self::MultiLink => 0.85,
            Self::TorsionBeam => 1.0,
            Self::LeafAxle => 0.90,
        }
    }

    /// Wheel rate of a spring of this rate at its own seat.
    pub fn wheel_rate_n_per_m(self, spring_n_per_m: f64) -> f64 {
        spring_n_per_m * self.spring_ratio().powi(2)
    }

    /// Rate at the seat of the spring that gives this wheel rate.
    pub fn spring_rate_n_per_m(self, wheel_n_per_m: f64) -> f64 {
        wheel_n_per_m / self.spring_ratio().powi(2)
    }

    /// Whether the front axle can use this layout.
    pub const fn steerable(self) -> bool {
        !matches!(self, Self::TorsionBeam | Self::LeafAxle)
    }

    /// Unsprung mass per wheel relative to a strut.
    pub(super) const fn unsprung_kg(self) -> f64 {
        match self {
            Self::MacPherson => 0.0,
            Self::DoubleWishbone => 1.0,
            Self::MultiLink => 2.0,
            Self::TorsionBeam => 4.0,
            Self::LeafAxle => 14.0,
        }
    }

    /// Wheel travel to the bump and rebound stops.
    pub(super) const fn travel_m(self) -> [f64; 2] {
        match self {
            Self::MacPherson => [0.075, 0.085],
            Self::DoubleWishbone => [0.080, 0.090],
            Self::MultiLink => [0.080, 0.095],
            Self::TorsionBeam => [0.070, 0.080],
            Self::LeafAxle => [0.090, 0.100],
        }
    }

    /// Least anti-roll rate relative to the spring: a twist beam cannot be
    /// removed the way a separate bar can.
    pub(super) const fn twist(self) -> f64 {
        if matches!(self, Self::TorsionBeam) {
            0.15
        } else {
            0.0
        }
    }
}

impl Ride {
    /// Multipliers on ride frequency and roll angle, and the damping ratio.
    pub(super) const fn tuning(self) -> [f64; 3] {
        match self {
            Self::Soft => [0.88, 1.15, 0.26],
            Self::Balanced => [1.0, 1.0, 0.32],
            Self::Firm => [1.18, 0.85, 0.40],
        }
    }
}

impl Power {
    /// Multiplier on curb mass, shift of the front load share and of the
    /// height of the centre of gravity.
    pub(super) const fn mass(self) -> [f64; 3] {
        match self {
            Self::Gasoline => [1.0, 0.0, 0.0],
            Self::Diesel => [1.04, 0.01, 0.0],
            Self::Electric => [1.18, -0.06, -0.06],
            Self::Hybrid => [1.06, -0.01, -0.01],
        }
    }
}

impl Driven {
    pub(super) const fn front_share(self) -> f64 {
        match self {
            Self::Front => 1.0,
            Self::Rear => 0.0,
            Self::All => 0.4,
        }
    }

    /// Added mass and shift of the front load share.
    pub(super) const fn mass(self) -> [f64; 2] {
        match self {
            Self::Front => [0.0, 0.0],
            Self::Rear => [20.0, -0.03],
            Self::All => [65.0, -0.02],
        }
    }
}
