use vms_vehicle::Params;

/// Outline of the simulated car relative to its centre of gravity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    /// Front bumper, positive.
    pub front_m: f64,
    /// Rear bumper, negative.
    pub rear_m: f64,
    pub width_m: f64,
    pub height_m: f64,
}

impl Outline {
    pub fn of(params: &Params) -> Self {
        let size = params.vehicle_size();
        let rear_overhang = size.length_m - size.wheelbase_m - size.front_overhang_m;
        Self {
            front_m: params.a_m + size.front_overhang_m,
            rear_m: -(params.b_m + rear_overhang),
            width_m: size.width_m,
            height_m: size.height_m,
        }
    }
}
