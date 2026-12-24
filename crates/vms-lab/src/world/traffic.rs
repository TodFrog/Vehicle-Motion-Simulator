//! Prescribed motion of other vehicles on a flat road. They never react.

use super::{MAX_WAYPOINTS, Outline, check::within};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};
use vms_vehicle::VehicleKind;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Traffic {
    /// Name from the scenario or recording, 1 to 64 printable characters.
    pub id: String,
    /// Shape to draw. The sensors use only `size_m`.
    #[serde(default = "sedan")]
    pub kind: VehicleKind,
    /// Length, width and height of the outer box.
    pub size_m: [f64; 3],
    pub motion: Motion,
}

const fn sedan() -> VehicleKind {
    VehicleKind::Sedan
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Motion {
    /// Along global x, the initial heading of the simulated car.
    Drive {
        /// From its front bumper to the rear bumper of this vehicle at time
        /// zero. Negative values start beside or behind it.
        gap_m: f64,
        /// Centre line, positive left.
        lateral_m: f64,
        speed_kmh: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        brake: Option<Brake>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lane_change: Option<LaneChange>,
    },
    /// Recorded poses. The vehicle exists only between the first and the last.
    Trajectory { points: Vec<Waypoint> },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brake {
    pub start_s: f64,
    /// Positive magnitude, constant until the final speed.
    pub decel_mps2: f64,
    pub final_speed_kmh: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneChange {
    pub start_s: f64,
    pub duration_s: f64,
    /// Final centre line.
    pub lateral_m: f64,
}

/// How the other vehicles move. Runs saved by 0.5.0 and 0.6.0 can hold two
/// rounding errors that have been corrected since. Only the early rules repeat
/// such a run exactly, and nothing but restoring it should use them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rules {
    #[default]
    Current,
    Early,
}

/// Centre of the bottom face of the outer box. The simulated car starts with
/// its centre of gravity above the origin, heading along x, and z is zero on
/// its road.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waypoint {
    pub time_s: f64,
    pub x_m: f64,
    pub y_m: f64,
    #[serde(default)]
    pub z_m: f64,
    pub yaw_rad: f64,
    /// Recorded global vx and vy. Omit to derive them from the positions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity_mps: Option<[f64; 2]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Pose {
    /// Global centre of the bottom face.
    pub x_m: f64,
    pub y_m: f64,
    pub z_m: f64,
    pub yaw_rad: f64,
    /// Global velocity.
    pub vx_mps: f64,
    pub vy_mps: f64,
}

impl Traffic {
    fn drive(
        id: &str,
        [gap_m, lateral_m, speed_kmh]: [f64; 3],
        brake: Option<Brake>,
        lane_change: Option<LaneChange>,
    ) -> Self {
        let size = VehicleKind::Sedan.size();
        Self {
            id: id.into(),
            kind: VehicleKind::Sedan,
            size_m: [size.length_m, size.width_m, size.height_m],
            motion: Motion::Drive {
                gap_m,
                lateral_m,
                speed_kmh,
                brake,
                lane_change,
            },
        }
    }

    /// Sedan ahead in the same lane at a constant speed.
    pub fn leading(id: &str, gap_m: f64, speed_kmh: f64) -> Self {
        Self::drive(id, [gap_m, 0., speed_kmh], None, None)
    }

    /// Leading sedan that brakes.
    pub fn braking(id: &str, gap_m: f64, speed_kmh: f64, brake: Brake) -> Self {
        Self::drive(id, [gap_m, 0., speed_kmh], Some(brake), None)
    }

    /// Sedan entering the lane of the simulated car from `from_m`.
    pub fn cut_in(
        id: &str,
        gap_m: f64,
        from_m: f64,
        speed_kmh: f64,
        start_s: f64,
        duration_s: f64,
    ) -> Self {
        let change = LaneChange {
            start_s,
            duration_s,
            lateral_m: 0.,
        };
        Self::drive(id, [gap_m, from_m, speed_kmh], None, Some(change))
    }

    pub(super) fn check(&self, at: &str) -> Result<(), String> {
        for (i, (low, high)) in [(0.3, 30.), (0.2, 5.), (0.3, 5.)].into_iter().enumerate() {
            within(format_args!("{at}/size_m/{i}"), self.size_m[i], low, high)?;
        }
        let at = format!("{at}/motion");
        match &self.motion {
            Motion::Drive {
                gap_m,
                lateral_m,
                speed_kmh,
                brake,
                lane_change,
            } => {
                within(format_args!("{at}/gap_m"), *gap_m, -500., 1_000.)?;
                within(format_args!("{at}/lateral_m"), *lateral_m, -50., 50.)?;
                within(format_args!("{at}/speed_kmh"), *speed_kmh, 0., 300.)?;
                if let Some(b) = brake {
                    within(format_args!("{at}/brake/start_s"), b.start_s, 0., 1e5)?;
                    within(
                        format_args!("{at}/brake/decel_mps2"),
                        b.decel_mps2,
                        0.01,
                        12.,
                    )?;
                    let name = format_args!("{at}/brake/final_speed_kmh");
                    within(name, b.final_speed_kmh, 0., *speed_kmh)?;
                }
                if let Some(c) = lane_change {
                    within(format_args!("{at}/lane_change/start_s"), c.start_s, 0., 1e5)?;
                    let name = format_args!("{at}/lane_change/duration_s");
                    within(name, c.duration_s, 0.5, 60.)?;
                    within(
                        format_args!("{at}/lane_change/lateral_m"),
                        c.lateral_m,
                        -50.,
                        50.,
                    )?;
                    // The speed never rises, so the end is the slowest point.
                    let end = c.start_s + c.duration_s;
                    let (_, slowest) = travel(Rules::Current, speed_kmh / 3.6, brake.as_ref(), end);
                    let lateral = 1.875 * (c.lateral_m - lateral_m).abs() / c.duration_s;
                    if lateral > 0.35 * slowest {
                        return Err(format!(
                            "{at}/lane_change is too quick for the vehicle speed: raise duration_s or speed_kmh"
                        ));
                    }
                }
            }
            Motion::Trajectory { points } => {
                if !(2..=MAX_WAYPOINTS).contains(&points.len()) {
                    return Err(format!("{at}/points needs 2 to {MAX_WAYPOINTS} entries"));
                }
                for (i, p) in points.iter().enumerate() {
                    for (name, value, low, high) in [
                        ("time_s", p.time_s, 0., 1e5),
                        ("x_m", p.x_m, -1e6, 1e6),
                        ("y_m", p.y_m, -1e6, 1e6),
                        ("z_m", p.z_m, -1e3, 1e3),
                        (
                            "velocity_mps/0",
                            p.velocity_mps.map_or(0., |v| v[0]),
                            -150.,
                            150.,
                        ),
                        (
                            "velocity_mps/1",
                            p.velocity_mps.map_or(0., |v| v[1]),
                            -150.,
                            150.,
                        ),
                        ("yaw_rad", p.yaw_rad, -1e4, 1e4),
                    ] {
                        within(format_args!("{at}/points/{i}/{name}"), value, low, high)?;
                    }
                }
                for (i, pair) in points.windows(2).enumerate() {
                    let dt = pair[1].time_s - pair[0].time_s;
                    if dt < 1e-4 {
                        return Err(format!(
                            "{at}/points/{}/time_s must increase by at least 0.0001 s",
                            i + 1
                        ));
                    }
                    let distance = (pair[1].x_m - pair[0].x_m).hypot(pair[1].y_m - pair[0].y_m);
                    if distance > 150. * dt {
                        return Err(format!(
                            "{at}/points/{} implies more than 150 m/s: check the units",
                            i + 1
                        ));
                    }
                    if let [Some(v), Some(w)] = [pair[0].velocity_mps, pair[1].velocity_mps] {
                        let x = pair[1].x_m - pair[0].x_m - 0.5 * dt * (v[0] + w[0]);
                        let y = pair[1].y_m - pair[0].y_m - 0.5 * dt * (v[1] + w[1]);
                        if x.hypot(y) > 0.5 + 0.1 * distance {
                            return Err(format!(
                                "{at}/points/{}/velocity_mps disagrees with the positions: use global axes and m/s",
                                i + 1
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Pose at a time, or `None` outside a recorded trajectory.
    pub fn pose(&self, time_s: f64, car: &Outline) -> Option<Pose> {
        self.pose_by(Rules::Current, time_s, car)
    }

    pub(super) fn pose_by(&self, rules: Rules, time_s: f64, car: &Outline) -> Option<Pose> {
        match &self.motion {
            Motion::Drive {
                gap_m,
                lateral_m,
                speed_kmh,
                brake,
                lane_change,
            } => {
                let (distance, vx) = travel(rules, speed_kmh / 3.6, brake.as_ref(), time_s);
                let (y, vy) = lane_change.map_or((*lateral_m, 0.), |c| {
                    let u = ((time_s - c.start_s) / c.duration_s).clamp(0., 1.);
                    let change = c.lateral_m - lateral_m;
                    (
                        lateral_m + change * u * u * u * (10. + u * (6. * u - 15.)),
                        change * 30. * (u * (1. - u)).powi(2) / c.duration_s,
                    )
                });
                Some(Pose {
                    x_m: car.front_m + gap_m + 0.5 * self.size_m[0] + distance,
                    y_m: y,
                    z_m: 0.,
                    yaw_rad: vy.atan2(vx),
                    vx_mps: vx,
                    vy_mps: vy,
                })
            }
            Motion::Trajectory { points } => interpolate(rules, points, time_s),
        }
    }
}

/// Distance and speed with at most one constant deceleration.
fn travel(rules: Rules, speed: f64, brake: Option<&Brake>, time_s: f64) -> (f64, f64) {
    let Some(b) = brake else {
        return (speed * time_s, speed);
    };
    let last = b.final_speed_kmh / 3.6;
    let since = (time_s - b.start_s).max(0.);
    let braking = since.min((speed - last) / b.decel_mps2);
    let mut now = speed - b.decel_mps2 * braking;
    if rules == Rules::Current {
        // Rounding can leave a speed just below zero, which is a car that has
        // turned around.
        now = now.max(0.);
    }
    let distance =
        speed * time_s.min(b.start_s) + 0.5 * (speed + now) * braking + last * (since - braking);
    (distance, now)
}

/// Cubic Hermite with recorded node velocities, or those from the neighbouring
/// points, so the velocity is continuous and the exact derivative of the position.
fn interpolate(rules: Rules, points: &[Waypoint], mut time_s: f64) -> Option<Pose> {
    let (first, last) = (points.first()?, points.last()?);
    if rules == Rules::Current && (first.time_s - 1e-9..first.time_s).contains(&time_s) {
        // The same instant, counted in microseconds and rounded differently.
        time_s = first.time_s;
    }
    if !(first.time_s..=last.time_s).contains(&time_s) {
        return None;
    }
    let i = points
        .partition_point(|p| p.time_s <= time_s)
        .clamp(1, points.len() - 1);
    let velocity = |k: usize| {
        if let Some(v) = points[k].velocity_mps {
            return v;
        }
        let (a, b) = (
            &points[k.saturating_sub(1)],
            &points[(k + 1).min(points.len() - 1)],
        );
        let dt = b.time_s - a.time_s;
        [(b.x_m - a.x_m) / dt, (b.y_m - a.y_m) / dt]
    };
    let (a, b) = (&points[i - 1], &points[i]);
    let (va, vb) = (velocity(i - 1), velocity(i));
    let dt = b.time_s - a.time_s;
    let u = (time_s - a.time_s) / dt;
    let axis = |p: f64, q: f64, vp: f64, vq: f64| {
        let d = q - p;
        let (c2, c3) = (3. * d - dt * (2. * vp + vq), dt * (vp + vq) - 2. * d);
        (
            p + u * (dt * vp + u * (c2 + u * c3)),
            vp + u * (2. * c2 + 3. * u * c3) / dt,
        )
    };
    let (x_m, vx_mps) = axis(a.x_m, b.x_m, va[0], vb[0]);
    let (y_m, vy_mps) = axis(a.y_m, b.y_m, va[1], vb[1]);
    // Shortest turn, so recordings wrapped at pi do not spin the vehicle.
    let turn = (b.yaw_rad - a.yaw_rad + PI).rem_euclid(TAU) - PI;
    Some(Pose {
        x_m,
        y_m,
        z_m: a.z_m + u * (b.z_m - a.z_m),
        yaw_rad: a.yaw_rad + u * turn,
        vx_mps,
        vy_mps,
    })
}
