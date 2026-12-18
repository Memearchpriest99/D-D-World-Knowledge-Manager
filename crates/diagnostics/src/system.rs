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
    /// What this process may allocate from the heap now, from VK_EXT_memory_budget. It already accounts for
    /// what other processes use. None when the driver lacks the extension.
    pub budget_bytes: Option<u64>,
    /// What this process has allocated from the heap, from VK_EXT_memory_budget.
    pub usage_bytes: Option<u64>,
}

impl MemoryHeap {
    /// Free bytes for a new allocation by any process: budget minus this process's usage. None without the
    /// memory-budget extension.
    pub fn free_bytes(&self) -> Option<u64> {
        Some(
            self.budget_bytes?
                .saturating_sub(self.usage_bytes.unwrap_or(0)),
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuDevice {
    /// The position in Vulkan's physical-device list. The inference sidecar selects its device by this
    /// index (GGML_VK_VISIBLE_DEVICES).
    pub index: u32,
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
    /// The adapter's LUID as Windows names it in performance counters (`0x00000000_0x00013676`), from
    /// Vulkan 1.1 ID properties. None when the driver does not report one.
    pub luid: Option<String>,
    /// The device UUID from Vulkan 1.1 ID properties, as 32 hex digits in five dash-separated groups. CUDA
    /// matches its device by this when there is no LUID (ticket 08). Never serialised: logs and the diagnostic
    /// bundle must not carry it (ADR 0021).
    #[serde(skip)]
    pub uuid: Option<String>,
    /// Memory in use on the adapter by every process, from the Windows "GPU Adapter Memory" counters. The
    /// memory-budget extension only sees this process, so this is how other programs' use is known.
    pub adapter_usage: Option<AdapterUsage>,
}

/// What all processes together use on one adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AdapterUsage {
    /// Dedicated (VRAM) bytes in use.
    pub dedicated_bytes: u64,
    /// Shared (system memory) bytes in use; an integrated GPU's device-local heap is this.
    pub shared_bytes: u64,
}

impl GpuDevice {
    /// Free bytes on the largest device-local heap now: the budget extension's figure, lowered to what
    /// every process together leaves free when Windows reports adapter usage. None when neither is known.
    pub fn free_device_local_bytes(&self) -> Option<u64> {
        let heap = self
            .heaps
            .iter()
            .filter(|h| h.device_local)
            .max_by_key(|h| h.size_bytes)?;
        let from_usage = self.adapter_usage.map(|u| {
            let used = if self.integrated {
                u.shared_bytes
            } else {
                u.dedicated_bytes
            };
            heap.size_bytes.saturating_sub(used)
        });
        match (heap.free_bytes(), from_usage) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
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
        for (index, device) in instance
            .enumerate_physical_devices()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            let mut driver = vk::PhysicalDeviceDriverProperties::default();
            let mut ids = vk::PhysicalDeviceIDProperties::default();
            let props = instance.get_physical_device_properties(device);
            let has_ids = props.api_version >= vk::make_api_version(0, 1, 1, 0);
            let has_driver_props = props.api_version >= vk::make_api_version(0, 1, 2, 0);
            if has_ids {
                let mut props2 = vk::PhysicalDeviceProperties2::default().push_next(&mut ids);
                if has_driver_props {
                    props2 = props2.push_next(&mut driver);
                }
                instance.get_physical_device_properties2(device, &mut props2);
            }
            let luid =
                (has_ids && ids.device_luid_valid == vk::TRUE).then(|| luid_text(ids.device_luid));
            let uuid = has_ids.then(|| uuid_text(ids.device_uuid));
            let memory = instance.get_physical_device_memory_properties(device);
            let budget = memory_budget(&instance, device, props.api_version);
            let heaps = memory.memory_heaps[..memory.memory_heap_count as usize]
                .iter()
                .enumerate()
                .map(|(i, h)| MemoryHeap {
                    size_bytes: h.size,
                    device_local: h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL),
                    budget_bytes: budget.map(|(b, _)| b[i]),
                    usage_bytes: budget.map(|(_, u)| u[i]),
                })
                .collect();
            out.push(GpuDevice {
                index: index as u32,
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
                adapter_usage: None,
                luid,
                uuid,
            });
        }
        instance.destroy_instance(None);
        let usage = adapter_usage::read();
        for device in &mut out {
            device.adapter_usage = device.luid.as_ref().and_then(|l| usage.get(l).copied());
        }
        out
    }
}

