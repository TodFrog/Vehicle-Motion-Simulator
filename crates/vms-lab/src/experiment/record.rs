use super::*;
use crate::world::{self, AccOutput};
use serde::{Serializer, ser::SerializeStruct};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct SensorFrame {
    pub captured_us: Option<u64>,
    pub fresh: bool,
    /// Last delivered object list. Held frames share the last allocation.
    pub detections: Arc<[Detection]>,
}

impl Serialize for SensorFrame {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut row = s.serialize_struct("SensorFrame", 2 + usize::from(self.fresh))?;
        row.serialize_field("captured_us", &self.captured_us)?;
        row.serialize_field("fresh", &self.fresh)?;
        if self.fresh {
            row.serialize_field("detections", &*self.detections)?;
        }
        row.end()
    }
}

fn serialize_commands<S: Serializer>(c: &Commands, s: S) -> Result<S::Ok, S::Error> {
    let mut row = s.serialize_struct("Commands", 3)?;
    row.serialize_field("steer_rad", &c.steer_rad)?;
    row.serialize_field("drive_nm", &c.drive_nm)?;
    row.serialize_field("brake_nm", &c.brake_nm)?;
    row.end()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub time_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking: Option<Tracking>,
    /// First four in traffic then map obstacle order. Measurements use original indices.
    pub targets: Vec<Option<TargetState>>,
    pub sensors: Vec<SensorFrame>,
    /// Latest controller output, possibly newer than the applied command.
    pub acc: Option<AccOutput>,
    #[serde(serialize_with = "serialize_commands")]
    pub commands: Commands,
    pub computed: bool,
    /// Source tick of the applied command, absent only during initial delay.
    pub applied_from_us: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub computations: u32,
    pub applications: u32,
    pub deadline_misses: u32,
    pub deliveries: u32,
    pub detections: u32,
    pub overlap_ticks: u32,
    pub min_gap_m: Option<f64>,
    pub min_ttc_s: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_obstacle_overlap_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_obstacle_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_abs_offset_m: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_road_departure_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route_end_us: Option<u64>,
}

impl Stats {
    pub(super) fn record(
        &mut self,
        raw: &world::Frame,
        previous: Option<&Frame>,
        commands: Commands,
        computed: bool,
        applied_from_us: Option<u64>,
    ) -> Frame {
        let mut overlap = false;
        for t in raw.targets.iter().flatten() {
            overlap |= t.overlap;
            if t.in_path {
                self.min_gap_m = Some(self.min_gap_m.map_or(t.gap_m, |v| v.min(t.gap_m)));
            }
            if let Some(ttc) = t.ttc_s {
                self.min_ttc_s = Some(self.min_ttc_s.map_or(ttc, |v| v.min(ttc)));
            }
        }
        self.overlap_ticks += u32::from(overlap);
        let sensors = raw
            .sensors
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let detections = if s.fresh {
                    self.deliveries += 1;
                    self.detections += s.detections.len() as u32;
                    Arc::from(s.detections.as_slice())
                } else {
                    previous.map_or_else(Arc::default, |p| p.sensors[i].detections.clone())
                };
                SensorFrame {
                    captured_us: s.captured_us,
                    fresh: s.fresh,
                    detections,
                }
            })
            .collect();
        Frame {
            time_us: raw.time_us,
            tracking: None,
            targets: raw.targets[..raw.targets.len().min(MAX_TARGETS_SHOWN)].to_vec(),
            sensors,
            acc: raw.acc,
            commands,
            computed,
            applied_from_us,
        }
    }
}

/// Host measurements are diagnostics. They never affect simulated deadlines.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Timing {
    pub elapsed_s: f64,
    pub solver_s: f64,
    pub solver_s_per_sim_s: f64,
    pub total_s_per_sim_s: f64,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub(crate) input_hash: String,
    pub samples: Vec<Sample>,
    pub frames: Vec<Frame>,
    pub stats: Stats,
    pub refinement_limited: bool,
    pub warnings: Vec<Warning>,
    pub timing: Timing,
}

/// Bind the result to both the ordinary case and the exact lab settings.
impl Outcome {
    pub(crate) fn hash_inputs(case: &Case, lab: &Lab) -> Result<String, String> {
        Self::hash_inputs_for(case, lab, vms_runner::APP_VERSION)
    }

    pub(crate) fn hash_inputs_for(case: &Case, lab: &Lab, version: &str) -> Result<String, String> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(case.hash_for(version));
        serde_json::to_writer(&mut hash, lab).map_err(|e| e.to_string())?;
        Ok(format!("{:x}", hash.finalize()))
    }
}
