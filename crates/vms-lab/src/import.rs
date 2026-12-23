//! Read vms-traffic@1 recordings as prescribed, nonreactive traffic.

use crate::world::{MAX_TRAFFIC, Motion, Traffic, Waypoint, World};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, f64::consts::PI, fs::File, io::Read, path::Path};
use vms_vehicle::VehicleKind;

const CSV_LIMIT: usize = 32 * 1024 * 1024;
const JSON_LIMIT: usize = 1024 * 1024;
const MAX_DURATION_US: usize = 40_000_000;
const HEADER: &str =
    "time_s,actor_id,kind,x_m,y_m,z_m,yaw_rad,world_vx_mps,world_vy_mps,length_m,width_m,height_m";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: String,
    kind: String,
    format: String,
    csv: String,
    csv_sha256: String,
    rows: usize,
    step_us: usize,
    samples: usize,
    actors: usize,
    frame: String,
    reference: String,
    origin: Origin,
    source: Source,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Origin {
    x_m: f64,
    y_m: f64,
    z_m: f64,
    yaw_rad: f64,
}

#[derive(Deserialize)]
struct Source {
    tool: String,
    tool_version: String,
    data_origin: String,
}

impl Manifest {
    fn check(&self, csv_name: &str) -> Result<(), String> {
        if self.schema_version != "1.0"
            || self.kind != "traffic"
            || self.format != "vms-traffic@1"
            || self.frame != "world_x_forward_y_left_z_up"
            || self.reference != "box_bottom_center"
        {
            return Err("unsupported vms-traffic@1 metadata identity".into());
        }
        if self.csv != csv_name {
            return Err(format!("metadata csv must name its sibling {csv_name:?}"));
        }
        if self.csv_sha256.len() != 64
            || !self
                .csv_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("csv_sha256 must be 64 lowercase hexadecimal digits".into());
        }
        if !(10_000..=1_000_000).contains(&self.step_us)
            || !(2..=MAX_DURATION_US / self.step_us + 1).contains(&self.samples)
        {
            return Err(
                "expected step_us in 10000..=1000000, at least two samples and at most 40 s".into(),
            );
        }
        if !(1..=MAX_TRAFFIC).contains(&self.actors)
            || !(self.actors..=self.actors.saturating_mul(self.samples)).contains(&self.rows)
        {
            return Err("invalid vehicle or row count in traffic metadata".into());
        }
        let Origin {
            x_m,
            y_m,
            z_m,
            yaw_rad,
        } = self.origin;
        if ![x_m, y_m, z_m, yaw_rad].into_iter().all(f64::is_finite) {
            return Err("traffic origin must be finite".into());
        }
        let Source {
            tool,
            tool_version,
            data_origin,
        } = &self.source;
        if [tool, tool_version, data_origin]
            .into_iter()
            .any(|s| s.trim().is_empty())
        {
            return Err("traffic source fields must be nonempty strings".into());
        }
        Ok(())
    }
}

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let error = |e| format!("{}: {e}", path.display());
    let file = File::open(path).map_err(error)?;
    if !file.metadata().map_err(error)?.is_file() {
        return Err(format!("{}: expected a regular file", path.display()));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() > limit {
        return Err(format!("{} exceeds {limit} bytes", path.display()));
    }
    Ok(bytes)
}

/// Load either member of a same-stem CSV/JSON pair. The CSV already uses
/// world coordinates, so the recorded source origin is provenance only.
pub fn load_traffic(path: &Path) -> Result<Vec<Traffic>, String> {
    if !matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("csv" | "json")
    ) {
        return Err("choose a .csv or .json traffic file".into());
    }
    let csv = path.with_extension("csv");
    let json = path.with_extension("json");
    let csv_name = csv
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("the traffic filename must be UTF-8")?;
    let metadata = read_bounded(&json, JSON_LIMIT)?;
    let manifest: Manifest =
        serde_json::from_slice(&metadata).map_err(|e| format!("{}: {e}", json.display()))?;
    manifest.check(csv_name)?;
    let bytes = read_bounded(&csv, CSV_LIMIT)?;
    if format!("{:x}", Sha256::digest(&bytes)) != manifest.csv_sha256 {
        return Err("the CSV differs from csv_sha256".into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|e| format!("traffic CSV: {e}"))?;
    let traffic = parse_csv(text, &manifest)?;
    let world = World {
        traffic,
        ..World::default()
    };
    world
        .validate(manifest.step_us as u32)
        .map_err(|e| format!("recording cannot be replayed: {e}"))?;
    Ok(world.traffic)
}

