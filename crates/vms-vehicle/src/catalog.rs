//! Beginner choices resolved to ordinary [`Params`]. Generic classes are
//! synthetic. Reference variants document their sources and assumptions separately.
//!
//! [`Design::params`] is deterministic, so a user interface needs to keep only
//! the choice and the possibly edited parameters. [`rebase`] moves the edits
//! to another choice.

use crate::powertrain::Powertrain;
use crate::{Aero, GRAVITY, Params, Suspension, Tire};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Changes whenever [`Design::params`] or [`Design::powertrain`] would give
/// different numbers for the same choice.
pub const VERSION: &str = "vms-catalog@1";

/// Occupants and luggage included in the sprung mass, kg.
pub const PAYLOAD_KG: f64 = 150.0;

macro_rules! choices {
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
struct Class {
    curb_kg: f64,
    /// Static load share of the front axle.
    front: f64,
    cg_height_m: f64,
    unsprung_kg: f64,
    tire_n_per_m: f64,
    /// Undamped ride frequency of the front axle on a rigid tire.
    ride_hz: f64,
    /// Steady roll per g of lateral acceleration, tires included.
    roll_deg_per_g: f64,
    /// Front share of the roll stiffness.
    roll_front: f64,
    power_w: f64,
    torque_nm: f64,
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

    const fn class(self) -> Class {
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
    const fn unsprung_kg(self) -> f64 {
        match self {
            Self::MacPherson => 0.0,
            Self::DoubleWishbone => 1.0,
            Self::MultiLink => 2.0,
            Self::TorsionBeam => 4.0,
            Self::LeafAxle => 14.0,
        }
    }

    /// Wheel travel to the bump and rebound stops.
    const fn travel_m(self) -> [f64; 2] {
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
    const fn twist(self) -> f64 {
        if matches!(self, Self::TorsionBeam) {
            0.15
        } else {
            0.0
        }
    }
}

/// Damper piston speed at which the valves open, m/s.
const VALVE_MPS: f64 = 0.12;

impl Ride {
    /// Multipliers on ride frequency and roll angle, and the damping ratio.
    const fn tuning(self) -> [f64; 3] {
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
    const fn mass(self) -> [f64; 3] {
        match self {
            Self::Gasoline => [1.0, 0.0, 0.0],
            Self::Diesel => [1.04, 0.01, 0.0],
            Self::Electric => [1.18, -0.06, -0.06],
            Self::Hybrid => [1.06, -0.01, -0.01],
        }
    }
}

impl Driven {
    const fn front_share(self) -> f64 {
        match self {
            Self::Front => 1.0,
            Self::Rear => 0.0,
            Self::All => 0.4,
        }
    }

    /// Added mass and shift of the front load share.
    const fn mass(self) -> [f64; 2] {
        match self {
            Self::Front => [0.0, 0.0],
            Self::Rear => [20.0, -0.03],
            Self::All => [65.0, -0.02],
        }
    }
}

/// Versioned to keep the dimensions and torque curve of saved files unambiguous.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Variant {
    #[serde(rename = "ioniq5-kr-lr-rwd-19-v1")]
    Ioniq5,
}

fn variant<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<Variant>, D::Error> {
    Variant::deserialize(de).map(Some)
}

/// The complete beginner choice. Saved beside the parameters it produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Design {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "variant"
    )]
    pub variant: Option<Variant>,
    pub kind: VehicleKind,
    /// Front and rear.
    pub linkage: [Linkage; 2],
    pub ride: Ride,
    pub power: Power,
    pub driven: Driven,
}

/// Three significant digits: readable, and honest about the precision. Exact
/// powers of ten make the result the double nearest to the decimal, without
/// allocation. For zero and for catalog values of 1e-3 to 1e9.
const fn round(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let mut unit = 1.0;
    if x >= 100.0 {
        while x / unit >= 999.5 {
            unit *= 10.0;
        }
        (x / unit).round() * unit
    } else {
        while x * unit < 99.95 {
            unit *= 10.0;
        }
        (x * unit).round() / unit
    }
}

