//! One VMS process at a time computes on the GPU.
use super::{Code, Failure, Result};
use std::env;
use std::fs::{File, OpenOptions, TryLockError};

pub(super) fn lease() -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(env::temp_dir().join("vms-compute-v1.lock"))
        .map_err(|e| Failure::new(Code::GpuLockError, e))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Failure::new(
            Code::GpuBusy,
            "another VMS process owns the GPU compute lease",
        )),
        Err(TryLockError::Error(e)) => Err(Failure::new(Code::GpuLockError, e)),
    }
}
