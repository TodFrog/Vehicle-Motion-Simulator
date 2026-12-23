use crate::range::{check_ranges, within};
use crate::serde_util::provided;
use crate::{Road, Suspension, Tire};
use serde::{Deserialize, Serialize};

/// Model state; see [`idx`] for the layout.
pub type State = [f64; 36];

/// Indices into [`State`]. Wheel order is FL, FR, RL, RR.
pub mod idx {
    /// Global position of the sprung-mass centre of gravity, m.
    pub const X: usize = 0;
    pub const Y: usize = 1;
    /// Heave from static equilibrium, m, positive up.
    pub const Z: usize = 2;
    /// rad, positive: left side up.
    pub const ROLL: usize = 3;
    /// rad, positive: nose down.
    pub const PITCH: usize = 4;
    /// rad, positive: turning left, never wrapped.
    pub const YAW: usize = 5;
    /// First of four wheel-centre heaves from static equilibrium, m.
    pub const WHEEL_Z: usize = 6;
    /// First of four accumulated wheel rotation angles, rad.
    pub const WHEEL_ANGLE: usize = 10;
    /// Velocity in the heading frame (yaw only, z vertical), m/s.
    pub const VX: usize = 14;
    pub const VY: usize = 15;
    pub const VZ: usize = 16;
    /// Roll, pitch and yaw angle rates, rad/s.
    pub const P: usize = 17;
    pub const Q: usize = 18;
    pub const R: usize = 19;
    /// First of four vertical wheel velocities, m/s.
    pub const WHEEL_VZ: usize = 20;
    /// First of four wheel spins, rad/s, positive rolling forward.
    pub const SPIN: usize = 24;
    /// First of four contact deflections along the wheel, m. This and
    /// [`TIRE_UY`] stay zero unless `Params::tire` is set.
    pub const TIRE_UX: usize = 28;
    /// First of four contact deflections to the left of the wheel, m.
    pub const TIRE_UY: usize = 32;
}

/// Longitudinal aerodynamic drag in still air at the sprung-mass CG.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aero {
    /// Dimensionless drag coefficient.
    pub cd: f64,
    /// Projected frontal area in m².
    pub front_area_m2: f64,
    /// Air density in kg/m³.
    pub density_kg_m3: f64,
}

impl Aero {
    pub(crate) fn check_ranges(&self) -> Result<(), String> {
        check_ranges! { self, "aero/", Aero {
            cd: 0.0..=2.0,
            front_area_m2: 0.1..=10.0,
            density_kg_m3: 0.1..=2.0,
        } }
    }

    /// Coefficient shared by the CPU model and the GPU packet.
    pub fn factor_kg_per_m(self) -> f64 {
        0.5 * self.density_kg_m3 * self.cd * self.front_area_m2
    }

    /// Signed body-X force in N. Positive speed means forward motion.
    pub fn drag_force_n(self, vx_mps: f64) -> f64 {
        -self.factor_kg_per_m() * vx_mps * vx_mps.abs()
    }
}

/// Vehicle parameters. The defaults describe a synthetic sedan, not a
/// measured vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {
    /// Catalog source and drive selection. Expanded physical values are authoritative.
    #[serde(
        default,
        deserialize_with = "provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub design: Option<crate::catalog::Design>,
    /// Omit for the original force law without aerodynamic drag.
    #[serde(
        default,
        deserialize_with = "provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub aero: Option<Aero>,
    /// Sprung-mass centre of gravity to front axle.
    pub a_m: f64,
    /// Sprung-mass centre of gravity to rear axle.
    pub b_m: f64,
    pub track_m: f64,
    /// Static height of the sprung-mass centre of gravity above the road.
    pub cg_height_m: f64,
    pub sprung_mass_kg: f64,
    /// Per wheel.
    pub unsprung_mass_kg: f64,
    /// Sprung-body inertias about its own centre of gravity.
    pub roll_inertia_kg_m2: f64,
    pub pitch_inertia_kg_m2: f64,
    pub yaw_inertia_kg_m2: f64,
    /// Per wheel, including the parts that rotate with it.
    pub wheel_spin_inertia_kg_m2: f64,
    pub wheel_radius_m: f64,
    /// Per wheel, at the wheel.
    pub spring_n_per_m: f64,
    /// Per wheel, at the wheel.
    pub damper_n_s_per_m: f64,
    /// Vertical tire stiffness per wheel.
    pub tire_n_per_m: f64,
    /// Friction coefficient of the brush tire. With `tire` set, the common
    /// multiplier on its peak coefficients.
    pub mu: f64,
    /// Longitudinal force per unit slip ratio and unit vertical load.
    pub longitudinal_stiffness_per_load: f64,
    /// Lateral force per unit tan(slip angle) and unit vertical load.
    pub front_cornering_stiffness_per_load: f64,
    pub rear_cornering_stiffness_per_load: f64,
    /// Speed below which slip is regularized.
    pub slip_speed_mps: f64,
    /// Front and rear transient tires, instead of the brush tire.
    #[serde(
        default,
        deserialize_with = "provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub tire: Option<[Tire; 2]>,
    /// Front and rear nonlinear suspensions, instead of `spring_n_per_m` and
    /// `damper_n_s_per_m`.
    #[serde(
        default,
        deserialize_with = "provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub suspension: Option<[Suspension; 2]>,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            design: None,
            aero: None,
            a_m: 1.2,
            b_m: 1.6,
            track_m: 1.6,
            cg_height_m: 0.55,
            sprung_mass_kg: 1320.0,
            unsprung_mass_kg: 40.0,
            roll_inertia_kg_m2: 500.0,
            pitch_inertia_kg_m2: 2100.0,
            yaw_inertia_kg_m2: 2300.0,
            wheel_spin_inertia_kg_m2: 1.2,
            wheel_radius_m: 0.32,
            spring_n_per_m: 30_000.0,
            damper_n_s_per_m: 1_800.0,
            tire_n_per_m: 210_000.0,
            mu: 0.95,
            longitudinal_stiffness_per_load: 20.0,
            front_cornering_stiffness_per_load: 14.0,
            rear_cornering_stiffness_per_load: 16.0,
            slip_speed_mps: 1.0,
            tire: None,
            suspension: None,
        }
    }
}

