//! Changes to the sensors of a world. Each one succeeds as a whole or leaves
//! the world as it was.

use super::acc::{extend_timeout, follow};
use super::{Layout, Spot};
use crate::world::{Acc, MAX_SENSORS, Sensor, SensorKind, World};
use vms_vehicle::Params;

/// Values to replace; `None` keeps the current one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    /// Resets everything except position and direction to the new kind.
    pub kind: Option<SensorKind>,
    pub x_m: Option<f64>,
    pub y_m: Option<f64>,
    pub z_m: Option<f64>,
    pub yaw_deg: Option<f64>,
    pub pitch_deg: Option<f64>,
    pub horizontal_fov_deg: Option<f64>,
    pub vertical_fov_deg: Option<f64>,
    pub range_m: Option<f64>,
    /// Multiples of the solver step; others are refused, not rounded.
    pub period_us: Option<u32>,
    pub delay_us: Option<u32>,
}

/// Replace all sensors. An active ACC keeps its settings and moves to the
/// best forward sensor, or the layout is refused.
pub fn apply(
    world: &mut World,
    params: &Params,
    step_us: u32,
    layout: Layout,
) -> Result<(), String> {
    check_step(step_us)?;
    let mut sensors = layout.sensors(params);
    for s in &mut sensors {
        align(s, step_us);
    }
    let mut acc = world.acc.clone();
    if let Some(acc) = &mut acc
        && !follow(acc, &sensors, step_us)
    {
        return Err(format!(
            "layout {} has no forward sensor for the ACC. Switch the ACC off first",
            layout.id()
        ));
    }
    commit(world, sensors, acc, step_us)
}

/// Append one sensor with the usual settings of its kind. Returns its id.
pub fn add(
    world: &mut World,
    params: &Params,
    step_us: u32,
    kind: SensorKind,
    spot: Spot,
) -> Result<String, String> {
    check_step(step_us)?;
    if world.sensors.len() >= MAX_SENSORS {
        return Err(format!("sensors: at most {MAX_SENSORS}"));
    }
    let sensor = fresh(&world.sensors, params, step_us, kind, spot);
    let id = sensor.id.clone();
    let mut sensors = world.sensors.clone();
    sensors.push(sensor);
    commit(world, sensors, world.acc.clone(), step_us)?;
    Ok(id)
}

/// Move a sensor to a spot and turn it outward. Everything else stays.
pub fn place(
    world: &mut World,
    params: &Params,
    step_us: u32,
    id: &str,
    spot: Spot,
) -> Result<(), String> {
    let i = index(world, id)?;
    let mut sensors = world.sensors.clone();
    let m = spot.mount(params, sensors[i].kind);
    (sensors[i].position_m, sensors[i].yaw_deg) = (m.position_m, m.yaw_deg);
    commit(world, sensors, world.acc.clone(), step_us)
}

pub fn edit(world: &mut World, step_us: u32, id: &str, change: &Change) -> Result<(), String> {
    check_step(step_us)?;
    let i = index(world, id)?;
    let followed = world.acc.as_ref().is_some_and(|acc| acc.sensor == id);
    if followed
        && let Some(kind) = change.kind
        && kind.acc_rank().is_none()
    {
        return Err(format!(
            "sensor {id:?} is used by the ACC, and an {} sensor sees only a few metres",
            kind.id()
        ));
    }
    let mut sensors = world.sensors.clone();
    let s = &mut sensors[i];
    if let Some(kind) = change.kind
        && kind != s.kind
    {
        *s = with_kind(s, kind, step_us);
    }
    let [x, y, z] = &mut s.position_m;
    for (value, new) in [
        (x, change.x_m),
        (y, change.y_m),
        (z, change.z_m),
        (&mut s.yaw_deg, change.yaw_deg),
        (&mut s.pitch_deg, change.pitch_deg),
        (&mut s.horizontal_fov_deg, change.horizontal_fov_deg),
        (&mut s.vertical_fov_deg, change.vertical_fov_deg),
        (&mut s.range_m, change.range_m),
    ] {
        *value = new.unwrap_or(*value);
    }
    s.period_us = change.period_us.unwrap_or(s.period_us);
    s.delay_us = change.delay_us.unwrap_or(s.delay_us);
    let mut acc = world.acc.clone();
    if let Some(acc) = &mut acc
        && followed
    {
        extend_timeout(acc, &sensors[i], step_us);
    }
    commit(world, sensors, acc, step_us)
}