impl Design {
    /// Common equipment of the class.
    pub const fn standard(kind: VehicleKind) -> Self {
        use Linkage::*;
        let (linkage, power, driven) = match kind {
            VehicleKind::Sedan => ([MacPherson, MultiLink], Power::Gasoline, Driven::Front),
            VehicleKind::Suv => ([MacPherson, MultiLink], Power::Gasoline, Driven::All),
            VehicleKind::Hatchback => ([MacPherson, TorsionBeam], Power::Gasoline, Driven::Front),
            VehicleKind::Sport => ([DoubleWishbone, MultiLink], Power::Gasoline, Driven::Rear),
            VehicleKind::Minivan => ([MacPherson, MultiLink], Power::Hybrid, Driven::Front),
            VehicleKind::Pickup => ([DoubleWishbone, LeafAxle], Power::Diesel, Driven::Rear),
        };
        Self {
            variant: None,
            kind,
            linkage,
            ride: Ride::Balanced,
            power,
            driven,
        }
    }

    pub const fn ioniq5() -> Self {
        Self {
            variant: Some(Variant::Ioniq5),
            power: Power::Electric,
            driven: Driven::Rear,
            ..Self::standard(VehicleKind::Suv)
        }
    }

    pub const fn size(&self) -> Size {
        match self.variant {
            None => self.kind.size(),
            Some(Variant::Ioniq5) => Size {
                length_m: 4.655,
                width_m: 1.890,
                height_m: 1.605,
                wheelbase_m: 3.0,
                track_m: (1.638 + 1.647) / 2.,
                front_overhang_m: 0.865,
                wheel_radius_m: 0.235 * 0.55 + 19. * 0.0254 / 2.,
                wheel_width_m: 0.235,
                ground_clearance_m: 0.16,
            },
        }
    }

    pub const fn aero(&self) -> Aero {
        match self.variant {
            None => self.kind.aero(),
            Some(Variant::Ioniq5) => Aero {
                cd: 0.288,
                front_area_m2: 1.890 * 1.605 * 0.84,
                density_kg_m3: 1.225,
            },
        }
    }

    /// Rejects layouts that cannot be built.
    pub fn check(&self) -> Result<(), String> {
        if self.variant.is_some()
            && (self.kind != VehicleKind::Suv
                || self.power != Power::Electric
                || self.driven != Driven::Rear)
        {
            return Err("IONIQ 5 reference needs the electric rear-driven SUV design".into());
        }
        if self.linkage[0].steerable() {
            Ok(())
        } else {
            Err(format!(
                "linkage[0]: {} is a rear suspension only",
                self.linkage[0].id()
            ))
        }
    }

