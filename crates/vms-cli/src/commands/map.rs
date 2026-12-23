//! Offline map interchange. Outputs are always new files or JSON on stdout.
use crate::{io, reply};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vms_lab::map::{MAX_OSM_BYTES, Map as RoadMap, Obstacle, ObstacleKind, Origin, import_osm};
use vms_runner::{self as vms, Error, Result};

#[derive(Args)]
struct Output {
    /// New JSON file. With - or without --out, print the map itself.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
struct XY {
    /// Metres forward.
    #[arg(long, allow_negative_numbers = true)]
    x: f64,
    /// Metres left.
    #[arg(long, allow_negative_numbers = true)]
    y: f64,
}

/// Build, inspect or edit local road and obstacle maps.
#[derive(Args)]
pub(crate) struct Map {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build a synthetic junction with a bend and two obstacles.
    Sample(Output),
    /// Read local OSM XML or Overpass JSON. Default origin follows the first road.
    Import {
        osm: PathBuf,
        /// WGS84 latitude in degrees. Requires --lon.
        #[arg(long, requires = "lon", allow_negative_numbers = true)]
        lat: Option<f64>,
        /// WGS84 longitude in degrees. Requires --lat.
        #[arg(long, requires = "lat", allow_negative_numbers = true)]
        lon: Option<f64>,
        /// Clockwise from true north. Defaults to 0 for a supplied origin.
        #[arg(long,requires_all=["lat","lon"],allow_negative_numbers=true)]
        heading_deg: Option<f64>,
        #[command(flatten)]
        output: Output,
    },
    /// Validate a map and list road IDs, positions, lengths and import counts.
    Inspect { map: PathBuf },
    /// Put the local origin at a road point, with +x along the road.
    Align {
        map: PathBuf,
        #[arg(long)]
        road: String,
        /// One-based point index. Default is first (last with --reverse).
        #[arg(long)]
        point: Option<usize>,
        #[arg(long)]
        reverse: bool,
        #[command(flatten)]
        output: Output,
    },
    /// Project WGS84 latitude and longitude to local metres.
    ToLocal {
        map: PathBuf,
        #[arg(long, allow_negative_numbers = true)]
        lat: f64,
        #[arg(long, allow_negative_numbers = true)]
        lon: f64,
    },
    /// Convert local metres to WGS84 latitude and longitude.
    ToGeo {
        map: PathBuf,
        #[command(flatten)]
        position: XY,
    },
    /// Place a stationary obstacle. Omitted dimensions use the kind's defaults.
    AddObstacle {
        map: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long,value_parser=["box","cone","barrier","car","pedestrian"])]
        kind: String,
        #[command(flatten)]
        position: XY,
        /// Counterclockwise from +x.
        #[arg(long, default_value = "0", allow_negative_numbers = true)]
        yaw_deg: f64,
        #[arg(long)]
        length_m: Option<f64>,
        #[arg(long)]
        width_m: Option<f64>,
        #[arg(long)]
        height_m: Option<f64>,
        #[command(flatten)]
        output: Output,
    },
    /// Remove one stationary obstacle by its exact ID.
    RemoveObstacle {
        map: PathBuf,
        #[arg(long)]
        id: String,
        #[command(flatten)]
        output: Output,
    },
}

fn invalid(e: impl ToString) -> Error {
    Error::new(2, "INVALID_INPUT", "map", e)
}

fn bytes(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let data = io::read(path, limit)?;
    if data.iter().all(u8::is_ascii_whitespace) {
        return Err(invalid("Empty map input").at(path.display()));
    }
    Ok(data)
}

pub(super) fn read(path: &Path) -> Result<RoadMap> {
    let data = bytes(path, vms::DATA_LIMIT)?;
    let m: RoadMap = serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
        .map_err(|e| invalid(e).at(path.display()))?;
    m.validate().map_err(|e| invalid(e).at(path.display()))?;
    Ok(m)
}

fn summary(m: &RoadMap) -> Value {
    json!({"roads":m.roads.len(),"points":m.roads.iter().map(|r|r.centerline.len()).sum::<usize>(),"obstacles":m.obstacles.len(),"origin":m.origin,"osm":m.osm})
}

