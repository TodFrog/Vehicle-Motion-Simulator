use crate::{AXES, Axes, Backend, DeviceInfo, DeviceKey};
use std::sync::{Arc, Mutex};

struct State {
    connected: bool,
    axes: Axes,
}

/// Scripted input for tests. Clones share one state, so a test keeps a clone
/// and moves the axes while the worker reads the other one.
#[derive(Clone)]
pub struct Synthetic(Arc<Mutex<State>>);

impl Synthetic {
    pub const KEY: DeviceKey = DeviceKey {
        vendor: 0,
        product: 1,
    };
    pub fn new(axes: Axes) -> Self {
        Self(Arc::new(Mutex::new(State {
            connected: true,
            axes,
        })))
    }
    pub fn set(&self, axis: crate::Axis, value: f64) {
        self.0.lock().unwrap().axes[axis as usize] = Some(value);
    }
    pub fn connect(&self, connected: bool) {
        self.0.lock().unwrap().connected = connected;
    }
}

impl Backend for Synthetic {
    fn scan(&mut self) -> Vec<DeviceInfo> {
        let state = self.0.lock().unwrap();
        if !state.connected {
            return Vec::new();
        }
        let mut axes = [false; AXES];
        for (present, value) in axes.iter_mut().zip(state.axes) {
            *present = value.is_some();
        }
        vec![DeviceInfo {
            slot: 0,
            key: Self::KEY,
            name: "시험용 핸들".into(),
            axes,
            buttons: 0,
            synthetic: true,
        }]
    }
    fn read(&mut self, slot: u32) -> Option<Axes> {
        let state = self.0.lock().unwrap();
        (slot == 0 && state.connected).then_some(state.axes)
    }
}
