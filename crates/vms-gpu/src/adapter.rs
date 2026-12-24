//! The choice of the hardware that computes.
use std::sync::OnceLock;

/// Instances for the life of the process, one per backend group.
///
/// Do not create one per device. The NVIDIA Vulkan driver (seen with 610.88)
/// starts a low priority thread with the first device of a process and ends it
/// with the last instance. On a busy CPU that thread can start after its data
/// was freed, which kills the process (0xC0000005). A kept instance also saves
/// the teardown, which waits for that thread for seconds under load.
static INSTANCES: [OnceLock<wgpu::Instance>; 2] = [const { OnceLock::new() }; 2];

/// Use the same adapter policy for both physics profiles. Avoid loading a
/// second driver stack if Vulkan already identifies a discrete compute GPU.
pub(crate) fn compute_adapter() -> Result<(wgpu::Adapter, String), String> {
    use wgpu::{Backends, DeviceType, DownlevelFlags};
    let mut integrated = None;
    let groups = [Backends::VULKAN, Backends::DX12 | Backends::METAL];
    for (backends, instance) in groups.into_iter().zip(&INSTANCES) {
        let available = backends & wgpu::Instance::enabled_backend_features();
        if available.is_empty() {
            continue;
        }
        let instance = instance.get_or_init(|| {
            wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends: available,
                ..Default::default()
            })
        });
        for adapter in instance.enumerate_adapters(available) {
            if !adapter
                .get_downlevel_capabilities()
                .flags
                .contains(DownlevelFlags::COMPUTE_SHADERS)
            {
                continue;
            }
            let info = adapter.get_info();
            let driver = format!("{} {}", info.driver, info.driver_info);
            let name = format!("{} ({:?}) {}", info.name, info.backend, driver.trim());
            let candidate = (adapter, name.trim_end().to_owned());
            match info.device_type {
                DeviceType::DiscreteGpu => return Ok(candidate),
                DeviceType::IntegratedGpu if integrated.is_none() => integrated = Some(candidate),
                _ => {}
            }
        }
    }
    integrated.ok_or_else(|| {
        // The kept instances may still list the adapters of their first use.
        "no hardware compute adapter. If the graphics driver or hardware has changed, restart the program".into()
    })
}

pub fn adapter_info() -> Result<String, String> {
    compute_adapter().map(|(_, name)| name)
}