fn save(m: RoadMap, out: Output) -> Result<Value> {
    m.validate().map_err(invalid)?;
    let internal = |e| reply::internal("map", e);
    let Some(path) = io::new_file(out.out) else {
        return serde_json::to_value(m).map_err(internal);
    };
    let data = serde_json::to_vec_pretty(&m).map_err(internal)?;
    if data.len() as u64 > vms::DATA_LIMIT {
        return Err(invalid("Encoded map exceeds the map file limit"));
    }
    vms::write_new(&path, &data)?;
    Ok(reply::body(
        "map",
        json!({"status":"created","file":path.display().to_string(),"sha256":vms::digest(&data),"summary":summary(&m)}),
    ))
}

fn reference(path: &Path) -> Result<Origin> {
    read(path)?
        .origin
        .ok_or_else(|| invalid("Map has no WGS84 origin").at(path.display()))
}

impl Map {
    pub(super) fn run(self, _: &Path) -> Result<Value> {
        match self.command {
            Command::Sample(output) => save(RoadMap::sample(), output),
            Command::Import {
                osm,
                lat,
                lon,
                heading_deg,
                output,
            } => {
                let origin = lat.zip(lon).map(|(lat_deg, lon_deg)| Origin {
                    lat_deg,
                    lon_deg,
                    heading_deg: heading_deg.unwrap_or_default(),
                });
                let m = import_osm(&bytes(&osm, MAX_OSM_BYTES as u64)?, origin)
                    .map_err(|e| invalid(e).at(osm.display()))?;
                save(m, output)
            }
            Command::Inspect { map } => {
                let m = read(&map)?;
                let roads=m.roads.iter().map(|r|{
                let length=r.centerline.windows(2).map(|w|(w[1][0]-w[0][0]).hypot(w[1][1]-w[0][1])).sum::<f64>();
                json!({"id":r.id,"name":r.name,"points":r.centerline.len(),"start_m":r.centerline.first(),"end_m":r.centerline.last(),"length_m":length,"width_m":r.width_m,"lanes":r.lanes,"one_way":r.one_way})
            }).collect::<Vec<_>>();
                Ok(reply::body(
                    "map-inspect",
                    json!({"status":"valid","summary":summary(&m),"roads":roads,"obstacles":m.obstacles}),
                ))
            }
            Command::Align {
                map,
                road,
                point,
                reverse,
                output,
            } => {
                let mut m = read(&map)?;
                let i = m
                    .roads
                    .iter()
                    .position(|r| r.id == road)
                    .ok_or_else(|| invalid("Unknown road ID").at("--road"))?;
                let n = m.roads[i].centerline.len();
                let j = point.unwrap_or(if reverse { n } else { 1 });
                if !(1..=n).contains(&j) {
                    return Err(invalid(format!("Expected point 1..={n}")).at("--point"));
                }
                m.align_road(i, j - 1, reverse).map_err(invalid)?;
                save(m, output)
            }
            Command::ToLocal { map, lat, lon } => {
                let [x, y] = reference(&map)?.to_local([lat, lon]).map_err(invalid)?;
                Ok(reply::body("map-local", json!({"x_m":x,"y_m":y})))
            }
            Command::ToGeo {
                map,
                position: XY { x, y },
            } => {
                let [lat, lon] = reference(&map)?.to_geo([x, y]).map_err(invalid)?;
                Ok(reply::body("map-geo", json!({"lat_deg":lat,"lon_deg":lon})))
            }
            Command::AddObstacle {
                map,
                id,
                kind,
                position: XY { x, y },
                yaw_deg,
                length_m,
                width_m,
                height_m,
                output,
            } => {
                let mut m = read(&map)?;
                let kind: ObstacleKind =
                    serde_json::from_value(Value::String(kind)).map_err(invalid)?;
                let mut o = Obstacle::new(id, kind, [x, y]);
                o.yaw_deg = yaw_deg;
                for (d, v) in o.size_m.iter_mut().zip([length_m, width_m, height_m]) {
                    if let Some(value) = v {
                        *d = value
                    }
                }
                m.obstacles.push(o);
                save(m, output)
            }
            Command::RemoveObstacle { map, id, output } => {
                let mut m = read(&map)?;
                let i = m
                    .obstacles
                    .iter()
                    .position(|o| o.id == id)
                    .ok_or_else(|| invalid("Unknown obstacle ID").at("--id"))?;
                m.obstacles.remove(i);
                save(m, output)
            }
        }
    }
}
