use vms_vehicle::tire::{LOAD_FLOOR, Model, ROLLING_SPIN};
use vms_vehicle::{
    Aero, BRAKE_SPIN, Controls, GAMMA, GRAVITY, Input, Params, Road, Suspension, Tire, Track,
};

/// Bound cancellation in the coupled solves in evaluate(). With ms >= m4/15
/// the factor 1 - m4 / M retains at least 1/16. This also bounds the loss
/// when eliminating the lateral acceleration from the inertia diagonals.
pub(super) fn check_mass(p: &Params) -> Result<(), String> {
    if 15. * p.sprung_mass_kg < 4. * p.unsprung_mass_kg {
        return Err("GPU f32 mass elimination requires total unsprung mass <= 15 times sprung mass. Use CPU f64.".into());
    }
    Ok(())
}

/// Contiguous vec4 slots in WGSL Packet. SI units throughout.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Packet([[f32; 4]; 29]);

/// One row per pair of coefficients: x,y hold the first one for the front and
/// the rear, z,w the second. Every field needs a place, also one that is not
/// part of a pair, see [`Packet::new`].
macro_rules! pairs {
    ($axles:expr, $type:ident { $([$x:ident, $y:ident]),+ $(; alone $other:ident)? }) => {{
        let [front, rear] = $axles;
        let $type { $($x: _, $y: _,)+ $($other: _)? } = front;
        [$([front.$x, rear.$x, front.$y, rear.$y]),+]
    }};
}

impl Packet {
    /// Takes every structure apart without `..`. A new parameter does not
    /// compile until it has a slot here, or a reason why the shader can do
    /// without it.
    pub fn new(p: &Params, u: &Input, spacing: f32) -> Result<Self, String> {
        let Params {
            // Only the pedal needs it, see `ProgramPacket`.
            design: _,
            aero,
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
            // Part of `tire_model`.
            tire: _,
            suspension,
        } = *p;
        let Input {
            speed_kmh,
            road:
                Road {
                    track,
                    front_distance_m,
                    height_m,
                    length_m,
                },
            controls:
                Controls {
                    program,
                    front_steer_deg,
                    rear_steer_deg,
                    front_drive_nm,
                    rear_drive_nm,
                    brake_nm,
                    start_s,
                    ramp_s,
                },
        } = *u;
        let (left, right) = match track {
            Track::Left => (1., 0.),
            Track::Right => (0., 1.),
            Track::Both => (1., 1.),
        };
        let drag = aero.map_or(0., |aero| {
            let Aero {
                cd: _,
                front_area_m2: _,
                density_kg_m3: _,
            } = aero;
            aero.factor_kg_per_m()
        });
        let mut rows = [[0.; 4]; 29];
        rows[..9].copy_from_slice(&[
            [a_m, b_m, track_m * 0.5, cg_height_m - wheel_radius_m],
            [
                sprung_mass_kg,
                unsprung_mass_kg,
                wheel_radius_m,
                wheel_spin_inertia_kg_m2,
            ],
            [
                roll_inertia_kg_m2,
                pitch_inertia_kg_m2,
                yaw_inertia_kg_m2,
                slip_speed_mps,
            ],
            [spring_n_per_m, damper_n_s_per_m, tire_n_per_m, mu],
            [
                longitudinal_stiffness_per_load,
                front_cornering_stiffness_per_load,
                rear_cornering_stiffness_per_load,
                speed_kmh / 3.6,
            ],
            [
                front_distance_m,
                length_m,
                left * height_m * 0.5,
                right * height_m * 0.5,
            ],
            [
                start_s,
                ramp_s,
                front_steer_deg.to_radians(),
                rear_steer_deg.to_radians(),
            ],
            [front_drive_nm, rear_drive_nm, brake_nm, BRAKE_SPIN],
            [
                GRAVITY,
                GAMMA,
                std::f64::consts::TAU / length_m,
                f64::from(spacing),
            ],
        ]);
        // The tire switch of the shader, `None` for a model without a kernel.
        let tire = match p.tire_model() {
            Model::Brush(_) => Some(0.),
            Model::Transient(t) => {
                let [relaxation, others @ ..] = pairs!(
                    t,
                    Tire {
                        [relaxation_speed_y_s_per_m, relaxation_cap_mps],
                        [nominal_load_n, low_speed_mps],
                        [peak_x, peak_y],
                        [peak_load_x, peak_load_y],
                        [stiffness_x, stiffness_y],
                        [stiffness_load_x, stiffness_load_y],
                        [shape_x, shape_y],
                        [curvature_x, curvature_y],
                        [carcass_x_n_per_m, carcass_y_n_per_m],
                        [damping_x_n_s_per_m, damping_y_n_s_per_m],
                        [rolling_constant, rolling_linear_s_per_m];
                        alone rolling_quartic_s4_per_m4
                    }
                );
                rows[9..19].copy_from_slice(&others);
                rows[19] = [
                    t[0].rolling_quartic_s4_per_m4,
                    t[1].rolling_quartic_s4_per_m4,
                    ROLLING_SPIN,
                    LOAD_FLOOR,
                ];
                rows[28] = relaxation;
                Some(1.)
            }
        };
        let tire = tire.ok_or_else(|| {
            let id = p.tire_model().id();
            format!("GPU has no kernel for the tire model {id}. Use CPU f64.")
        })?;
        if let Some(s) = &suspension {
            rows[20..27].copy_from_slice(&pairs!(
                s,
                Suspension {
                    [spring_n_per_m, anti_roll_n_per_m],
                    [compression_low_n_s_per_m, rebound_low_n_s_per_m],
                    [compression_high_n_s_per_m, rebound_high_n_s_per_m],
                    [compression_knee_mps, rebound_knee_mps],
                    [bump_gap_m, rebound_gap_m],
                    [bump_stop_n_per_m, rebound_stop_n_per_m],
                    [stop_blend_m, stop_damping_s_per_m]
                }
            ));
        }
        rows[27] = [
            tire,
            f64::from(suspension.is_some()),
            f64::from(program.is_some()),
            drag,
        ];
        if rows
            .iter()
            .flatten()
            .any(|&x| x != 0. && !(x as f32).is_normal())
        {
            return Err("GPU parameter outside normal f32 range. Use CPU f64.".into());
        }
        let rows = rows.map(|row| row.map(|x| x as f32));
        Ok(Self(rows))
    }
}
