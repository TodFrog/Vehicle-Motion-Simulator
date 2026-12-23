//! The recorded signals of the full car: their names and their places in a row.

use vms_vehicle::{Observations, State};

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub time_s: f64,
    pub state: State,
    pub obs: Observations,
}

pub fn columns() -> Vec<String> {
    let mut names = [
        "time_s",
        "x_m",
        "y_m",
        "heave_m",
        "roll_rad",
        "pitch_rad",
        "yaw_rad",
    ]
    .map(String::from)
    .to_vec();
    let corners = |name: &str| ["fl", "fr", "rl", "rr"].map(|corner| format!("{corner}_{name}"));
    names.extend(corners("wheel_z_m"));
    names.extend(corners("wheel_angle_rad"));
    names.extend(
        [
            "vx_mps",
            "vy_mps",
            "vz_mps",
            "roll_rate_rad_s",
            "pitch_rate_rad_s",
            "yaw_rate_rad_s",
        ]
        .map(String::from),
    );
    names.extend(corners("wheel_vz_mps"));
    names.extend(corners("spin_rad_s"));
    names.extend(["body_ax_mps2", "body_ay_mps2", "body_az_mps2"].map(String::from));
    for name in [
        "road_m",
        "tire_fz_n",
        "tire_fx_n",
        "tire_fy_n",
        "slip_ratio",
        "slip_angle_rad",
        "compression_m",
        "suspension_n",
        "wheel_torque_nm",
        "steer_rad",
    ] {
        names.extend(corners(name));
    }
    names
}

/// Keep all original signal positions stable. Eight additional internal
/// deformation states are last in traces of the extended model.
pub fn extended_columns() -> Vec<String> {
    let mut names = columns();
    for name in ["tire_ux_m", "tire_uy_m"] {
        names.extend(["fl", "fr", "rl", "rr"].map(|corner| format!("{corner}_{name}")));
    }
    names
}

impl Sample {
    pub(super) fn row(&self) -> [f64; 80] {
        let mut row = [0.; 80];
        row[0] = self.time_s;
        row[1..29].copy_from_slice(&self.state[..28]);
        row[29..72].copy_from_slice(&self.obs.channels());
        row[72..].copy_from_slice(&self.state[28..]);
        row
    }
    pub(super) fn from_row(row: &[f64]) -> Self {
        let mut state: State = [0.; 36];
        state[..28].copy_from_slice(&row[1..29]);
        if row.len() == 80 {
            state[28..].copy_from_slice(&row[72..]);
        }
        let wheels = |i: usize| std::array::from_fn(|j| row[i + j]);
        Self {
            time_s: row[0],
            state,
            obs: Observations {
                body_ax_mps2: row[29],
                body_ay_mps2: row[30],
                body_az_mps2: row[31],
                road_m: wheels(32),
                tire_fz_n: wheels(36),
                tire_fx_n: wheels(40),
                tire_fy_n: wheels(44),
                slip_ratio: wheels(48),
                slip_angle_rad: wheels(52),
                compression_m: wheels(56),
                suspension_n: wheels(60),
                wheel_torque_nm: wheels(64),
                steer_rad: wheels(68),
            },
        }
    }
}
