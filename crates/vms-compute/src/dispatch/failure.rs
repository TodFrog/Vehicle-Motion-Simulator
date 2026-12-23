//! Why a run delivers nothing, with the code that the runner passes on.
use std::fmt;

/// The kind of a failure. Callers decide by the kind, users see its [`id`](Self::id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    InvalidInput,
    WorkLimit,
    Cancelled,
    NumericalFailure,
    CpuPoolError,
    BackendUnavailable,
    GpuBusy,
    GpuLockError,
    GpuExecutionFailed,
    GpuToleranceFailed,
}

impl Code {
    /// The text in JSON results. It must not change.
    pub fn id(self) -> &'static str {
        match self {
            Self::InvalidInput => "INVALID_INPUT",
            Self::WorkLimit => "WORK_LIMIT",
            Self::Cancelled => "CANCELLED",
            Self::NumericalFailure => "NUMERICAL_FAILURE",
            Self::CpuPoolError => "CPU_POOL_ERROR",
            Self::BackendUnavailable => "BACKEND_UNAVAILABLE",
            Self::GpuBusy => "GPU_BUSY",
            Self::GpuLockError => "GPU_LOCK_ERROR",
            Self::GpuExecutionFailed => "GPU_EXECUTION_FAILED",
            Self::GpuToleranceFailed => "GPU_TOLERANCE_FAILED",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[derive(Debug)]
pub struct Failure {
    pub code: Code,
    pub message: String,
}
pub(super) type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub(super) fn new(code: Code, msg: impl ToString) -> Self {
        Self {
            code,
            message: msg.to_string(),
        }
    }
    pub(super) fn cancelled() -> Self {
        Self::new(Code::Cancelled, "stopped at a work boundary")
    }
    pub(super) fn gpu(error: vms_gpu::Error) -> Self {
        match error {
            vms_gpu::Error::Cancelled => Self::cancelled(),
            vms_gpu::Error::Failed(message) => Self::new(Code::GpuExecutionFailed, message),
        }
    }
}