    /// Model parameters of this choice, with `design` set to it. The transient
    /// tire is always on: the brush tire has no load sensitivity, which would
    /// hide the effect of roll stiffness on balance.
    pub fn params(&self) -> Params {
        let size = self.size();
        let class = self.kind.class();
        let [mass_factor, power_shift, cg_shift] = self.power.mass();
        let [driven_kg, driven_shift] = self.driven.mass();
        let [frequency, lean, damping_ratio] = self.ride.tuning();

        // The model has one unsprung mass, so both axles share the mean.
        let unsprung = class.unsprung_kg
            + 0.5 * (self.linkage[0].unsprung_kg() + self.linkage[1].unsprung_kg());
        let (sprung, front, height) = match self.variant {
            None => (
                round(class.curb_kg * mass_factor + driven_kg + PAYLOAD_KG - 4.0 * unsprung),
                class.front + power_shift + driven_shift,
                class.cg_height_m + cg_shift,
            ),
            // Published curb mass. CG location and inertia are estimates. Do not
            // add a second battery allowance or the generic 150 kg payload.
            Some(Variant::Ioniq5) => (2015.0 - 4.0 * unsprung, 0.49, 0.54),
        };
        let (length, track, radius) = (size.wheelbase_m, size.track_m, size.wheel_radius_m);
        let share = [front, 1.0 - front];

        // Steady roll balance of the model about the ground, tires in series:
        // K phi = moment (ay/g + phi).
        let moment = GRAVITY * (sprung * height + 4.0 * unsprung * radius);
        let roll = moment * (1.0 / (class.roll_deg_per_g * lean).to_radians() + 1.0);
        let roll_share = [class.roll_front, 1.0 - class.roll_front];

        let suspension: [Suspension; 2] = std::array::from_fn(|i| {
            let link = self.linkage[i];
            let corner = 0.5 * sprung * share[i];
            // A slightly quicker rear axle lets pitch settle after a bump.
            let hz = class.ride_hz * frequency * [1.0, 1.12][i];
            let spring = corner * (2.0 * PI * hz).powi(2);
            let critical = 2.0 * (spring * corner).sqrt();
            let damper = |factor: f64| round(factor * damping_ratio * critical);
            let knee = round(VALVE_MPS / link.damper_ratio());

            let series = 2.0 * roll * roll_share[i] / (track * track);
            let wheel = series * class.tire_n_per_m / (class.tire_n_per_m - series);
            // Total anti-roll rate; a twist beam is part of it, not extra.
            let bar = (0.5 * (wheel - spring)).max(link.twist() * spring);
            let [bump_gap_m, rebound_gap_m] = link.travel_m();
            Suspension {
                spring_n_per_m: round(spring),
                compression_low_n_s_per_m: damper(0.77),
                compression_high_n_s_per_m: damper(0.38),
                compression_knee_mps: knee,
                rebound_low_n_s_per_m: damper(1.23),
                rebound_high_n_s_per_m: damper(0.65),
                rebound_knee_mps: knee,
                bump_gap_m,
                rebound_gap_m,
                anti_roll_n_per_m: round(bar),
                ..Suspension::default()
            }
        });
        let tire: [Tire; 2] = std::array::from_fn(|i| Tire {
            nominal_load_n: round(GRAVITY * (0.5 * sprung * share[i] + unsprung)),
            stiffness_y: [16.0, 18.0][i],
            ..Tire::default()
        });
        let mean =
            |of: fn(&Suspension) -> f64| round(0.5 * (of(&suspension[0]) + of(&suspension[1])));
        let a = round(length * (1.0 - front));
        Params {
            design: Some(*self),
            aero: self.variant.map(|_| self.aero()),
            a_m: a,
            // The sum stays the wheelbase that is drawn.
            b_m: ((length - a) * 1e4).round() / 1e4,
            track_m: track,
            cg_height_m: round(height),
            sprung_mass_kg: sprung,
            unsprung_mass_kg: unsprung,
            roll_inertia_kg_m2: round(sprung * (0.385 * track).powi(2)),
            pitch_inertia_kg_m2: round(sprung * (0.45 * length).powi(2)),
            yaw_inertia_kg_m2: round(sprung * (0.47 * length).powi(2)),
            wheel_spin_inertia_kg_m2: round(0.28 * class.unsprung_kg * radius * radius),
            wheel_radius_m: radius,
            tire_n_per_m: class.tire_n_per_m,
            // Used only if the nonlinear suspension is switched off.
            spring_n_per_m: mean(|s| s.spring_n_per_m),
            damper_n_s_per_m: mean(|s| {
                0.5 * (s.compression_low_n_s_per_m + s.rebound_low_n_s_per_m)
            }),
            tire: Some(tire),
            suspension: Some(suspension),
            ..Params::default()
        }
    }

