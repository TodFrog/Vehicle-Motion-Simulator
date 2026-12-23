//! Why a run delivers nothing, with the code that the runner passes on.

#[derive(Debug)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}
pub(super) type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub(super) fn new(code: &'static str, msg: impl ToString) -> Self {
        Self {
            code,
            message: msg.to_string(),
        }
    }
    pub(super) fn cancelled() -> Self {
        Self::new("CANCELLED", "stopped at a work boundary")
    }
    pub(super) fn gpu(error: vms_gpu::Error) -> Self {
        match error {
            vms_gpu::Error::Cancelled => Self::cancelled(),
            vms_gpu::Error::Failed(message) => Self::new("GPU_EXECUTION_FAILED", message),
        }
    }
}
