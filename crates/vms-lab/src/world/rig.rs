//! Clocked execution beside the physics loop, on integer microseconds.

use super::sensing::{Detection, Draw, Mount, Solid, name_key};
use super::{AccOutput, Outline, Rules, World, traffic::Pose};
use crate::control::acc::{Controller, torques};
use serde::Serialize;
use std::collections::VecDeque;
use vms_vehicle::ports::Commands;
use vms_vehicle::{Params, State, idx};

/// True relation between the simulated car and one other vehicle. Distances
/// and speeds are along the heading of the simulated car.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TargetState {
    pub pose: Pose,
    /// Bumper distance ahead or behind; zero when side by side.
    pub gap_m: f64,
    pub ahead: bool,
    /// Lateral offset of its centre, positive left.
    pub lateral_m: f64,
    /// Its speed minus that of the simulated car.
    pub relative_speed_mps: f64,
    /// Ahead and overlapping the width of the simulated car.
    pub in_path: bool,
    /// Gap over approach speed, for an approached vehicle in the path.
    pub ttc_s: Option<f64>,
    /// The outlines intersect. No contact force follows.
    pub overlap: bool,
    /// Bit `i` is set while the last delivery of sensor `i` contains it.
    pub detected_by: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SensorOutput {
    /// Capture time of the last delivery; `None` before the first.
    pub captured_us: Option<u64>,
    /// Delivered at this tick.
    pub fresh: bool,
    pub detections: Vec<Detection>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Frame {
    pub time_us: u64,
    /// In the order of traffic, then static obstacles; `None` while a vehicle is absent.
    pub targets: Vec<Option<TargetState>>,
    /// In the order of `World::sensors`.
    pub sensors: Vec<SensorOutput>,
    pub acc: Option<AccOutput>,
}

#[derive(Clone, Debug)]
struct Capture {
    time_us: u64,
    detections: Vec<Detection>,
}

#[derive(Clone, Debug)]
struct Channel {
    mount: Mount,
    key: u64,
    in_flight: VecDeque<Capture>,
}

/// Runtime state of a [`World`]. Create a new one for each run.
#[derive(Clone, Debug)]
pub struct Rig {
    world: World,
    rules: Rules,
    params: Params,
    car: Outline,
    step_us: u32,
    next_us: u64,
    channels: Vec<Channel>,
    target_keys: Vec<u64>,
    solids: Vec<Option<Solid>>,
    fixed: Vec<(Pose, [f64; 3], Solid)>,
    /// Index of the followed sensor, and the controller.
    acc: Option<(usize, Controller)>,
    /// Reused detection buffers.
    spare: Vec<Vec<Detection>>,
    frame: Frame,
}

impl Rig {
    pub fn new(world: &World, params: &Params, step_us: u32) -> Result<Self, String> {
        world.validate(step_us)?;
        let acc = world.acc.as_ref().and_then(|acc| {
            let sensor = world.sensors.iter().position(|s| s.id == acc.sensor)?;
            Some((sensor, Controller::default()))
        });
        Ok(Self {
            car: Outline::of(params),
            params: *params,
            step_us,
            next_us: 0,
            channels: world
                .sensors
                .iter()
                .map(|s| Channel {
                    mount: Mount::new(s, params),
                    key: name_key(&s.id),
                    in_flight: VecDeque::new(),
                })
                .collect(),
            target_keys: world.traffic.iter().map(|t| name_key(&t.id)).collect(),
            solids: Vec::with_capacity(world.traffic.len()),
            fixed: Vec::new(),
            acc,
            spare: Vec::new(),
            frame: Frame {
                sensors: vec![SensorOutput::default(); world.sensors.len()],
                ..Default::default()
            },
            world: world.clone(),
            rules: Rules::Current,
        })
    }

    pub(crate) fn with_rules(mut self, rules: Rules) -> Self {
        self.rules = rules;
        self
    }

    /// Obstacles keep stable indices even while a traffic target is absent.
    pub(crate) fn with_obstacles(mut self, obstacles: &[crate::map::Obstacle]) -> Self {
        for obstacle in obstacles {
            let [x_m, y_m] = obstacle.position_m;
            let pose = Pose {
                x_m,
                y_m,
                yaw_rad: obstacle.yaw_deg.to_radians(),
                ..Pose::default()
            };
            self.target_keys
                .push(name_key(&format!("map/{}", obstacle.id)));
            self.fixed
                .push((pose, obstacle.size_m, Solid::new(obstacle.size_m, &pose)));
        }
        self
    }

    /// Evaluate one tick with the state at `time_us`. Call it for every tick,
    /// starting at zero, before advancing the physics.
    pub fn step(&mut self, time_us: u64, state: &State) -> Result<&Frame, String> {
        if time_us != self.next_us {
            return Err(format!(
                "world expected time {} us, got {time_us} us",
                self.next_us
            ));
        }
        vms_vehicle::check_state(state)?;
        self.next_us += u64::from(self.step_us);
        self.frame.time_us = time_us;

        let time_s = time_us as f64 * 1e-6;
        self.solids.clear();
        self.frame.targets.clear();
        for vehicle in &self.world.traffic {
            let pose = vehicle.pose_by(self.rules, time_s, &self.car);
            self.solids
                .push(pose.map(|p| Solid::new(vehicle.size_m, &p)));
            self.frame
                .targets
                .push(pose.map(|p| relate(&self.car, state, p, vehicle.size_m)));
        }

        for &(pose, size, solid) in &self.fixed {
            self.solids.push(Some(solid));
            self.frame
                .targets
                .push(Some(relate(&self.car, state, pose, size)));
        }
        for (i, sensor) in self.world.sensors.iter().enumerate() {
            let channel = &mut self.channels[i];
            let period = u64::from(sensor.period_us);
            if time_us.is_multiple_of(period) {
                let mut detections = self.spare.pop().unwrap_or_default();
                channel
                    .mount
                    .look(sensor, state, &self.solids, &mut detections);
                detections.retain_mut(|d| {
                    let target = self.target_keys[d.target];
                    let draw = Draw::new(self.world.seed, channel.key, target, time_us / period);
                    match draw.disturb(&sensor.noise, d.measurement) {
                        Some(m) => {
                            d.measurement = m;
                            true
                        }
                        None => false,
                    }
                });
                channel.in_flight.push_back(Capture {
                    time_us,
                    detections,
                });
            }
            let output = &mut self.frame.sensors[i];
            output.fresh = channel
                .in_flight
                .front()
                .is_some_and(|c| c.time_us + u64::from(sensor.delay_us) <= time_us);
            if output.fresh
                && let Some(capture) = channel.in_flight.pop_front()
            {
                output.captured_us = Some(capture.time_us);
                let mut old = std::mem::replace(&mut output.detections, capture.detections);
                old.clear();
                self.spare.push(old);
            }
            for d in &output.detections {
                if let Some(target) = &mut self.frame.targets[d.target] {
                    target.detected_by |= 1 << i;
                }
            }
        }

        if let (Some((sensor, controller)), Some(acc)) = (&mut self.acc, &self.world.acc) {
            let output = &self.frame.sensors[*sensor];
            if output.fresh
                && let Some(captured_us) = output.captured_us
            {
                controller.receive(
                    captured_us,
                    output.detections.iter().map(|d| d.measurement),
                    &self.channels[*sensor].mount,
                    &self.car,
                    [state[idx::VX], state[idx::R]],
                );
            }
            if time_us.is_multiple_of(u64::from(acc.period_us)) {
                controller.update(acc, time_us, state[idx::VX]);
            }
            self.frame.acc = Some(controller.output);
        }
        Ok(&self.frame)
    }

    /// Result of the last [`Rig::step`].
    pub fn frame(&self) -> &Frame {
        &self.frame
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// True when [`Rig::commands`] replaces the drive torque.
    pub fn controls_speed(&self) -> bool {
        self.acc.is_some()
    }

    /// Commands to hold until the next tick. Without an ACC this is `base`.
    pub fn commands(&self, base: Commands, state: &State) -> Commands {
        match &self.acc {
            Some((_, c)) => torques(c.output.accel_mps2, base, &self.params, state),
            None => base,
        }
    }
}

fn relate(car: &Outline, state: &State, pose: Pose, size: [f64; 3]) -> TargetState {
    let (sin, cos) = state[idx::YAW].sin_cos();
    let (dx, dy) = (pose.x_m - state[idx::X], pose.y_m - state[idx::Y]);
    let (x, y) = (cos * dx + sin * dy, cos * dy - sin * dx);
    let (st, ct) = (pose.yaw_rad - state[idx::YAW]).sin_cos();
    let (half_l, half_w) = (0.5 * size[0], 0.5 * size[1]);
    // Half extents of its outline along the axes of the simulated car.
    let along = half_l * ct.abs() + half_w * st.abs();
    let across = half_l * st.abs() + half_w * ct.abs();
    let half_width = 0.5 * car.width_m;
    let (front, rear) = (x - along - car.front_m, car.rear_m - (x + along));
    let (middle, half_length) = (
        0.5 * (car.front_m + car.rear_m),
        0.5 * (car.front_m - car.rear_m),
    );
    let beside = y.abs() < across + half_width;
    // Separating axes of the other vehicle complete the outline test.
    let (rx, ry) = (x - middle, y);
    let overlap = front < 0.
        && rear < 0.
        && beside
        && (ct * rx + st * ry).abs() < half_l + half_length * ct.abs() + half_width * st.abs()
        && (ct * ry - st * rx).abs() < half_w + half_length * st.abs() + half_width * ct.abs();
    let relative = cos * pose.vx_mps + sin * pose.vy_mps - state[idx::VX];
    let ahead = x > middle;
    let gap = front.max(rear).max(0.);
    let in_path = ahead && beside;
    let ttc_s = if overlap {
        Some(0.)
    } else {
        (in_path && relative < -0.01).then(|| gap / -relative)
    };
    TargetState {
        pose,
        gap_m: gap,
        ahead,
        lateral_m: y,
        relative_speed_mps: relative,
        in_path,
        ttc_s,
        overlap,
        detected_by: 0,
    }
}
