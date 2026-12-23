//! Self-contained local experiment inputs, independent of ordinary VMS run storage.
use crate::experiment::Lab;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use vms_runner::full::{self, Case};

mod driver;
mod store;
pub use driver::{read_driver, write_driver};
pub use store::{case_id, check_runs_folder, finished, load_run, read_signals, save_run};

pub const SESSION_LIMIT: u64 = 80 * 1024 * 1024;
pub const DRIVER_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub case: Case,
    pub lab: Lab,
    pub vehicle_label: Option<String>,
}

#[derive(Serialize)]
struct Output<'a> {
    schema_version: &'static str,
    kind: &'static str,
    case: serde_json::Value,
    lab: &'a Lab,
    #[serde(skip_serializing_if = "Option::is_none")]
    vehicle_label: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input<'a> {
    schema_version: String,
    kind: String,
    #[serde(borrow)]
    case: &'a RawValue,
    #[serde(borrow)]
    lab: &'a RawValue,
    #[serde(default, deserialize_with = "label")]
    vehicle_label: Option<String>,
}

fn label<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

impl Session {
    pub fn validate(&self) -> Result<(), String> {
        self.lab.validate(&self.case)?;
        if let Some(label) = &self.vehicle_label
            && (label.trim().is_empty()
                || label.chars().count() > 64
                || label
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':')))
        {
            return Err("vehicle_label must be a printable name of 1..64 characters without path separators or colons".into());
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let body = Output {
            schema_version: "1.0",
            kind: "vms-lab",
            case: self.case.to_json(),
            lab: &self.lab,
            vehicle_label: self.vehicle_label.as_deref(),
        };
        let bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > SESSION_LIMIT {
            return Err("session exceeds 80 MiB".into());
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > SESSION_LIMIT {
            return Err("session exceeds 80 MiB".into());
        }
        let bytes = bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes);
        if bytes
            .iter()
            .find(|x| !x.is_ascii_whitespace())
            .is_none_or(|x| *x != b'{')
        {
            return Err("expected a session object".into());
        }
        let data: Input<'_> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if data.schema_version != "1.0" || data.kind != "vms-lab" {
            return Err("expected vms-lab schema 1.0".into());
        }
        if !data.case.get().starts_with('{') || !data.lab.get().starts_with('{') {
            return Err("case and lab must be JSON objects".into());
        }
        let case = full::parse(data.case.get().as_bytes()).map_err(|e| format!("case: {e}"))?;
        let session = Self {
            case,
            lab: serde_json::from_str(data.lab.get()).map_err(|e| format!("lab: {e}"))?,
            vehicle_label: data.vehicle_label,
        };
        session.validate()?;
        Ok(session)
    }
}
