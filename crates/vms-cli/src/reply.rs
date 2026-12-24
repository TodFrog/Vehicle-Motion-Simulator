//! What every command answers: one JSON document and an exit code.
use serde_json::{Value, json};
use std::io::{self, Write};
use std::process::ExitCode;
use vms_runner::{Error, Result};

/// A reply of this kind, with the fields that all of them share.
pub(crate) fn body(kind: &str, mut fields: Value) -> Value {
    fields["schema_version"] = json!("1.0");
    fields["kind"] = json!(kind);
    fields
}

/// Input that is refused. Name the place with `at`.
pub(crate) fn invalid(message: impl ToString) -> Error {
    Error::new(2, "INVALID_INPUT", "validate", message)
}

/// A mistake of the program itself.
pub(crate) fn internal(stage: &'static str, message: impl ToString) -> Error {
    Error::new(6, "INTERNAL_ERROR", stage, message)
}

/// "rejected" when the input was refused, "failed" once a run, a file or its
/// verification went wrong.
fn status(e: &Error) -> &'static str {
    match e.stage {
        "run" | "simulate" | "storage" | "verify" => "failed",
        _ => "rejected",
    }
}

/// Prints the reply and returns the exit code that goes with it.
pub(crate) fn send(result: Result<Value>) -> ExitCode {
    let (code, body) = match result {
        Ok(reply) => (0, reply),
        Err(e) => (
            e.exit,
            body("error", json!({"status":status(&e),"error":e})),
        ),
    };
    // One large write instead of one for every kilobyte.
    let text = format!("{body}\n");
    if io::stdout().lock().write_all(text.as_bytes()).is_err() {
        return ExitCode::from(6);
    }
    ExitCode::from(code)
}
