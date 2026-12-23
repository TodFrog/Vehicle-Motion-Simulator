//! Strict reading of a JSON request, the same for every model.
use crate::{Error, Result, full};
use serde::de::DeserializeOwned;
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

/// Whether a request is for the full car. Broken JSON has no model at all, so
/// its error must not come from the checks of one of them.
pub fn is_full(bytes: &[u8]) -> Result<bool> {
    let request: Value = decode(bytes)?;
    Ok(request["model"]["id"] == full::models::ID)
}