fn number(cell: &str, name: &str) -> Result<f64, String> {
    cell.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| format!("{name} must be a finite number"))
}

struct Row<'a> {
    tick: usize,
    id: &'a str,
    kind: VehicleKind,
    size: [f64; 3],
    point: Waypoint,
}

impl<'a> Row<'a> {
    fn parse(line: &'a str, manifest: &Manifest) -> Result<Self, String> {
        let fields: Vec<_> = line.splitn(13, ',').collect();
        let &[t, id, kind, x, y, z, yaw, vx, vy, length, width, height] = fields.as_slice() else {
            return Err("expected 12 comma-separated cells".into());
        };
        if !(1..=64).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        {
            return Err("actor_id must match [a-zA-Z0-9_.-]{1,64}".into());
        }
        let kind = VehicleKind::ALL
            .into_iter()
            .find(|k| k.id() == kind)
            .ok_or_else(|| format!("unknown vehicle kind {kind:?}"))?;
        let time = number(t, "time_s")?;
        let tick = (time * 1e6 / manifest.step_us as f64).round();
        if !(0.0..manifest.samples as f64).contains(&tick) {
            return Err("time_s is outside the fixed sample grid".into());
        }
        let tick = tick as usize;
        let time_s = (tick * manifest.step_us) as f64 / 1e6;
        if (time - time_s).abs() > 1e-9 {
            return Err("time_s is off the fixed sample grid".into());
        }
        let yaw_rad = number(yaw, "yaw_rad")?;
        if yaw_rad <= -PI || yaw_rad > PI {
            return Err("yaw_rad must be in (-pi, pi]".into());
        }
        let size = [
            number(length, "length_m")?,
            number(width, "width_m")?,
            number(height, "height_m")?,
        ];
        if size.iter().any(|&x| x <= 0. || x > 30.) {
            return Err("vehicle dimensions must be in (0, 30] m".into());
        }
        let point = Waypoint {
            time_s,
            x_m: number(x, "x_m")?,
            y_m: number(y, "y_m")?,
            z_m: number(z, "z_m")?,
            yaw_rad,
            velocity_mps: Some([number(vx, "world_vx_mps")?, number(vy, "world_vy_mps")?]),
        };
        Ok(Self {
            tick,
            id,
            kind,
            size,
            point,
        })
    }
}

fn parse_csv(text: &str, manifest: &Manifest) -> Result<Vec<Traffic>, String> {
    let text = text
        .strip_suffix('\n')
        .ok_or("traffic CSV must end with LF")?;
    if text.chars().any(|c| c != '\n' && c.is_whitespace()) {
        return Err("traffic CSV does not allow whitespace in cells or CR line endings".into());
    }
    let mut lines = text.split('\n');
    if lines.next() != Some(HEADER) {
        return Err("unexpected traffic CSV header (expected UTF-8 with no BOM)".into());
    }
    let mut actors: BTreeMap<&str, (usize, Traffic)> = BTreeMap::new();
    let (mut previous, mut rows) = (None, 0);
    for (index, line) in lines.enumerate() {
        let at = |message: &str| format!("traffic CSV line {}: {message}", index + 2);
        if index >= manifest.rows {
            return Err(at("row count exceeds the metadata"));
        }
        let row = Row::parse(line, manifest).map_err(|e| at(&e))?;
        let key = (row.tick, row.id);
        if previous.is_some_and(|before| key <= before) {
            return Err(at(
                "rows must be ordered by tick then actor_id without duplicates",
            ));
        }
        previous = Some(key);
        let (last, actor) = actors.entry(row.id).or_insert_with(|| {
            (
                row.tick,
                Traffic {
                    id: row.id.into(),
                    kind: row.kind,
                    size_m: row.size,
                    motion: Motion::Trajectory { points: Vec::new() },
                },
            )
        });
        let Motion::Trajectory { points } = &mut actor.motion else {
            unreachable!("CSV rows always create a trajectory")
        };
        if !points.is_empty() && row.tick != *last + 1 {
            return Err(at("a vehicle reappeared after a missing tick"));
        }
        if actor.kind != row.kind || actor.size_m != row.size {
            return Err(at("vehicle kind or dimensions changed"));
        }
        *last = row.tick;
        points.push(row.point);
        if actors.len() > manifest.actors {
            return Err(at("vehicle count exceeds the metadata"));
        }
        rows += 1;
    }
    if rows != manifest.rows || actors.len() != manifest.actors {
        return Err("row or vehicle count differs from the metadata".into());
    }
    Ok(actors.into_values().map(|(_, actor)| actor).collect())
}
