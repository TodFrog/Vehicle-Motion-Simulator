//! What the requests of every model have in common: strict JSON, the version of
//! the format, the name of the case, the model and the place to compute.
use crate::{Error, Result, full};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_path_to_error::{Path, Segment};

/// Reads one complete JSON document, with or without a byte order mark.
pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let bytes = bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes);
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let value = serde_path_to_error::deserialize(&mut de)
        .map_err(|e| Error::new(2, "INVALID_INPUT", "validate", e.inner()).at(pointer(e.path())))?;
    de.end()
        .map_err(|e| Error::new(2, "INVALID_INPUT", "validate", e))?;
    Ok(value)
}

/// The place as a JSON Pointer, down to the last name that is known.
fn pointer(path: &Path) -> String {
    let names = path.iter().map_while(|segment| match segment {
        Segment::Seq { index } => Some(index.to_string()),
        Segment::Map { key: name } | Segment::Enum { variant: name } => {
            Some(name.replace('~', "~0").replace('/', "~1"))
        }
        Segment::Unknown => None,
    });
    format!("/{}", names.collect::<Vec<_>>().join("/"))
}

/// Like `decode`, for a request of at most `limit` bytes.
pub(crate) fn read<T: DeserializeOwned>(bytes: &[u8], limit: u64) -> Result<T> {
    if bytes.len() as u64 > limit {
        return Err(Error::invalid("/", "case too large"));
    }
    decode(bytes)
}

pub(crate) fn check_format(schema_version: &str) -> Result<()> {
    if schema_version == "1.0" {
        Ok(())
    } else {
        Err(Error::invalid("/schema_version", "expected 1.0"))
    }
}

/// [a-z][a-z0-9-]* with at most `limit` characters, safe as the name of a file.
pub(crate) fn is_name(text: &str, limit: usize) -> bool {
    text.len() <= limit
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(crate) fn check_case_id(id: &str) -> Result<()> {
    if is_name(id, 48) {
        Ok(())
    } else {
        Err(Error::invalid("/case_id", "use [a-z][a-z0-9-]{0,47}"))
    }
}

// Plan hashes cover the fields of both structs in this order.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Model {
    id: String,
    pub version: String,
}
impl Model {
    pub fn check(&self, supported: &[&str]) -> Result<()> {
        let name = format!("{}@{}", self.id, self.version);
        if supported.contains(&name.as_str()) {
            return Ok(());
        }
        let message = format!("supported: {}", supported.join(", "));
        Err(Error::new(2, "UNSUPPORTED_MODEL", "validate", message).at("/model"))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Compute {
    pub backend: String,
    precision: String,
}
impl Compute {
    /// A single run uses the CPU. `gpu` answers a request for the GPU.
    pub fn check(&self, gpu: &str) -> Result<()> {
        match (self.backend.as_str(), self.precision.as_str()) {
            ("cpu", "f64") | ("auto", "auto") => Ok(()),
            ("gpu", "f32") => Err(Error::new(4, "BACKEND_UNAVAILABLE", "plan", gpu).at("/compute")),
            _ => Err(Error::invalid("/compute", "expected cpu/f64 or auto/auto")),
        }
    }
}

/// Whether a request is for the full car. Broken JSON has no model at all, so
/// its error must not come from the checks of one of them.
pub fn is_full(bytes: &[u8]) -> Result<bool> {
    let request: Value = decode(bytes)?;
    Ok(request["model"]["id"] == full::models::ID)
}