/// A device UUID as 8-4-4-4-12 hex digits.
pub fn uuid_text(uuid: [u8; vk::UUID_SIZE]) -> String {
    let h: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// A LUID (low part then high part, little-endian) as the performance counters write it.
pub fn luid_text(luid: [u8; vk::LUID_SIZE]) -> String {
    let low = u32::from_le_bytes([luid[0], luid[1], luid[2], luid[3]]);
    let high = u32::from_le_bytes([luid[4], luid[5], luid[6], luid[7]]);
    format!("0x{high:08x}_0x{low:08x}")
}

#[cfg(not(windows))]
mod adapter_usage {
    use std::collections::HashMap;

    pub(super) fn read() -> HashMap<String, super::AdapterUsage> {
        HashMap::new()
    }
}

#[cfg(windows)]
mod adapter_usage {
    //! The "GPU Adapter Memory" performance counters: per adapter, what every process uses.
    use std::collections::HashMap;

    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    };

    use super::AdapterUsage;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Instance name (`luid_0x..._0x..._phys_0`) to value, for one counter of a collected query.
    unsafe fn values(counter: PDH_HCOUNTER) -> Vec<(String, i64)> {
        let mut size = 0u32;
        let mut count = 0u32;
        let status = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_LARGE,
            &mut size,
            &mut count,
            std::ptr::null_mut(),
        );
        if status != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // Items followed by their name strings; u64 storage keeps the items aligned.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, items) != 0 {
            return Vec::new();
        }
        (0..count as usize)
            .map(|i| {
                let item = &*items.add(i);
                let mut len = 0;
                while *item.szName.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
                (name, item.FmtValue.Anonymous.largeValue)
            })
            .collect()
    }

    /// The LUID part of an instance name: `luid_0x00000000_0x00013676_phys_0` gives `0x00000000_0x00013676`.
    fn luid_of(instance: &str) -> Option<String> {
        let rest = instance.strip_prefix("luid_")?;
        let end = rest.find("_phys").unwrap_or(rest.len());
        Some(rest[..end].to_ascii_lowercase())
    }

    pub(super) fn read() -> HashMap<String, AdapterUsage> {
        let mut out: HashMap<String, AdapterUsage> = HashMap::new();
        // SAFETY: a PDH query opened, used and closed here; buffers are sized by PDH itself.
        unsafe {
            let mut query: PDH_HQUERY = std::ptr::null_mut();
            if windows_sys::Win32::System::Performance::PdhOpenQueryW(
                std::ptr::null(),
                0,
                &mut query,
            ) != 0
            {
                return out;
            }
            let mut dedicated: PDH_HCOUNTER = std::ptr::null_mut();
            let mut shared: PDH_HCOUNTER = std::ptr::null_mut();
            let ok = PdhAddEnglishCounterW(
                query,
                wide("\\GPU Adapter Memory(*)\\Dedicated Usage").as_ptr(),
                0,
                &mut dedicated,
            ) == 0
                && PdhAddEnglishCounterW(
                    query,
                    wide("\\GPU Adapter Memory(*)\\Shared Usage").as_ptr(),
                    0,
                    &mut shared,
                ) == 0
                && PdhCollectQueryData(query) == 0;
            if ok {
                for (name, value) in values(dedicated) {
                    if let Some(luid) = luid_of(&name) {
                        let entry = out.entry(luid).or_insert(AdapterUsage {
                            dedicated_bytes: 0,
                            shared_bytes: 0,
                        });
                        entry.dedicated_bytes += value.max(0) as u64;
                    }
                }
                for (name, value) in values(shared) {
                    if let Some(luid) = luid_of(&name) {
                        let entry = out.entry(luid).or_insert(AdapterUsage {
                            dedicated_bytes: 0,
                            shared_bytes: 0,
                        });
                        entry.shared_bytes += value.max(0) as u64;
                    }
                }
            }
            PdhCloseQuery(query);
        }
        out
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_luid_is_read_from_the_instance_name() {
            assert_eq!(
                super::luid_of("luid_0x00000000_0x00013676_phys_0").as_deref(),
                Some("0x00000000_0x00013676")
            );
            assert_eq!(super::luid_of("other"), None);
        }
    }
}

type HeapReadings = [u64; vk::MAX_MEMORY_HEAPS];

/// Per-heap budget and usage from VK_EXT_memory_budget, when the device supports it.
///
/// # Safety
/// `device` must belong to `instance`, which must have been created for Vulkan 1.1 or later.
unsafe fn memory_budget(
    instance: &ash::Instance,
    device: vk::PhysicalDevice,
    api_version: u32,
) -> Option<(HeapReadings, HeapReadings)> {
    if api_version < vk::make_api_version(0, 1, 1, 0) {
        return None;
    }
    let extensions = instance
        .enumerate_device_extension_properties(device)
        .unwrap_or_default();
    let supported = extensions
        .iter()
        .any(|e| e.extension_name_as_c_str() == Ok(ash::ext::memory_budget::NAME));
    if !supported {
        return None;
    }
    let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
    let mut memory2 = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
    instance.get_physical_device_memory_properties2(device, &mut memory2);
    Some((budget.heap_budget, budget.heap_usage))
}
