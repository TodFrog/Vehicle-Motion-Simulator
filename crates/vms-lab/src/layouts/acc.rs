//! Which sensor an ACC can use.

use crate::world::{Acc, Sensor};

/// Forward enough for the ACC, and not limited to a few metres.
pub fn suits_acc(s: &Sensor) -> bool {
    s.yaw_deg.abs() <= 45. && s.kind.acc_rank().is_some()
}

/// The sensor that an ACC would choose.
pub fn best_for_acc(sensors: &[Sensor]) -> Option<&Sensor> {
    let suited = sensors.iter().filter(|s| suits_acc(s));
    suited.min_by_key(|s| s.kind.acc_rank())
}

/// Keep the sensor of the ACC when it suits, or choose the best one.
/// Returns false, without a change, when there is none.
pub fn follow(acc: &mut Acc, sensors: &[Sensor], step_us: u32) -> bool {
    let kept = sensors.iter().find(|s| s.id == acc.sensor && suits_acc(s));
    let Some(sensor) = kept.or_else(|| best_for_acc(sensors)) else {
        return false;
    };
    acc.sensor.clone_from(&sensor.id);
    extend_timeout(acc, sensor, step_us);
    true
}

pub(super) fn extend_timeout(acc: &mut Acc, sensor: &Sensor, step_us: u32) {
    let least = sensor.period_us.saturating_add(sensor.delay_us);
    if acc.timeout_us < least {
        acc.timeout_us = least.checked_next_multiple_of(step_us).unwrap_or(least);
    }
}
