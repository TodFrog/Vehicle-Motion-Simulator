use std::fmt;

/// Why a run returned no results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The progress callback asked to stop.
    Cancelled,
    /// Refused input, a device error or an invalid trajectory.
    Failed(String),
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        message.to_owned().into()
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
