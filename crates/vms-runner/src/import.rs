//! Tables of other programs, read with a mapping that the user wrote.
use crate::{DATA_LIMIT, Error, INPUT_LIMIT, Result, digest, read_file};
use std::path::Path;

pub const MAPPING_SCHEMA: &str = include_str!("../../../examples/quarter/mapping.schema.json");

pub fn columns(
    path: &Path,
    delimiter: &str,
    skip_rows: usize,
    units_row: bool,
) -> Result<serde_json::Value> {
    let bytes = read_file(path, DATA_LIMIT)?;
    let fields = vms_exchange::columns(&bytes, delimiter, skip_rows, units_row)
        .map_err(|e| Error::new(2, e.code(), "columns", e))?;
    let rows: Vec<_> = fields
        .into_iter()
        .map(|(name, unit)| serde_json::json!({"name":name,"unit_row_value":unit}))
        .collect();
    Ok(
        serde_json::json!({"schema_version":"1.0","kind":"columns","status":"header_only","columns":rows,
        "source_sha256":digest(&bytes)}),
    )
}

/// Local source and user-authored mapping, held as one immutable input snapshot.
pub struct Import {
    pub source: Vec<u8>,
    pub mapping: Vec<u8>,
}
impl Import {
    pub fn load(source: &Path, mapping: &Path) -> Result<Self> {
        Ok(Self {
            source: read_file(source, DATA_LIMIT)?,
            mapping: read_file(mapping, INPUT_LIMIT)?,
        })
    }
    pub fn trace(&self) -> Result<vms_exchange::Trace> {
        vms_exchange::normalize(&self.source, &self.mapping)
            .map_err(|e| Error::new(2, e.code(), "import", e))
    }
}
