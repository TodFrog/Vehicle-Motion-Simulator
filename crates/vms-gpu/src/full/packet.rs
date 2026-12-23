use vms_vehicle::{BRAKE_SPIN, GAMMA, GRAVITY, Input, Params, Track, tire::Model};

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

impl Packet {
    pub fn new(p: &Params, u: &Input, spacing: f32) -> Result<Self, String> {
        let r = &u.road;
        let c = &u.controls;
        let (left, right) = match r.track {
            Track::Left => (1., 0.),
            Track::Right => (0., 1.),
            Track::Both => (1., 1.),
        };
        let mut rows = [[0.; 4]; 29];
        rows[..9].copy_from_slice(&[
            [
                p.a_m,
                p.b_m,
                p.track_m * 0.5,
                p.cg_height_m - p.wheel_radius_m,
            ],
            [
                p.sprung_mass_kg,
                p.unsprung_mass_kg,
                p.wheel_radius_m,
                p.wheel_spin_inertia_kg_m2,
            ],
            [
                p.roll_inertia_kg_m2,
                p.pitch_inertia_kg_m2,
                p.yaw_inertia_kg_m2,
                p.slip_speed_mps,
            ],
            [p.spring_n_per_m, p.damper_n_s_per_m, p.tire_n_per_m, p.mu],
            [
                p.longitudinal_stiffness_per_load,
                p.front_cornering_stiffness_per_load,
                p.rear_cornering_stiffness_per_load,
                u.speed_kmh / 3.6,
            ],
            [
                r.front_distance_m,
                r.length_m,
                left * r.height_m * 0.5,
                right * r.height_m * 0.5,
            ],
            [
                c.start_s,
                c.ramp_s,
                c.front_steer_deg.to_radians(),
                c.rear_steer_deg.to_radians(),
            ],
            [c.front_drive_nm, c.rear_drive_nm, c.brake_nm, BRAKE_SPIN],
            [
                GRAVITY,
                GAMMA,
                std::f64::consts::TAU / r.length_m,
                f64::from(spacing),
            ],
        ]);
        // One pair of coefficients per row. x,y are front/rear for the
        // first coefficient and z,w are front/rear for the second.
        macro_rules! pair {
            ($axles:ident, $x:ident, $y:ident) => {
                [$axles[0].$x, $axles[1].$x, $axles[0].$y, $axles[1].$y]
            };
        }
        // The tire switch of the shader, `None` for a model without a kernel.
        let tire = match p.tire_model() {
            Model::Brush(_) => Some(0.),
            Model::Transient(t) => {
                rows[28] = pair!(t, relaxation_speed_y_s_per_m, relaxation_cap_mps);
                rows[9..20].copy_from_slice(&[
                    pair!(t, nominal_load_n, low_speed_mps),
                    pair!(t, peak_x, peak_y),
                    pair!(t, peak_load_x, peak_load_y),
                    pair!(t, stiffness_x, stiffness_y),
                    pair!(t, stiffness_load_x, stiffness_load_y),
                    pair!(t, shape_x, shape_y),
                    pair!(t, curvature_x, curvature_y),
                    pair!(t, carcass_x_n_per_m, carcass_y_n_per_m),
                    pair!(t, damping_x_n_s_per_m, damping_y_n_s_per_m),
                    pair!(t, rolling_constant, rolling_linear_s_per_m),
                    [
                        t[0].rolling_quartic_s4_per_m4,
                        t[1].rolling_quartic_s4_per_m4,
                        vms_vehicle::tire::ROLLING_SPIN,
                        vms_vehicle::tire::LOAD_FLOOR,
                    ],
                ]);
                Some(1.)
            }
        };
        let tire = tire.ok_or_else(|| {
            let id = p.tire_model().id();
            format!("GPU has no kernel for the tire model {id}. Use CPU f64.")
        })?;
        if let Some(s) = p.suspension {
            rows[20..27].copy_from_slice(&[
                pair!(s, spring_n_per_m, anti_roll_n_per_m),
                pair!(s, compression_low_n_s_per_m, rebound_low_n_s_per_m),
                pair!(s, compression_high_n_s_per_m, rebound_high_n_s_per_m),
                pair!(s, compression_knee_mps, rebound_knee_mps),
                pair!(s, bump_gap_m, rebound_gap_m),
                pair!(s, bump_stop_n_per_m, rebound_stop_n_per_m),
                pair!(s, stop_blend_m, stop_damping_s_per_m),
            ]);
        }
        rows[27] = [
            tire,
            f64::from(p.suspension.is_some()),
            f64::from(c.program.is_some()),
            p.aero.map_or(0., vms_vehicle::Aero::factor_kg_per_m),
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
