//! Why a run has no results, and errors that a device reports late.
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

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

/// First error of one device. Later ones are usually its consequences, and
/// the device does not recover, so every later check fails with it.
#[derive(Clone, Default)]
pub struct DeviceErrors(Arc<Mutex<Option<String>>>);

impl DeviceErrors {
    /// Listens for uncaptured errors and for the loss of the device.
    pub fn watch(device: &wgpu::Device) -> Self {
        let errors = Self::default();
        let slot = errors.clone();
        device.on_uncaptured_error(Box::new(move |e| slot.record(e.to_string())));
        let slot = errors.clone();
        device.set_device_lost_callback(move |reason, message| {
            slot.record(format!("GPU device lost ({reason:?}): {message}"));
        });
        errors
    }

    fn record(&self, message: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(message);
    }

    pub fn check(&self) -> Result<(), String> {
        let first = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        first.clone().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_error_stays_even_after_a_panic_in_a_callback() {
        let errors = DeviceErrors::default();
        errors.check().unwrap();
        let other = errors.clone();
        std::thread::spawn(move || {
            let _held = other.0.lock().unwrap();
            panic!("poisons the lock on purpose");
        })
        .join()
        .unwrap_err();
        errors.record("cause".into());
        errors.record("consequence".into());
        assert_eq!(errors.check(), Err("cause".into()));
    }
}
