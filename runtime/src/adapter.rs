use viz_lang_compiler::VizResult;

use crate::error;

pub(super) struct Opened {
    pub info: wgpu::AdapterInfo,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub supports_indirect: bool,
}

async fn open_device(
    adapter: wgpu::Adapter,
    info: wgpu::AdapterInfo,
) -> Result<Opened, wgpu::RequestDeviceError> {
    let supports_indirect = adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION);
    let required_limits = wgpu::Limits {
        // The surface shader uses three vertex-to-fragment inputs.
        max_inter_stage_shader_variables: 3,
        ..Default::default()
    }
    .using_resolution(adapter.limits());
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits,
            ..Default::default()
        })
        .await?;
    Ok(Opened {
        info,
        device,
        queue,
        supports_indirect,
    })
}

#[cfg(not(all(target_os = "linux", target_arch = "aarch64")))]
pub(super) async fn open() -> VizResult<Opened> {
    let adapter = wgpu::Instance::default()
        .request_adapter(&wgpu::RequestAdapterOptions::default())
        .await
        .map_err(|e| error(format!("could not acquire a GPU adapter: {e}")))?;
    let info = adapter.get_info();
    open_device(adapter, info)
        .await
        .map_err(|e| error(format!("could not create GPU device: {e}")))
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
fn software(info: &wgpu::AdapterInfo) -> bool {
    // GLES may report unrecognized physical renderers as Other. Software
    // markers also cover drivers that do not consistently report Cpu.
    info.device_type == wgpu::DeviceType::Cpu
        || [&info.name, &info.driver, &info.driver_info]
            .iter()
            .any(|label| {
                let label = label.to_ascii_lowercase();
                ["lavapipe", "llvmpipe", "softpipe", "swiftshader", "swrast"]
                    .iter()
                    .any(|marker| label.contains(marker))
            })
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
fn instance(backends: wgpu::Backends) -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    wgpu::Instance::new(descriptor)
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
async fn try_devices(
    candidates: impl IntoIterator<Item = (wgpu::Adapter, wgpu::AdapterInfo)>,
    failures: &mut Vec<String>,
) -> Option<Opened> {
    for (adapter, info) in candidates {
        let label = format!("{:?} {}", info.backend, info.name);
        match open_device(adapter, info).await {
            Ok(opened) => return Some(opened),
            Err(cause) => failures.push(format!("{label}: {cause}")),
        }
    }
    None
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub(super) async fn open() -> VizResult<Opened> {
    // Loading/unloading independent Vulkan instances concurrently can race
    // vkGetDeviceProcAddr and debug object naming on loader 1.4.309.
    static VULKAN: std::sync::OnceLock<wgpu::Instance> = std::sync::OnceLock::new();
    let vulkan = VULKAN.get_or_init(|| instance(wgpu::Backends::VULKAN));
    let adapters = vulkan.enumerate_adapters(wgpu::Backends::VULKAN).await;
    let (software_vk, hardware_vk): (Vec<_>, Vec<_>) = adapters
        .into_iter()
        .map(|adapter| {
            let info = adapter.get_info();
            (adapter, info)
        })
        .partition(|(_, info)| software(info));
    let mut failures = Vec::new();
    if let Some(opened) = try_devices(hardware_vk, &mut failures).await {
        return Ok(opened);
    }

    // Keep EGL enumeration per call because its context is thread-bound.
    let gl = instance(wgpu::Backends::GL);
    let (software_gl, hardware_gl): (Vec<_>, Vec<_>) = gl
        .enumerate_adapters(wgpu::Backends::GL)
        .await
        .into_iter()
        .map(|adapter| {
            let info = adapter.get_info();
            (adapter, info)
        })
        .partition(|(_, info)| software(info));
    if let Some(opened) = try_devices(hardware_gl, &mut failures).await {
        return Ok(opened);
    }

    if let Some(opened) =
        try_devices(software_vk.into_iter().chain(software_gl), &mut failures).await
    {
        return Ok(opened);
    }

    if failures.is_empty() {
        return Err(error("could not acquire a GPU adapter on Vulkan or GL"));
    }
    Err(error(format!(
        "could not create GPU device: {}",
        failures.join("; ")
    )))
}

#[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
mod tests {
    use super::software;
    use wgpu::{AdapterInfo, Backend, DeviceType};

    fn adapter(device_type: DeviceType, name: &str, driver: &str) -> AdapterInfo {
        AdapterInfo {
            name: name.into(),
            vendor: 0,
            device: 0,
            device_type,
            device_pci_bus_id: String::new(),
            driver: driver.into(),
            driver_info: String::new(),
            backend: Backend::Gl,
            subgroup_min_size: 0,
            subgroup_max_size: 0,
            transient_saves_memory: false,
        }
    }

    #[test]
    fn software_classification_handles_unknown_gl_devices() {
        assert!(!software(&adapter(DeviceType::Other, "V3D 7.1", "Mesa")));
        assert!(software(&adapter(DeviceType::Cpu, "CPU", "")));
        assert!(software(&adapter(DeviceType::Other, "Mesa", "LLVMpipe")));
        assert!(software(&adapter(
            DeviceType::VirtualGpu,
            "SwiftShader Device",
            ""
        )));
        assert!(!software(&adapter(DeviceType::VirtualGpu, "virtio", "")));
    }
}
