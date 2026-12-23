use vms_vehicle::{Input, Params};

/// Three waves, grip and command limits, and a two-source powertrain.
/// Keep this storage separate from Packet so old batches have unchanged size.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct ProgramPacket([[f32; 8]; 5]);

impl ProgramPacket {
    pub fn new(p: &Params, u: &Input) -> Result<Self, String> {
        let Some(program) = u.controls.program else {
            return Ok(Self([[0.; 8]; 5]));
        };
        let mut rows = [[0.; 8]; 5];
        rows[..3].copy_from_slice(&u.controls.waves().map(|w| w.packed()));
        let (start, rise, after) = program.grip_after.map_or((0., 1., program.grip), |change| {
            (change.start_s, change.rise_s, change.grip)
        });
        rows[3] = [
            program.grip[0],
            program.grip[1],
            after[0],
            after[1],
            start,
            rise,
            program.rear_brake_ratio,
            program.pedal,
        ];
        if program.pedal > 0. {
            rows[4] = p
                .design
                .ok_or("GPU pedal requires vehicle design")?
                .powertrain()
                .packed();
        }
        if rows
            .iter()
            .flatten()
            .any(|&x| x != 0. && !(x as f32).is_normal())
        {
            return Err("GPU program outside normal f32 range. Use CPU f64.".into());
        }
        Ok(Self(rows.map(|r| r.map(|x| x as f32))))
    }
}
