//! Read-only steering wheel and pedal input.
//!
//! Devices are searched and read on one worker thread that starts with the
//! first request. Callers only ever copy the latest state. Nothing here can
//! write to a device: there is no force feedback, LED or configuration call.
#![deny(unsafe_code)]

mod calibration;
mod monitor;
mod synthetic;
#[cfg(windows)]
mod winmm;
mod wizard;

pub use calibration::{Calibration, Controls, DeviceKey, Pedal, Pedals, Settings, Shape, Steering};
pub use monitor::{
    End, LiveInput, MAX_GAP, MAX_RECORDING_S, Monitor, Phase, Recording, Sample, Status,
};
pub use synthetic::Synthetic;
pub use wizard::{Step, Wizard};

use serde::{Deserialize, Serialize};

pub const AXES: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    Z,
    R,
    U,
    V,
}
impl Axis {
    pub const ALL: [Self; AXES] = [Self::X, Self::Y, Self::Z, Self::R, Self::U, Self::V];
    pub fn name(self) -> &'static str {
        ["X", "Y", "Z", "R", "U", "V"][self as usize]
    }
}

/// Axis positions scaled to 0..1 over the range the driver reports.
/// An axis the device does not have is `None`.
pub type Axes = [Option<f64>; AXES];

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    /// Position in the backend's list. Only valid until the next search.
    pub slot: u32,
    pub key: DeviceKey,
    /// Name reported by the driver, often a generic one.
    pub name: String,
    pub axes: [bool; AXES],
    pub buttons: u32,
    /// Test input, not hardware.
    pub synthetic: bool,
}
impl DeviceInfo {
    pub fn label(&self) -> String {
        if self.synthetic {
            return format!("합성 입력 (실물 아님): {}", self.name);
        }
        let known = match (self.key.vendor, self.key.product) {
            (0x046d, 0xc24f) => Some("Logitech G29"),
            (0x046d, 0xc262) => Some("Logitech G920"),
            (0x046d, 0xc29b) => Some("Logitech G27"),
            _ => None,
        };
        format!(
            "{} ({:04X}:{:04X})",
            known.unwrap_or(&self.name),
            self.key.vendor,
            self.key.product
        )
    }
}

/// Source of raw input. Called from the worker thread only, so it may block.
pub trait Backend: Send {
    /// Devices that answered a read during this search.
    fn scan(&mut self) -> Vec<DeviceInfo>;
    /// `None` when the device is unplugged or the read failed.
    fn read(&mut self, slot: u32) -> Option<Axes>;
}

/// The Windows joystick API, or an empty list on other systems.
pub fn system_backend() -> Box<dyn Backend> {
    #[cfg(windows)]
    return Box::new(winmm::WinMm::default());
    #[cfg(not(windows))]
    return Box::new(NoDevices);
}

#[cfg(not(windows))]
struct NoDevices;
#[cfg(not(windows))]
impl Backend for NoDevices {
    fn scan(&mut self) -> Vec<DeviceInfo> {
        Vec::new()
    }
    fn read(&mut self, _slot: u32) -> Option<Axes> {
        None
    }
}
