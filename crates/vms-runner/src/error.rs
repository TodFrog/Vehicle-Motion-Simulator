//! One error for everything that can go wrong, with the exit code of the CLI.
use serde::Serialize;

pub type Result<T> = std::result::Result<T, Error>;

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
    pub(crate) fn invalid(path: &str, message: &str) -> Self {
        Self::new(2, "INVALID_INPUT", "validate", message).at(path)
    }
    pub(crate) fn io(e: impl ToString) -> Self {
        Self::new(6, "IO_ERROR", "storage", e)
    }
    pub(crate) fn integrity(msg: impl ToString) -> Self {
        Self::new(6, "INTEGRITY_ERROR", "verify", msg)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Error {}
