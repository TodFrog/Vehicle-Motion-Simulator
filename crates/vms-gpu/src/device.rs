//! An open device: setup, shader compilation and uploads for every kernel.
use crate::adapter::compute_adapter;
use bytemuck::Pod;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use wgpu::util::DeviceExt;

/// A hardware device. After a device error every [`check`](Self::check) fails,
/// and a new `Device` is needed.
pub struct Device {
    pub(crate) raw: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    name: String,
    errors: DeviceErrors,
}

impl Device {
    /// Opens a hardware adapter. There is no software fallback.
    pub fn open() -> Result<Self, String> {
        let (adapter, name) = compute_adapter()?;
        let request = adapter.request_device(&wgpu::DeviceDescriptor::default(), None);
        let (raw, queue) = pollster::block_on(request).map_err(|e| e.to_string())?;
        let errors = DeviceErrors::watch(&raw);
        Ok(Self {
            raw,
            queue,
            name,
            errors,
        })
    }

    /// Adapter name, graphics API and driver.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The first error that the device has reported.
    pub fn check(&self) -> Result<(), String> {
        self.errors.check()
    }

    pub fn shader(&self, source: wgpu::ShaderModuleDescriptor) -> wgpu::ShaderModule {
        self.raw.create_shader_module(source)
    }

    /// Compiles `main` of a shader. The bind group layout comes from the shader.
    pub fn compile(
        &self,
        label: &str,
        module: &wgpu::ShaderModule,
        constants: &HashMap<String, f64>,
    ) -> wgpu::ComputePipeline {
        self.raw
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: None,
                module,
                entry_point: Some("main"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
                cache: None,
            })
    }

    /// A read-only storage buffer with this content.
    pub fn upload<T: Pod>(&self, label: &str, data: &[T]) -> wgpu::Buffer {
        self.raw
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(data),
                usage: wgpu::BufferUsages::STORAGE,
            })
    }
}

/// First error of one device. Later ones are usually its consequences, and
/// the device does not recover, so every later check fails with it.
#[derive(Clone, Default)]
struct DeviceErrors(Arc<Mutex<Option<String>>>);

impl DeviceErrors {
    /// Listens for uncaptured errors and for the loss of the device.
    fn watch(device: &wgpu::Device) -> Self {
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

    fn check(&self) -> Result<(), String> {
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
