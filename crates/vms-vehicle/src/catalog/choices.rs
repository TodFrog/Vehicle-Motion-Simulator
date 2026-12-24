//! The choices besides the vehicle: suspension, ride, power and driven axles.
//! Each choice is a table with one row per option.

use serde::{Deserialize, Serialize};

/// An enum with one line per variant: its name, its identifier in JSON and
/// the row of data that `row()` returns.
macro_rules! choices {
    ($(#[$meta:meta])* $name:ident: $row:ty {
        $($variant:ident = $id:literal => $data:expr),+ $(,)?
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $id)] $variant),+ }

        impl $name {
            pub const ALL: [Self; [$($id),+].len()] = [$(Self::$variant),+];

            /// Stable identifier, the same as in JSON.
            pub const fn id(self) -> &'static str {
                match self { $(Self::$variant => $id),+ }
            }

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
}
pub(super) use choices;

choices! {
    /// Suspension layout of one axle.
    Linkage: Layout {
        MacPherson = "mac_pherson" => Layout {
            spring_ratio: 0.95, damper_ratio: 0.95, steerable: true,
            unsprung_kg: 0.0, travel_m: [0.075, 0.085], twist: 0.0,
        },
        DoubleWishbone = "double_wishbone" => Layout {
            spring_ratio: 0.65, damper_ratio: 0.70, steerable: true,
            unsprung_kg: 1.0, travel_m: [0.080, 0.090], twist: 0.0,
        },
        MultiLink = "multi_link" => Layout {
            spring_ratio: 0.75, damper_ratio: 0.85, steerable: true,
            unsprung_kg: 2.0, travel_m: [0.080, 0.095], twist: 0.0,
        },
        TorsionBeam = "torsion_beam" => Layout {
            spring_ratio: 0.90, damper_ratio: 1.0, steerable: false,
            unsprung_kg: 4.0, travel_m: [0.070, 0.080], twist: 0.15,
        },
        LeafAxle = "leaf_axle" => Layout {
            spring_ratio: 1.0, damper_ratio: 0.90, steerable: false,
            unsprung_kg: 14.0, travel_m: [0.090, 0.100], twist: 0.0,
        },
    }
}
choices! {
    /// Ride frequency, damping ratio and roll stiffness.
    Ride: Tuning {
        Soft = "soft" => Tuning { frequency: 0.88, lean: 1.15, damping_ratio: 0.26 },
        Balanced = "balanced" => Tuning { frequency: 1.0, lean: 1.0, damping_ratio: 0.32 },
        Firm = "firm" => Tuning { frequency: 1.18, lean: 0.85, damping_ratio: 0.40 },
    }
}
choices! {
    /// Energy source: torque envelope, mass and its distribution.
    Power: Source {
        Gasoline = "gasoline" => Source {
            name: "가솔린",
            mass: 1.0, front: 0.0, cg_height_m: 0.0,
            torque: [1.0, 0.0], power: [0.90, 0.0], total_power: 0.90, fade_mps: [58.0, 64.0],
        },
        Diesel = "diesel" => Source {
            name: "디젤",
            mass: 1.04, front: 0.01, cg_height_m: 0.0,
            torque: [1.20, 0.0], power: [0.82, 0.0], total_power: 0.82, fade_mps: [53.0, 58.0],
        },
        Electric = "electric" => Source {
            name: "전기",
            mass: 1.18, front: -0.06, cg_height_m: -0.06,
            torque: [0.0, 1.25], power: [0.0, 1.15], total_power: 1.15, fade_mps: [44.0, 50.0],
        },
        Hybrid = "hybrid" => Source {
            name: "하이브리드",
            mass: 1.06, front: -0.01, cg_height_m: -0.01,
            torque: [0.75, 0.55], power: [0.65, 0.45], total_power: 1.0, fade_mps: [50.0, 56.0],
        },
    }
}
choices! {
    /// Driven axles.
    Driven: Axles {
        Front = "front" => Axles { name: "전륜구동", front_share: 1.0, added_kg: 0.0, front: 0.0 },
        Rear = "rear" => Axles { name: "후륜구동", front_share: 0.0, added_kg: 20.0, front: -0.03 },
        All = "all" => Axles { name: "사륜구동", front_share: 0.4, added_kg: 65.0, front: -0.02 },
    }
}

pub(super) struct Layout {
    spring_ratio: f64,
    damper_ratio: f64,
    steerable: bool,
    /// Unsprung mass per wheel relative to a strut.
    pub(super) unsprung_kg: f64,
    /// Wheel travel to the bump and rebound stops.
    pub(super) travel_m: [f64; 2],
    /// Least anti-roll rate relative to the spring: a twist beam cannot be
    /// removed the way a separate bar can.
    pub(super) twist: f64,
}

pub(super) struct Tuning {
    /// Multipliers on the ride frequency and the roll angle.
    pub(super) frequency: f64,
    pub(super) lean: f64,
    pub(super) damping_ratio: f64,
}

pub(super) struct Source {
    name: &'static str,
    /// Multiplier on the curb mass.
    pub(super) mass: f64,
    /// Shifts of the front load share and of the centre of gravity.
    pub(super) front: f64,
    pub(super) cg_height_m: f64,
    /// Multipliers on the torque and power of the class: engine, then motor.
    pub(super) torque: [f64; 2],
    pub(super) power: [f64; 2],
    pub(super) total_power: f64,
    /// Car speeds between which the torque fades.
    pub(super) fade_mps: [f64; 2],
}

pub(super) struct Axles {
    name: &'static str,
    /// Front share of the drive torque.
    pub(super) front_share: f64,
    pub(super) added_kg: f64,
    /// Shift of the front load share.
    pub(super) front: f64,
}

impl Power {
    /// Name for people, in the application and the CLI.
    pub const fn name(self) -> &'static str {
        self.row().name
    }
}

impl Driven {
    /// Name for people, in the application and the CLI.
    pub const fn name(self) -> &'static str {
        self.row().name
    }
}

impl Linkage {
    /// Spring travel per wheel travel. Informative: the catalog chooses wheel
    /// rates, and the model never applies this ratio again.
    pub const fn spring_ratio(self) -> f64 {
        self.row().spring_ratio
    }

    /// Damper travel per wheel travel.
    pub const fn damper_ratio(self) -> f64 {
        self.row().damper_ratio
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
        self.row().steerable
    }
}