/// Take one sensor away. The one the ACC follows is refused.
pub fn remove(world: &mut World, id: &str) -> Result<Sensor, String> {
    let i = index(world, id)?;
    if world.acc.as_ref().is_some_and(|acc| acc.sensor == id) {
        return Err(format!(
            "sensor {id:?} is used by the ACC. Switch the ACC off or give it another sensor first"
        ));
    }
    Ok(world.sensors.remove(i))
}

/// A sensor for a spot that is not in the list yet, with an unused id.
pub fn fresh(
    sensors: &[Sensor],
    params: &Params,
    step_us: u32,
    kind: SensorKind,
    spot: Spot,
) -> Sensor {
    let m = spot.mount(params, kind);
    let id = free_id(sensors, &format!("{}-{}", spot.id(), kind.id()));
    let mut s = Sensor::new(&id, kind, m.position_m, m.yaw_deg);
    align(&mut s, step_us);
    s
}

/// The same sensor on the other side of the car, with an unused id. `None`
/// in the middle, where both would coincide.
pub fn mirrored(sensors: &[Sensor], sensor: &Sensor) -> Option<Sensor> {
    if sensor.position_m[1].abs() < 0.02 {
        return None;
    }
    let mut s = sensor.clone();
    s.position_m[1] = -s.position_m[1];
    if s.yaw_deg.abs() < 180. {
        s.yaw_deg = -s.yaw_deg;
    }
    let id = if s.id.contains("left") {
        s.id.replacen("left", "right", 1)
    } else {
        s.id.replacen("right", "left", 1)
    };
    s.id = free_id(sensors, &id);
    Some(s)
}

/// Another kind at the same place and in the same direction.
pub fn with_kind(sensor: &Sensor, kind: SensorKind, step_us: u32) -> Sensor {
    let mut s = Sensor::new(&sensor.id, kind, sensor.position_m, sensor.yaw_deg);
    s.pitch_deg = sensor.pitch_deg;
    align(&mut s, step_us);
    s
}

fn free_id(sensors: &[Sensor], wanted: &str) -> String {
    let used = |id: &str| sensors.iter().any(|s| s.id == id);
    if !used(wanted) {
        return wanted.into();
    }
    // Room for the number within the 48 characters of an id.
    let base = wanted.get(..44).unwrap_or(wanted);
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !used(id))
        .unwrap_or_default()
}

/// Suggested times move to the solver grid; times of a user never do.
pub fn align(s: &mut Sensor, step_us: u32) {
    let step = step_us.max(1);
    let most = 1_000_000 / step;
    let near = |us: u32, low: u32| ((us + step / 2) / step).clamp(low.min(most), most) * step;
    s.period_us = near(s.period_us, 1);
    s.delay_us = near(s.delay_us, 0);
}

fn check_step(step_us: u32) -> Result<(), String> {
    if (1..=1_000_000).contains(&step_us) {
        Ok(())
    } else {
        Err("step_us must be in [1, 1000000]".into())
    }
}

fn index(world: &World, id: &str) -> Result<usize, String> {
    let found = world.sensors.iter().position(|s| s.id == id);
    found.ok_or_else(|| {
        let known: Vec<_> = world.sensors.iter().map(|s| s.id.as_str()).collect();
        format!("no sensor {id:?}, there are: {}", known.join(", "))
    })
}

/// Checks without the traffic, which can hold long recordings.
fn commit(
    world: &mut World,
    sensors: Vec<Sensor>,
    acc: Option<Acc>,
    step_us: u32,
) -> Result<(), String> {
    let next = World {
        sensors,
        acc,
        ..World::default()
    };
    next.validate(step_us)?;
    (world.sensors, world.acc) = (next.sensors, next.acc);
    Ok(())
}
