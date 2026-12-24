use super::keep_instance;
use crate::testkit::gpu::wait;

/// Closing the window drops the last handles of eframe. The device and its memory have to go with
/// them, although the instance stays.
#[test]
fn the_kept_instance_keeps_neither_a_device_nor_its_memory() {
    let instance = wgpu::Instance::default();
    let Some(adapter) = wait(instance.request_adapter(&Default::default())) else {
        return;
    };
    keep_instance(&adapter);
    let Ok((device, queue)) = wait(adapter.request_device(&Default::default(), None)) else {
        return;
    };
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 1 << 20,
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let used = || instance.generate_report().unwrap().hub;
    let open = used();
    assert!(!open.devices.is_empty() && !open.buffers.is_empty());
    drop((buffer, queue, device, adapter));
    let closed = used();
    assert!(closed.devices.is_empty() && closed.queues.is_empty() && closed.buffers.is_empty());
    assert!(!closed.adapters.is_empty());
}
