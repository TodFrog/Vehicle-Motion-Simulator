//! Strict reading of a JSON request, the same for every model.
use crate::{Error, Result};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Reads one complete JSON document, with or without a byte order mark.
pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let bytes = bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes);
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let value = serde_path_to_error::deserialize(&mut de).map_err(|e| {
        let parent = e.path().to_string();
        let path = format!("/{}", parent.trim_matches('.').replace('.', "/"));
        Error::new(2, "INVALID_INPUT", "validate", e.inner()).at(path)
    })?;
    de.end()
        .map_err(|e| Error::new(2, "INVALID_INPUT", "validate", e))?;
    Ok(value)
}

/// Whether a request is for the full car. Broken JSON has no model at all, so
/// its error must not come from the checks of one of them.
pub fn is_full(bytes: &[u8]) -> Result<bool> {
    let request: Value = decode(bytes)?;
    Ok(request["model"]["id"] == "full-car-14")
}
