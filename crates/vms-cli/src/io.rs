//! The documents that commands read and make. For all of them, - as the name
//! of a file means standard input or output.
use crate::reply::{internal, invalid};
use serde_json::Value;
use std::io::stdin;
use std::path::{Path, PathBuf};
use vms_lab::session::{SESSION_LIMIT, Session};
use vms_runner::{self as vms, Error, Result, full};

fn is_stream(path: &Path) -> bool {
    path == Path::new("-")
}

pub(crate) fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    if is_stream(path) {
        vms::read_bounded(stdin().lock(), limit)
    } else {
        vms::read_file(path, limit)
    }
}

/// The JSON text of a case for any model.
pub(crate) fn case(path: &Path) -> Result<Vec<u8>> {
    let data = read(path, full::CASE_LIMIT)?;
    // Only a full-car case may be larger. A blank file has no model to name.
    let large = data.len() as u64 > vms::INPUT_LIMIT;
    if large && (data.trim_ascii().is_empty() || !vms::is_full(&data)?) {
        return Err(Error::new(
            2,
            "INPUT_TOO_LARGE",
            "read",
            format!("limit {} bytes for non full-car requests", vms::INPUT_LIMIT),
        ));
    }
    Ok(data)
}

pub(crate) fn full_case(path: &Path) -> Result<full::Case> {
    full::parse(&case(path)?)
}

pub(crate) fn session(path: &Path) -> Result<Session> {
    let bytes = read(path, SESSION_LIMIT)?;
    Session::decode(&bytes).map_err(|e| invalid(e).at(path.display()))
}

/// The file named by --out. Without it, or with -, stdout carries the
/// document itself.
pub(crate) fn new_file(out: Option<PathBuf>) -> Option<PathBuf> {
    out.filter(|path| !is_stream(path))
}

/// Hands over an encoded session: to stdout, with the notes on stderr, or to a
/// new file, with the receipt on stdout.
pub(crate) fn hand_over(
    session: &Session,
    bytes: &[u8],
    out: Option<PathBuf>,
    notes: Vec<String>,
    receipt: impl FnOnce(String, Vec<String>) -> Value,
) -> Result<Value> {
    let internal = |e: String| internal("session", e);
    // What a later command reads must be the session that was checked here.
    let same = |text: &[u8]| match Session::decode(text) {
        Ok(read) if read == *session => Ok(()),
        Ok(_) => Err(internal("the session changed when it was read back".into())),
        Err(e) => Err(internal(e)),
    };
    let Some(file) = new_file(out) else {
        let body: Value = serde_json::from_slice(bytes).map_err(|e| internal(e.to_string()))?;
        same(body.to_string().as_bytes())?;
        for note in notes {
            eprintln!("note: {note}");
        }
        return Ok(body);
    };
    same(bytes)?;
    vms::write_new(&file, bytes)?;
    Ok(receipt(file.display().to_string(), notes))
}
