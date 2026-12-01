//! System information for the log and the bundle: the OS and every Vulkan device with its driver and memory.
use ash::vk;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct OsInfo {
    pub family: String,
    pub version: String,
    pub arch: String,
}

pub fn os_info() -> OsInfo {
    OsInfo {
        family: std::env::consts::OS.to_string(),
        version: os_version(),
        arch: std::env::consts::ARCH.to_string(),
    }
}

#[cfg(windows)]
fn os_version() -> String {
    let v = windows_version::OsVersion::current();
    format!("{}.{}.{}", v.major, v.minor, v.build)
}

#[cfg(not(windows))]
fn os_version() -> String {
    "unknown".to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryHeap {
    pub size_bytes: u64,
    /// True for memory local to the device (VRAM, or the shared pool on an integrated GPU).
    pub device_local: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuDevice {
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub device_type: String,
    /// True when the GPU shares system memory (integrated).
    pub integrated: bool,
    pub api_version: String,
    pub driver_version: String,
    /// The driver's own name and info when the driver reports them (Vulkan 1.2).
    pub driver_name: Option<String>,
    pub driver_info: Option<String>,
    pub heaps: Vec<MemoryHeap>,
}

/// Decodes a Vulkan driver version the way the vendor encodes it.
pub fn driver_version_text(vendor_id: u32, v: u32) -> String {
    match vendor_id {
        // NVIDIA: 10.8.8.6 bits.
        0x10DE => format!(
            "{}.{}.{}.{}",
            v >> 22,
            (v >> 14) & 0xFF,
            (v >> 6) & 0xFF,
            v & 0x3F
        ),
        // Intel on Windows: 18.14 bits.
        0x8086 if cfg!(windows) => format!("{}.{}", v >> 14, v & 0x3FFF),
        _ => format!("{}.{}.{}", v >> 22, (v >> 12) & 0x3FF, v & 0xFFF),
    }
}

fn c_text(raw: &[std::ffi::c_char]) -> String {
    let bytes: Vec<u8> = raw
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn device_type_text(t: vk::PhysicalDeviceType) -> String {
    match t {
        vk::PhysicalDeviceType::INTEGRATED_GPU => "integrated",
        vk::PhysicalDeviceType::DISCRETE_GPU => "discrete",
        vk::PhysicalDeviceType::VIRTUAL_GPU => "virtual",
        vk::PhysicalDeviceType::CPU => "cpu",
        _ => "other",
    }
    .to_string()
}

fn api_text(v: u32) -> String {
    format!(
        "{}.{}.{}",
        vk::api_version_major(v),
        vk::api_version_minor(v),
        vk::api_version_patch(v)
    )
}

/// Every Vulkan physical device. An empty list when no Vulkan loader or driver is installed.
pub fn vulkan_devices() -> Vec<GpuDevice> {
    // SAFETY: loading the system Vulkan library; the instance is destroyed before returning.
    unsafe {
        let Ok(entry) = ash::Entry::load() else {
            return Vec::new();
        };
        let app = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 1, 0));
        let info = vk::InstanceCreateInfo::default().application_info(&app);
        let Ok(instance) = entry.create_instance(&info, None) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for device in instance.enumerate_physical_devices().unwrap_or_default() {
            let mut driver = vk::PhysicalDeviceDriverProperties::default();
            let mut props2 = vk::PhysicalDeviceProperties2::default();
            let props = instance.get_physical_device_properties(device);
            let has_driver_props = props.api_version >= vk::make_api_version(0, 1, 2, 0);
            if has_driver_props {
                props2 = props2.push_next(&mut driver);
                instance.get_physical_device_properties2(device, &mut props2);
            }
            let memory = instance.get_physical_device_memory_properties(device);
            let heaps = memory.memory_heaps[..memory.memory_heap_count as usize]
                .iter()
                .map(|h| MemoryHeap {
                    size_bytes: h.size,
                    device_local: h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL),
                })
                .collect();
            out.push(GpuDevice {
                name: c_text(&props.device_name),
                vendor_id: props.vendor_id,
                device_id: props.device_id,
                device_type: device_type_text(props.device_type),
                integrated: props.device_type == vk::PhysicalDeviceType::INTEGRATED_GPU,
                api_version: api_text(props.api_version),
                driver_version: driver_version_text(props.vendor_id, props.driver_version),
                driver_name: has_driver_props.then(|| c_text(&driver.driver_name)),
                driver_info: has_driver_props.then(|| c_text(&driver.driver_info)),
                heaps,
            });
        }
        instance.destroy_instance(None);
        out
    }
}