    /// Torque envelope of this choice. It ignores edits of the parameters.
    pub fn powertrain(&self) -> Powertrain {
        if self.variant == Some(Variant::Ioniq5) {
            // Manufacturer motor ratings. Reduction, efficiency and the
            // speed limiter are explicit VMS assumptions, see docs/ioniq5.md.
            let radius = self.size().wheel_radius_m;
            return Powertrain {
                torque_nm: [0., 350.0 * 10.5 * 0.95],
                power_w: [0., 168000.0 * 0.95],
                total_power_w: 168000.0 * 0.95,
                fade_start_rad_s: 48.0 / radius,
                fade_end_rad_s: 51.0 / radius,
                front_share: 0.,
            };
        }
        let class = self.kind.class();
        // Engine and motor torque, engine and motor power, their total power
        // and the car speeds between which the torque fades.
        let [t0, t1, p0, p1, total, start, end] = match self.power {
            Power::Gasoline => [1.0, 0.0, 0.90, 0.0, 0.90, 58.0, 64.0],
            Power::Diesel => [1.20, 0.0, 0.82, 0.0, 0.82, 53.0, 58.0],
            Power::Electric => [0.0, 1.25, 0.0, 1.15, 1.15, 44.0, 50.0],
            Power::Hybrid => [0.75, 0.55, 0.65, 0.45, 1.0, 50.0, 56.0],
        };
        let radius = self.kind.size().wheel_radius_m;
        Powertrain {
            torque_nm: [t0, t1].map(|x| round(x * class.torque_nm)),
            power_w: [p0, p1].map(|x| round(x * class.power_w)),
            total_power_w: round(total * class.power_w),
            fade_start_rad_s: round(start / radius),
            fade_end_rad_s: round(end / radius),
            front_share: self.driven.front_share(),
        }
    }
}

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

// Both macros destructure without `..`, so a new model field that is missing
// here does not compile.
macro_rules! axle_fields {
    ($merge:ident, $edited:ident, $ty:ident, $prefix:literal, [$($f:ident),+ $(,)?]) => {
        fn $merge(old: &$ty, edited: &$ty, new: &$ty) -> $ty {
            let $ty { $($f: _),+ } = *new;
            $ty { $($f: pick(&old.$f, &edited.$f, &new.$f)),+ }
        }

        fn $edited(base: &[$ty; 2], edited: &[$ty; 2], out: &mut Vec<&'static str>) {
            $(if base[0].$f != edited[0].$f {
                out.push(concat!($prefix, "/0/", stringify!($f)));
            })+
            $(if base[1].$f != edited[1].$f {
                out.push(concat!($prefix, "/1/", stringify!($f)));
            })+
        }
    };
}
macro_rules! car_fields {
    ($($f:ident),+ $(,)?) => {
        /// Moves edits to another choice: a value that differs from `old` is
        /// kept, any other value comes from `new`. `old` must be the
        /// parameters that `edited` started from.
        pub fn rebase(old: &Params, edited: &Params, new: &Params) -> Params {
            let Params { design, aero: _, tire: _, suspension: _, $($f: _),+ } = *new;
            Params {
                design,
                aero: match (old.aero, edited.aero, new.aero) {
                    (Some(o), Some(e), Some(n)) => Some(Aero {
                        cd: pick(&o.cd, &e.cd, &n.cd),
                        front_area_m2: pick(&o.front_area_m2, &e.front_area_m2, &n.front_area_m2),
                        density_kg_m3: pick(&o.density_kg_m3, &e.density_kg_m3, &n.density_kg_m3),
                    }),
                    _ => pick(&old.aero, &edited.aero, &new.aero),
                },
                tire: axles(&old.tire, &edited.tire, &new.tire, merge_tire),
                suspension: axles(
                    &old.suspension, &edited.suspension, &new.suspension, merge_suspension,
                ),
                $($f: pick(&old.$f, &edited.$f, &new.$f)),+
            }
        }

        /// Paths of the edited values, relative to `/vehicle/` in a case file.
        /// A model that was switched on or off counts as one edit.
        pub fn edited_fields(base: &Params, edited: &Params) -> Vec<&'static str> {
            let mut out = Vec::new();
            $(if base.$f != edited.$f {
                out.push(stringify!($f));
            })+
            match (base.aero, edited.aero) {
                (Some(a), Some(b)) => {
                    if a.cd != b.cd { out.push("aero/cd"); }
                    if a.front_area_m2 != b.front_area_m2 { out.push("aero/front_area_m2"); }
                    if a.density_kg_m3 != b.density_kg_m3 { out.push("aero/density_kg_m3"); }
                }
                (None, None) => {}
                _ => out.push("aero"),
            }
            match (&base.tire, &edited.tire) {
                (Some(a), Some(b)) => edited_tire(a, b, &mut out),
                (None, None) => {}
                _ => out.push("tire"),
            }
            match (&base.suspension, &edited.suspension) {
                (Some(a), Some(b)) => edited_suspension(a, b, &mut out),
                (None, None) => {}
                _ => out.push("suspension"),
            }
            out
        }
    };
}

