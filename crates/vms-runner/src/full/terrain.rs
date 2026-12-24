//! Resolve a single immutable road for the entire run or parameter sweep.
//! A stored surface can be replayed even if trigonometric functions have
//! different last bits on the reading platform.
use super::{CASE_LIMIT, Case, parse};
use crate::{Error, Result, digest, read_file, write_new};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};
use vms_vehicle::Road;
use vms_vehicle::profile::{Profile, ProfileSpec};

const MAGIC: &[u8; 8] = b"VMSROAD1";
pub(crate) const TABLE_LIMIT: u64 = 16 + 32 * 65_536;
pub(crate) const TABLE_NAME: &str = "profile.vmsroad";

/// Both tracks are sampled with respect to the initial front axle.
#[derive(Debug, PartialEq)]
pub struct Terrain {
    pub(super) spec: ProfileSpec,
    pub(super) seed: u64,
    pub(crate) table: Arc<Profile>,
    pub(super) bytes: Vec<u8>,
    pub(crate) sha256: String,
}

/// Every number is finite, see `Profile`. With `Eq`, two `Arc`s of the same road are equal without
/// a look at its table, which the desktop compares several times per frame.
impl Eq for Terrain {}

/// A valid flat placeholder in the legacy, fixed-size Input packet. The
/// kernel always gives a supplied profile precedence over the built-in bump.
pub(crate) fn no_bump() -> Road {
    Road {
        height_m: 0.,
        ..Default::default()
    }
}

fn encode(table: &Profile) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + 32 * table.nodes().len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&table.spacing_m().to_le_bytes());
    for v in table.nodes().as_flattened() {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn decode(bytes: &[u8]) -> Result<Profile> {
    if !(80..=TABLE_LIMIT).contains(&(bytes.len() as u64))
        || !bytes.starts_with(MAGIC)
        || !(bytes.len() - 16).is_multiple_of(32)
    {
        return Err(Error::integrity("invalid road table header or size"));
    }
    let read = |i: usize| f64::from_le_bytes(bytes[i..i + 8].try_into().expect("checked size"));
    let nodes = (16..bytes.len())
        .step_by(32)
        .map(|i| std::array::from_fn(|j| read(i + j * 8)))
        .collect();
    Profile::from_nodes(read(8), nodes).map_err(Error::integrity)
}

impl Terrain {
    pub(super) fn resolve(spec: ProfileSpec, seed: u64, saved: Option<&[u8]>) -> Result<Self> {
        let table = match saved {
            Some(bytes) => decode(bytes)?,
            None => spec.build(seed).map_err(|e| Error::invalid("/road", &e))?,
        };
        let bytes = encode(&table);
        let sha256 = digest(&bytes);
        Ok(Self {
            spec,
            seed,
            table: Arc::new(table),
            bytes,
            sha256,
        })
    }
    pub fn describe(&self) -> Value {
        json!({"artifact":TABLE_NAME, "sha256":self.sha256,
            "interpolation":"cubic_hermite", "distance_origin":"initial_front_axle",
            "before":"zero", "after":"hold_last", "tracks":"vehicle_left_right",
            "spacing_m":self.table.spacing_m(), "length_m":self.table.length_m(),
            "nodes":self.table.nodes().len()})
    }
}

/// Write the actual nodes used by both solvers. The two derivatives are
/// included so the data are distinguishable from height-only samples.
pub fn export(case: &Case, out: &Path) -> Result<Value> {
    case.validate()?;
    let surface = case
        .terrain
        .as_ref()
        .ok_or_else(|| Error::invalid("/road", "road export expects samples or synthetic"))?;
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer
        .write_record([
            "distance_m",
            "left_m",
            "right_m",
            "left_slope",
            "right_slope",
        ])
        .map_err(Error::io)?;
    for (i, &[zl, ml, zr, mr]) in surface.table.nodes().iter().enumerate() {
        writer
            .serialize([i as f64 * surface.table.spacing_m(), zl, zr, ml, mr])
            .map_err(Error::io)?;
    }
    let csv = writer.into_inner().map_err(Error::io)?;
    write_new(out, &csv)?;
    Ok(
        json!({"kind":"road","schema_version":"1.0","status":"exported",
        "path":out.to_string_lossy(),"csv_sha256":digest(&csv),
        "profile":surface.describe(),"plan_hash":case.hash()}),
    )
}

/// Build a self-contained case. Heights are supplied in metres or millimetres
/// with positive up, first point at zero and constant station spacing.
/// Reconstruct shape-preserving slopes only for height-only files.
pub fn import(template: &Case, source: &Path, out: &Path) -> Result<Value> {
    template.validate()?;
    let bytes = read_file(source, CASE_LIMIT)?;
    let mut csv = csv::Reader::from_reader(bytes.as_slice());
    let err = |e: csv::Error| Error::invalid("/source", &e.to_string());
    let header = csv.headers().map_err(err)?;
    let (scale, slopes) = match header.iter().collect::<Vec<_>>().as_slice() {
        ["distance_m", "left_m", "right_m"] => (1.0, false),
        ["distance_m", "left_mm", "right_mm"] => (0.001, false),
        [
            "distance_m",
            "left_m",
            "right_m",
            "left_slope",
            "right_slope",
        ] => (1.0, true),
        _ => {
            return Err(Error::invalid(
                "/source",
                "expected distance_m,left_m,right_m or distance_m,left_mm,right_mm (positive up), or a five-column VMS road export",
            ));
        }
    };
    let mut heights = Vec::new();
    let mut nodes = Vec::new();
    let mut dx = 0.;
    for (i, r) in csv.deserialize::<Vec<f64>>().enumerate() {
        let row = r.map_err(err)?;
        let (s, l, r) = (row[0], row[1], row[2]);
        if i == 1 {
            dx = s;
        }
        if i >= 65_536
            || !row.iter().all(|x| x.is_finite())
            || (i == 0 && s != 0.)
            || (i > 0 && (dx <= 0. || (s - dx * i as f64).abs() > (dx * 1e-7).clamp(1e-12, 1e-7)))
        {
            return Err(Error::invalid(
                "/source",
                &format!(
                    "row {}: expected finite samples on a uniform grid from zero, maximum 65536 points",
                    i + 2
                ),
            ));
        }
        if slopes {
            nodes.push([l, row[3], r, row[4]]);
        } else {
            heights.push([l * scale, r * scale]);
        }
    }
    let spec = if slopes {
        ProfileSpec::table(dx, nodes)
    } else {
        ProfileSpec::samples(dx, heights)
    };
    let mut next = template.clone();
    next.input.road = no_bump();
    next.terrain = Some(Arc::new(Terrain::resolve(spec, next.seed, None)?));
    next.validate()?;
    let serialized = serde_json::to_vec(&next.to_json()).map_err(Error::io)?;
    if parse(&serialized)? != next {
        return Err(Error::integrity("road conversion lost precision"));
    }
    write_new(out, &serialized)?;
    Ok(
        json!({"schema_version":"1.0","kind":"road","status":"imported",
        "source_sha256":digest(&bytes),"input_sha256":digest(&serialized),
        "profile":next.terrain.as_ref().unwrap().describe(),"plan_hash":next.hash(),
        "template_plan_hash":template.hash(),"path":out.to_string_lossy(),"height_scale":scale}),
    )
}
