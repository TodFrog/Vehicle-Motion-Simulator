//! What the shader returns for each case.
use vms_vehicle::{Outcome, check_state, suspension::STOP_DEPTH};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Record {
    // Position, attitude, wheel heights, wheel angles then respective velocities.
    pub state: [[f32; 4]; 10],
    pub peaks: [f32; 4],
    pub min_fz: f32,
    pub compression: f32,
    pub completed: u32,
    pub failed: u32,
    pub fractional_motion: [f32; 4],
    pub fractional_angle: [f32; 4],
    pub intervals_at_limit: u32,
    // WGSL rounds the array stride to a 16-byte boundary.
    pub padding: [u32; 3],
}

impl crate::Record for Record {
    type Outcome = Outcome;

    fn decode(&self, steps: u32) -> Result<Outcome, String> {
        if self.failed != 0 || self.completed != steps || self.intervals_at_limit > steps {
            let reason = match self.failed {
                2 => "wheel travel exceeds road profile spacing".into(),
                3 => format!("damped suspension stop depth exceeds {STOP_DEPTH:.2} m"),
                _ => "invalid or incomplete state".to_owned(),
            };
            return Err(format!(
                "invalid GPU trajectory at step {} of {steps}: {reason}",
                self.completed
            ));
        }
        let mut state = [0.; 36];
        let (halves, _) = state.as_chunks_mut::<14>();
        let (packed, _) = self.state.as_chunks::<4>();
        for (dst, src) in halves.iter_mut().zip(packed) {
            for (v, x) in dst.iter_mut().zip(
                src[0][..3]
                    .iter()
                    .chain(&src[1][..3])
                    .chain(&src[2])
                    .chain(&src[3]),
            ) {
                *v = f64::from(*x);
            }
        }
        for (v, x) in state[28..].iter_mut().zip(self.state[8..].iter().flatten()) {
            *v = f64::from(*x);
        }
        check_state(&state)?;
        if !self
            .peaks
            .iter()
            .chain([&self.min_fz, &self.compression])
            .all(|x| x.is_finite())
        {
            return Err("non-finite GPU metrics".into());
        }
        let [peak_heave_m, peak_roll_rad, peak_pitch_rad, peak_az_mps2] = self.peaks.map(f64::from);
        Ok(Outcome {
            intervals_at_limit: self.intervals_at_limit,
            state,
            peak_heave_m,
            peak_roll_rad,
            peak_pitch_rad,
            peak_az_mps2,
            min_fz_n: self.min_fz.into(),
            max_compression_m: self.compression.into(),
        })
    }
}
