use vms_vehicle::wave::{GripChange, Program};
use vms_vehicle::{Input, Params};

/// Three waves, grip and command limits, and a two-source powertrain.
/// Keep this storage separate from Packet so old batches have unchanged size.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct ProgramPacket([[f32; 8]; 5]);

impl ProgramPacket {
    /// As in `Packet::new`, a new setting does not compile until it is packed.
    pub fn new(p: &Params, u: &Input) -> Result<Self, String> {
        let Some(program) = u.controls.program else {
            return Ok(Self([[0.; 8]; 5]));
        };
        let Program {
            // Packed with the ramp that replaces a missing one.
            steer_wave: _,
            drive_wave: _,
            brake_wave: _,
            rear_brake_ratio,
            pedal,
            grip,
            grip_after,
        } = program;
        let mut rows = [[0.; 8]; 5];
        rows[..3].copy_from_slice(&u.controls.waves().map(|w| w.packed()));
        let after = grip_after.unwrap_or(GripChange {
            start_s: 0.,
            rise_s: 1.,
            grip,
        });
        let GripChange {
            start_s,
            rise_s,
            grip: last,
        } = after;
        rows[3] = [
            grip[0],
            grip[1],
            last[0],
            last[1],
            start_s,
            rise_s,
            rear_brake_ratio,
            pedal,
        ];
        if pedal > 0. {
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
