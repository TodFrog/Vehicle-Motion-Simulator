use crate::{Suspension, Tire};
use serde::{Deserialize, Serialize};

// Absence selects the legacy model. An explicit null usually indicates
// missing data and must not silently select a different force law.
fn provided<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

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

/// Wheels that meet the bump. Assigned by vehicle side, not by global y.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Track {
    Left,
    Right,
    #[default]
    Both,
}

/// Flat road with one raised-cosine bump across global x.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Road {
    pub track: Track,
    /// From the front axle at time zero to the start of the bump.
    pub front_distance_m: f64,
    /// Peak height; negative values describe a dip.
    pub height_m: f64,
    pub length_m: f64,
}

impl Default for Road {
    fn default() -> Self {
        Self {
            track: Track::Both,
            front_distance_m: 5.0,
            height_m: 0.05,
            length_m: 1.0,
        }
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
