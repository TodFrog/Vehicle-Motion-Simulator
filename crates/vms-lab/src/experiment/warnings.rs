//! What a finished run should be told about.

use super::{Lab, MAX_TARGETS_SHOWN, Stats};
use crate::control::path::Follower;
use serde::{Serialize, Serializer};
use std::fmt;

/// Runs store the text of [`Display`](fmt::Display), and restoring a run
/// compares it. With a changed text, earlier runs could not be restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// On this many computations.
    DeadlineMissed(u32),
    /// The delay of the controller is longer than the run.
    NoCommand,
    /// Frames hold the first [`MAX_TARGETS_SHOWN`] vehicles and obstacles.
    TargetsCut,
    /// As `TargetsCut` in a run without a map.
    TrafficCut,
    NoSensorReport,
    LeftRoad,
    PassedRoadEnd,
    HitObstacle,
    HitVehicle,
    /// The solver could not divide a step any further.
    RefinementLimit,
    /// The route asked for more than the steering limit at this speed.
    SteeringLimited,
    /// The point to steer at was behind the rear axle.
    RouteBehind,
    /// The car passed the end of the route beside the road.
    MissedRoadEnd,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::DeadlineMissed(count) => {
                return write!(
                    f,
                    "ECU delay exceeded the simulated deadline on {count} computations"
                );
            }
            Self::NoCommand => "No command arrived before the end of the experiment",
            Self::TargetsCut => {
                return write!(
                    f,
                    "Showing the first {MAX_TARGETS_SHOWN} targets in traffic then obstacle order. All targets are sensed and included in statistics."
                );
            }
            Self::TrafficCut => {
                return write!(
                    f,
                    "Showing the first {MAX_TARGETS_SHOWN} traffic targets; sensors and statistics cover all targets"
                );
            }
            Self::NoSensorReport => "No sensor reports arrived during the experiment",
            Self::LeftRoad => "The vehicle centre left the selected road width",
            Self::PassedRoadEnd => {
                "Passed the final road cross-section. Steering commands ramp toward zero and longitudinal commands continue."
            }
            Self::HitObstacle => {
                "Vehicle and obstacle outlines overlapped. No impact forces are applied."
            }
            Self::HitVehicle => "Vehicle outlines overlapped; no collision force is modeled",
            Self::RefinementLimit => "The numerical refinement limit was reached",
            Self::SteeringLimited => {
                "Route steering target limited by angle or speed. No automatic speed reduction for bends."
            }
            Self::RouteBehind => {
                "Route target behind the rear axle. Tracking may fail on tight turns or after departure."
            }
            Self::MissedRoadEnd => "Crossed the end plane outside the selected road width.",
        };
        f.write_str(text)
    }
}

impl Serialize for Warning {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// All warnings of a run, in the order in which it stores them.
pub(super) fn collect(
    lab: &Lab,
    stats: &Stats,
    refinement_limited: bool,
    follower: Option<&Follower>,
) -> Vec<Warning> {
    let cut = lab.target_count() > MAX_TARGETS_SHOWN;
    let hit_obstacle = stats.first_obstacle_overlap_us.is_some();
    let route = |has: fn(&Follower) -> bool| follower.is_some_and(has);
    [
        (
            stats.deadline_misses > 0,
            Warning::DeadlineMissed(stats.deadline_misses),
        ),
        (stats.applications == 0, Warning::NoCommand),
        (cut && lab.map.is_some(), Warning::TargetsCut),
        (cut && lab.map.is_none(), Warning::TrafficCut),
        (
            !lab.world.sensors.is_empty() && stats.deliveries == 0,
            Warning::NoSensorReport,
        ),
        (stats.first_road_departure_us.is_some(), Warning::LeftRoad),
        (stats.route_end_us.is_some(), Warning::PassedRoadEnd),
        (hit_obstacle, Warning::HitObstacle),
        (
            !hit_obstacle && stats.overlap_ticks > 0,
            Warning::HitVehicle,
        ),
        (refinement_limited, Warning::RefinementLimit),
        (
            route(|path| path.envelope_limited),
            Warning::SteeringLimited,
        ),
        (route(|path| path.behind), Warning::RouteBehind),
        (route(|path| path.off_end), Warning::MissedRoadEnd),
    ]
    .into_iter()
    .filter_map(|(applies, warning)| applies.then_some(warning))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written down again on purpose: these texts are in stored runs.
    #[test]
    fn the_stored_texts_stay() {
        for (warning, text) in [
            (
                Warning::DeadlineMissed(3),
                "ECU delay exceeded the simulated deadline on 3 computations",
            ),
            (
                Warning::NoCommand,
                "No command arrived before the end of the experiment",
            ),
            (
                Warning::TargetsCut,
                "Showing the first 4 targets in traffic then obstacle order. All targets are sensed and included in statistics.",
            ),
            (
                Warning::TrafficCut,
                "Showing the first 4 traffic targets; sensors and statistics cover all targets",
            ),
            (
                Warning::NoSensorReport,
                "No sensor reports arrived during the experiment",
            ),
            (
                Warning::LeftRoad,
                "The vehicle centre left the selected road width",
            ),
            (
                Warning::PassedRoadEnd,
                "Passed the final road cross-section. Steering commands ramp toward zero and longitudinal commands continue.",
            ),
            (
                Warning::HitObstacle,
                "Vehicle and obstacle outlines overlapped. No impact forces are applied.",
            ),
            (
                Warning::HitVehicle,
                "Vehicle outlines overlapped; no collision force is modeled",
            ),
            (
                Warning::RefinementLimit,
                "The numerical refinement limit was reached",
            ),
            (
                Warning::SteeringLimited,
                "Route steering target limited by angle or speed. No automatic speed reduction for bends.",
            ),
            (
                Warning::RouteBehind,
                "Route target behind the rear axle. Tracking may fail on tight turns or after departure.",
            ),
            (
                Warning::MissedRoadEnd,
                "Crossed the end plane outside the selected road width.",
            ),
        ] {
            assert_eq!(serde_json::json!(warning), text);
        }
    }
}