fn pick<T: PartialEq + Copy>(old: &T, edited: &T, new: &T) -> T {
    if old == edited { *new } else { *edited }
}

fn axles<T: PartialEq + Copy>(
    old: &Option<[T; 2]>,
    edited: &Option<[T; 2]>,
    new: &Option<[T; 2]>,
    merge: fn(&T, &T, &T) -> T,
) -> Option<[T; 2]> {
    match (old, edited, new) {
        (Some(o), Some(e), Some(n)) => Some(std::array::from_fn(|i| merge(&o[i], &e[i], &n[i]))),
        _ => pick(old, edited, new),
    }
}

axle_fields!(
    merge_tire,
    edited_tire,
    Tire,
    "tire",
    [
        nominal_load_n,
        peak_x,
        peak_y,
        peak_load_x,
        peak_load_y,
        stiffness_x,
        stiffness_y,
        stiffness_load_x,
        stiffness_load_y,
        shape_x,
        shape_y,
        curvature_x,
        curvature_y,
        carcass_x_n_per_m,
        carcass_y_n_per_m,
        damping_x_n_s_per_m,
        damping_y_n_s_per_m,
        relaxation_speed_y_s_per_m,
        relaxation_cap_mps,
        rolling_constant,
        rolling_linear_s_per_m,
        rolling_quartic_s4_per_m4,
        low_speed_mps,
    ]
);
axle_fields!(
    merge_suspension,
    edited_suspension,
    Suspension,
    "suspension",
    [
        spring_n_per_m,
        compression_low_n_s_per_m,
        compression_high_n_s_per_m,
        compression_knee_mps,
        rebound_low_n_s_per_m,
        rebound_high_n_s_per_m,
        rebound_knee_mps,
        bump_gap_m,
        rebound_gap_m,
        bump_stop_n_per_m,
        rebound_stop_n_per_m,
        stop_blend_m,
        stop_damping_s_per_m,
        anti_roll_n_per_m,
    ]
);
car_fields!(
    a_m,
    b_m,
    track_m,
    cg_height_m,
    sprung_mass_kg,
    unsprung_mass_kg,
    roll_inertia_kg_m2,
    pitch_inertia_kg_m2,
    yaw_inertia_kg_m2,
    wheel_spin_inertia_kg_m2,
    wheel_radius_m,
    spring_n_per_m,
    damper_n_s_per_m,
    tire_n_per_m,
    mu,
    longitudinal_stiffness_per_load,
    front_cornering_stiffness_per_load,
    rear_cornering_stiffness_per_load,
    slip_speed_mps,
);

#[cfg(test)]
mod tests {
    use super::round;

    #[test]
    fn rounding_gives_the_nearest_decimal_with_three_digits() {
        assert_eq!(round(0.0), 0.0);
        let mut x = 0.001_234_5;
        while x < 1e8 {
            let text: f64 = format!("{x:.2e}").parse().unwrap();
            assert_eq!(round(x), text, "{x}");
            assert_eq!(round(round(x)), round(x), "{x}");
            x *= 1.000_37;
        }
        for (x, y) in [
            (99.96, 100.0),
            (999.6, 1000.0),
            (0.099_96, 0.1),
            (9.996, 10.0),
        ] {
            assert_eq!(round(x), y);
        }
    }
}
