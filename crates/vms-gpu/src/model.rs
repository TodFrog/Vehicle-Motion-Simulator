use vms_vehicle::{BRAKE_SPIN, GAMMA, GRAVITY, Input, Params, Track};

/// Bound cancellation in the coupled solves in evaluate(). With ms >= m4/15
/// the factor 1 - m4 / M retains at least 1/16. This also bounds the loss
/// when eliminating the lateral acceleration from the inertia diagonals.
pub(super) fn check_mass(p: &Params) -> Result<(), String> {
    if 15. * p.sprung_mass_kg < 4. * p.unsprung_mass_kg {
        return Err("GPU f32 mass elimination requires total unsprung mass <= 15 times sprung mass. Use CPU f64.".into());
    }
    Ok(())
}

/// Nine contiguous vec4 slots in WGSL Packet. SI units throughout.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Packet([[f32; 4]; 9]);

impl Packet {
    pub fn new(p: &Params, u: &Input) -> Result<Self, String> {
        let r = &u.road;
        let c = &u.controls;
        let (left, right) = match r.track {
            Track::Left => (1., 0.),
            Track::Right => (0., 1.),
            Track::Both => (1., 1.),
        };
        let rows = [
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
            [GRAVITY, GAMMA, std::f64::consts::TAU / r.length_m, 0.],
        ]
        .map(|row| row.map(|x| x as f32));
        if !rows.iter().flatten().all(|x| x.is_finite()) {
            return Err("invalid GPU input".into());
        }
        Ok(Self(rows))
    }
}
