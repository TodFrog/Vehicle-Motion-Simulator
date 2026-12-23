//! CPU steering replay on flat ground with no yaw, pedal or pose inputs.
//! Usage: steering_replay params.json sensor_y_m coast|track < grid.csv > estimates.csv
//! Grid: contiguous zero-based windows, each starting at tick 0. One row per
//! millisecond, no quotes. Feed an effective front road-wheel angle (ISO 8855)
//! and longitudinal speed at a rigid sensor mounted left-positive of the CG.
//! An output row observes the state before applying that row's held commands.
//! Two 500 µs integration steps share one 1 ms command.
//! "track" imposes a bounded proportional rear torque using measured speed.
//! It is a conditional diagnostic, not a reconstruction of the driver's torque.

use std::io::{self, BufRead, BufWriter, Write};
use vms_vehicle::{
    Environment, Input, Method, Params, idx, initial, ports::Commands, try_step_with,
};

const HEADER: &str = "window,tick,steer_rad,vx_sensor_mps";
const DT: f64 = 0.001;

fn replay(
    p: &Params,
    sensor_y: f64,
    track: bool,
    source: impl BufRead,
    mut output: impl Write,
) -> Result<(), Box<dyn std::error::Error>> {
    if !sensor_y.is_finite() {
        return Err("invalid lateral sensor offset".into());
    }
    let mut lines = source.lines();
    if lines.next().transpose()?.as_deref() != Some(HEADER) {
        return Err(format!("expected header {HEADER}").into());
    }
    writeln!(
        output,
        "window,tick,yaw_rate_radps,vx_pred_mps,rear_nm_per_wheel,limited"
    )?;
    let mut input = Input::default();
    input.road.height_m = 0.;
    let mass = p.sprung_mass_kg + 4. * p.unsprung_mass_kg;
    let mut state = initial(p, &input);
    let (mut window, mut tick) = (0_u32, 0_u32);
    let mut failed = false;
    for row in lines {
        let row = row?;
        let mut fields = row.split(',');
        let id: u32 = fields.next().ok_or("missing window")?.parse()?;
        let n: u32 = fields.next().ok_or("missing tick")?.parse()?;
        let angle: f64 = fields.next().ok_or("missing steer")?.parse()?;
        let speed: f64 = fields.next().ok_or("missing speed")?.parse()?;
        if fields.next().is_some() || !angle.is_finite() || !speed.is_finite() {
            return Err(format!("invalid row at {id}:{n}").into());
        }
        if id == window + 1 && tick > 0 {
            window = id;
            tick = 0;
            failed = false;
        }
        if id != window || n != tick {
            return Err(format!("expected {window}:{tick}, got {id}:{n}").into());
        }
        if tick == 0 {
            input.speed_kmh = speed * 3.6;
            state = initial(p, &input);
        }
        tick += 1;
        if failed {
            continue;
        }
        let r = state[idx::R];
        let predicted = state[idx::VX] - sensor_y * r;
        let request = if track { 8. * (speed - predicted) } else { 0. };
        let torque = mass * p.wheel_radius_m * request.clamp(-4., 4.) * 0.5;
        let env = Environment {
            commands: Some(Commands {
                steer_rad: [angle, angle, 0., 0.],
                drive_nm: [0., 0., torque, torque],
                ..Default::default()
            }),
            ..Default::default()
        };
        let result = env.validate(p, &input, 500, Method::Ros2w).and_then(|()| {
            for half in 0..2 {
                let t = (f64::from(n) + 0.5 * f64::from(half)) * DT;
                if try_step_with(p, &input, t, 0.5 * DT, &mut state, env)?.limit_reached {
                    return Err("subdivision limit reached".to_string());
                }
            }
            Ok(())
        });
        match result {
            Ok(()) => writeln!(
                output,
                "{id},{n},{r},{predicted},{torque},{}",
                u8::from(request.abs() >= 4.)
            )?,
            other => {
                failed = true;
                eprintln!("failed window {id} tick {n}: {other:?}");
                // Consumers must discard this window including any preceding rows.
                writeln!(output, "{id},{n},NaN,NaN,NaN,1")?;
            }
        }
    }
    if tick == 0 {
        return Err("empty grid".into());
    }
    output.flush()?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [path, y, mode] = &args[..] else {
        return Err("expected params.json sensor_y_m coast|track".into());
    };
    let p: Params = serde_json::from_slice(&std::fs::read(path)?)?;
    let track = match mode.as_str() {
        "track" => true,
        "coast" => false,
        _ => return Err("unknown mode".into()),
    };
    replay(
        &p,
        y.parse()?,
        track,
        io::stdin().lock(),
        BufWriter::new(io::stdout().lock()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_and_mirrored_turns_reset_and_no_future_speed_leaks() {
        let mut grid = format!("{HEADER}\n");
        for (id, angle) in [0., 0.03, -0.03].into_iter().enumerate() {
            for n in 0..1500 {
                grid.push_str(&format!("{id},{n},{angle},12\n"));
            }
        }
        let mut result = Vec::new();
        replay(&Params::default(), 0., false, grid.as_bytes(), &mut result).unwrap();
        let rows: Vec<Vec<f64>> = std::str::from_utf8(&result)
            .unwrap()
            .lines()
            .skip(1)
            .map(|row| row.split(',').map(|v| v.parse().unwrap()).collect())
            .collect();
        assert_eq!(rows.len(), 4500);
        for i in 0..1500 {
            assert!(rows[i][2].abs() < 1e-12);
            assert!((rows[i + 1500][2] + rows[i + 3000][2]).abs() < 1e-10);
            assert_eq!(rows[i + 1500][4], 0.);
        }
        assert_eq!(rows[1500][2], 0.);
        assert!(rows[2999][2] > 0.);
        let grid = format!("{HEADER}\n0,0,0,12\n0,1,0,14\n");
        result.clear();
        replay(&Params::default(), 0., true, grid.as_bytes(), &mut result).unwrap();
        let csv = std::str::from_utf8(&result).unwrap();
        assert_eq!(csv.lines().nth(1).unwrap(), "0,0,0,12,0,0");
        assert!(csv.lines().nth(2).unwrap().ends_with(",947.2,1"));
    }
}