impl Params {
    /// The numbers of the car itself; its optional parts have their own.
    pub(crate) fn check_ranges(&self) -> Result<(), String> {
        check_ranges! { self, "", Params {
            a_m: 0.3..=5.0,
            b_m: 0.3..=5.0,
            track_m: 0.5..=3.0,
            cg_height_m: 0.1..=2.0,
            sprung_mass_kg: 100.0..=20_000.0,
            unsprung_mass_kg: 5.0..=1_000.0,
            roll_inertia_kg_m2: 10.0..=100_000.0,
            pitch_inertia_kg_m2: 10.0..=300_000.0,
            yaw_inertia_kg_m2: 10.0..=300_000.0,
            wheel_spin_inertia_kg_m2: 0.05..=100.0,
            wheel_radius_m: 0.1..=1.0,
            spring_n_per_m: 1_000.0..=1_000_000.0,
            damper_n_s_per_m: 0.0..=100_000.0,
            tire_n_per_m: 10_000.0..=5_000_000.0,
            mu: 0.05..=2.0,
            longitudinal_stiffness_per_load: 1.0..=60.0,
            front_cornering_stiffness_per_load: 1.0..=60.0,
            rear_cornering_stiffness_per_load: 1.0..=60.0,
            slip_speed_mps: 0.1..=5.0;
            skip design, aero, tire, suspension
        } }
    }
}

/// Open-loop commands. Without a program they share one smooth ramp.
/// Torques are per wheel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Controls {
    #[serde(
        default,
        deserialize_with = "provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub program: Option<crate::wave::Program>,
    /// Road-wheel angle, positive left.
    pub front_steer_deg: f64,
    pub rear_steer_deg: f64,
    /// Positive drives forward.
    pub front_drive_nm: f64,
    pub rear_drive_nm: f64,
    /// Nonnegative magnitude applied to every wheel against its rotation.
    pub brake_nm: f64,
    pub start_s: f64,
    pub ramp_s: f64,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            program: None,
            front_steer_deg: 0.0,
            rear_steer_deg: 0.0,
            front_drive_nm: 0.0,
            rear_drive_nm: 0.0,
            brake_nm: 0.0,
            start_s: 0.0,
            ramp_s: 0.5,
        }
    }
}

impl Controls {
    pub(crate) fn check_ranges(&self) -> Result<(), String> {
        check_ranges! { self, "", Controls {
            front_steer_deg: -45.0..=45.0,
            rear_steer_deg: -45.0..=45.0,
            front_drive_nm: -10_000.0..=10_000.0,
            rear_drive_nm: -10_000.0..=10_000.0,
            brake_nm: 0.0..=20_000.0,
            start_s: 0.0..=100_000.0,
            ramp_s: 0.01..=1_000.0;
            skip program
        } }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub speed_kmh: f64,
    pub road: Road,
    pub controls: Controls,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            speed_kmh: 30.0,
            road: Road::default(),
            controls: Controls::default(),
        }
    }
}

impl Input {
    /// Every number but those of the program, which needs the car as well.
    pub(crate) fn check_ranges(&self) -> Result<(), String> {
        let Input {
            speed_kmh,
            road,
            controls,
        } = self;
        within("speed_kmh", *speed_kmh, 0.0, 250.0)?;
        road.check_ranges()?;
        controls.check_ranges()
    }
}

/// Algebraic outputs at one instant. Wheel order is FL, FR, RL, RR.
#[derive(Clone, Copy, Debug)]
pub struct Observations {
    pub road_m: [f64; 4],
    /// Vertical contact load, never negative.
    pub tire_fz_n: [f64; 4],
    /// Friction forces along and left of the steered wheel.
    pub tire_fx_n: [f64; 4],
    pub tire_fy_n: [f64; 4],
    /// Positive when driving.
    pub slip_ratio: [f64; 4],
    /// Positive when it produces a leftward force.
    pub slip_angle_rad: [f64; 4],
    /// Suspension compression from static equilibrium.
    pub compression_m: [f64; 4],
    /// Total suspension force on the body, positive up.
    pub suspension_n: [f64; 4],
    /// Net drive and brake torque.
    pub wheel_torque_nm: [f64; 4],
    pub steer_rad: [f64; 4],
    /// Inertial acceleration of the sprung-mass centre of gravity in the
    /// heading frame. `az` is zero at rest.
    pub body_ax_mps2: f64,
    pub body_ay_mps2: f64,
    pub body_az_mps2: f64,
}
