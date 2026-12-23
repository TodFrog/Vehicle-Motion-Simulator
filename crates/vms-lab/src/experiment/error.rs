use std::fmt;

/// Why a run has no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The callback asked to stop.
    Cancelled,
    /// Refused inputs, or a state that the model cannot continue from.
    Failed(String),
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}
