//! Reproducible experiments shared by the native UI and CLI. No graphics or vendor runtime.
#![forbid(unsafe_code)]

#[cfg(feature = "batch")]
pub mod batch;
mod contract;
pub mod full;
mod request;
mod road;
pub use request::is_full;
pub use road::export_road;
mod simulate;
mod store;
pub use contract::{APP_VERSION, MODEL, Plan, SCHEMA, plan};
use serde::Serialize;
use sha2::{Digest, Sha256};
pub use simulate::{describe_trace, normalize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
pub use store::{compare, export, result, run};

pub type Result<T> = std::result::Result<T, Error>;
pub const INPUT_LIMIT: u64 = 1024 * 1024;
pub const DATA_LIMIT: u64 = 32 * 1024 * 1024;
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

#[derive(Debug, Serialize)]
pub struct Error {
    pub code: &'static str,
    pub stage: &'static str,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip)]
    pub exit: u8,
}

impl Error {
    pub fn new(exit: u8, code: &'static str, stage: &'static str, msg: impl ToString) -> Self {
        Self {
            exit,
            code,
            stage,
            message: msg.to_string(),
            retryable: false,
            path: None,
        }
    }
    pub fn at(mut self, path: impl ToString) -> Self {
        self.path = Some(path.to_string());
        self
    }
    fn invalid(path: &str, message: &str) -> Self {
        Self::new(2, "INVALID_INPUT", "validate", message).at(path)
    }
    fn io(e: impl ToString) -> Self {
        Self::new(6, "IO_ERROR", "storage", e)
    }
    fn integrity(msg: impl ToString) -> Self {
        Self::new(6, "INTEGRITY_ERROR", "verify", msg)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Error {}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn read_bounded(reader: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::io)?;
    if bytes.len() as u64 > limit {
        return Err(Error::new(
            2,
            "INPUT_TOO_LARGE",
            "read",
            format!("limit {limit} bytes"),
        ));
    }
    Ok(bytes)
}

pub fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let f = File::open(path).map_err(|e| Error::io(e).at(path.display()))?;
    if !f.metadata().map_err(Error::io)?.is_file() {
        return Err(Error::new(2, "NOT_FILE", "read", "use a regular file").at(path.display()));
    }
    read_bounded(f, limit).map_err(|e| e.at(path.display()))
}

pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    create_new(path, |file| file.write_all(bytes))
}

/// Checks that `write_new` can create this file, before long work whose result
/// would be lost otherwise. Leaves nothing behind.
pub fn check_new(path: &Path) -> Result<()> {
    create_new(path, |_| Ok(()))?;
    std::fs::remove_file(path).map_err(|e| Error::io(e).at(path.display()))
}

/// Creates a file and fills it. An incomplete file is removed, so that the
/// same command can be repeated.
fn create_new(path: &Path, fill: impl FnOnce(&mut File) -> std::io::Result<()>) -> Result<()> {
    let mut file = File::create_new(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Error::new(
                3,
                "ALREADY_EXISTS",
                "storage",
                "refusing to overwrite output",
            )
            .at(path.display())
        } else {
            Error::io(e).at(path.display())
        }
    })?;
    let done = fill(&mut file).and_then(|()| file.sync_all());
    drop(file);
    done.map_err(|e| {
        let _ = std::fs::remove_file(path);
        Error::io(e).at(path.display())
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_could_not_be_completed_is_removed() {
        let name = format!("vms-runner-out-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        let error = create_new(&path, |file| {
            file.write_all(b"half")?;
            Err(std::io::ErrorKind::StorageFull.into())
        });
        assert_eq!(error.unwrap_err().code, "IO_ERROR");
        write_new(&path, b"complete").unwrap();
        assert_eq!(write_new(&path, b"x").unwrap_err().code, "ALREADY_EXISTS");
        assert_eq!(std::fs::read(&path).unwrap(), b"complete");
        std::fs::remove_file(path).unwrap();
    }
}
