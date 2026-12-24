//! Limits of the inputs. Errors start with the JSON path of the value.

use super::{MAX_SENSORS, MAX_TRAFFIC, World};
use std::fmt::Display;

impl World {
    /// Errors start with the JSON path of the value inside this object.
    pub fn validate(&self, step_us: u32) -> Result<(), String> {
        if step_us == 0 {
            return Err("step_us must be positive".into());
        }
        if self.sensors.len() > MAX_SENSORS {
            return Err(format!("sensors: at most {MAX_SENSORS}"));
        }
        if self.traffic.len() > MAX_TRAFFIC {
            return Err(format!("traffic: at most {MAX_TRAFFIC}"));
        }
        for (i, s) in self.sensors.iter().enumerate() {
            let at = format!("sensors/{i}");
            check_id(&at, &s.id, self.sensors[..i].iter().map(|s| &s.id))?;
            let n = &s.noise;
            for (name, value, low, high) in [
                ("position_m/0", s.position_m[0], -10., 10.),
                ("position_m/1", s.position_m[1], -3., 3.),
                ("position_m/2", s.position_m[2], 0., 5.),
                ("yaw_deg", s.yaw_deg, -180., 180.),
                ("pitch_deg", s.pitch_deg, -90., 90.),
                ("horizontal_fov_deg", s.horizontal_fov_deg, 0.1, 360.),
                ("vertical_fov_deg", s.vertical_fov_deg, 0.1, 180.),
                ("range_m", s.range_m, 0.1, 500.),
                ("noise/range_m", n.range_m, 0., 10.),
                ("noise/range_ratio", n.range_ratio, 0., 0.5),
                ("noise/angle_deg", n.angle_deg, 0., 10.),
                ("noise/range_rate_mps", n.range_rate_mps, 0., 10.),
                ("noise/miss_probability", n.miss_probability, 0., 1.),
            ] {
                within(format_args!("{at}/{name}"), value, low, high)?;
            }
            check_time(format_args!("{at}/period_us"), s.period_us, 1, step_us)?;
            check_time(format_args!("{at}/delay_us"), s.delay_us, 0, step_us)?;
        }
        let mut names = std::collections::HashMap::new();
        for (i, t) in self.traffic.iter().enumerate() {
            let at = format!("traffic/{i}");
            // Names from other simulators, such as `42` or `flow.0`.
            let length = t.id.chars().count();
            if !(1..=64).contains(&length) || t.id.chars().any(char::is_control) {
                return Err(format!("{at}/id needs 1 to 64 printable characters"));
            }
            if names.insert(t.id.as_str(), i).is_some() {
                return Err(format!("{at}/id repeats {}", t.id));
            }
            t.check(&at)?;
        }
        if let Some(acc) = &self.acc {
            acc.check(&self.sensors, step_us)?;
        }
        Ok(())
    }
}

fn check_id<'a>(
    at: &str,
    id: &str,
    mut earlier: impl Iterator<Item = &'a String>,
) -> Result<(), String> {
    let valid = id.len() <= 48
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !valid {
        return Err(format!("{at}/id must match [a-z][a-z0-9-]{{0,47}}"));
    }
    if earlier.any(|other| other == id) {
        return Err(format!("{at}/id repeats {id}"));
    }
    Ok(())
}

/// NaN is outside every range. The name is written only into the message, so
/// compose it with `format_args!`: a recording has 2 million values to check.
pub(crate) fn within(name: impl Display, value: f64, low: f64, high: f64) -> Result<(), String> {
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!("{name} must be in [{low}, {high}], got {value}"))
    }
}

/// Rounding to the grid would silently change the requested timing.
pub(crate) fn check_time(
    name: impl Display,
    value: u32,
    low: u32,
    step_us: u32,
) -> Result<(), String> {
    if !(low..=1_000_000).contains(&value) {
        return Err(format!("{name} must be in [{low}, 1000000], got {value}"));
    }
    if !value.is_multiple_of(step_us) {
        return Err(format!(
            "{name} must be a multiple of the {step_us} us step, got {value}"
        ));
    }
    Ok(())
}
