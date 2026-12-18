//! The Vulkan probe (ADR 0007): the GPUs Vulkan enumerates, and their free device-local memory from
//! VK_EXT_memory_budget where the driver reports it.

use diagnostics::{vulkan_devices, GpuDevice};

use super::probe::GpuProbe;
use crate::backend::Gpu;

/// A Vulkan device as the picker and budget see it: its largest device-local heap.
pub fn gpu_from_device(device: &GpuDevice) -> Option<Gpu> {
    if device.device_type == "cpu" {
        return None;
    }
    let heap = device
        .heaps
        .iter()
        .filter(|h| h.device_local)
        .max_by_key(|h| h.size_bytes)?;
    let free = device.free_device_local_bytes();
    Some(Gpu {
        key: format!(
            "{:04x}:{:04x}:{}",
            device.vendor_id, device.device_id, device.name
        ),
        index: device.index,
        name: device.name.clone(),
        integrated: device.integrated,
        device_local_bytes: heap.size_bytes,
        vendor_id: device.vendor_id,
        luid: device.luid.clone(),
        uuid: device.uuid.clone(),
        driver_version: device.driver_version.clone(),
        free_bytes: free.unwrap_or(heap.size_bytes),
        free_measured: free.is_some(),
    })
}

/// The GPUs a test lists in place of Vulkan's, each with the free memory it was given (ticket 30). The app never
/// builds one; `SidecarBackend::with_listed_gpus` does, so the end-to-end tests run on any machine.
pub(crate) struct ListedGpus(pub Vec<Gpu>);

impl GpuProbe for ListedGpus {
    fn devices(&self) -> Vec<Gpu> {
        self.0.clone()
    }

    fn free_now(&self, index: u32) -> Option<u64> {
        self.0
            .iter()
            .find(|g| g.index == index)
            .map(|g| g.free_bytes)
    }
}

/// Reads Vulkan's physical devices. Each call probes the driver afresh.
pub(crate) struct VulkanProbe;

impl GpuProbe for VulkanProbe {
    fn devices(&self) -> Vec<Gpu> {
        vulkan_devices()
            .iter()
            .filter_map(gpu_from_device)
            .collect()
    }

    fn free_now(&self, index: u32) -> Option<u64> {
        vulkan_devices()
            .iter()
            .find(|d| d.index == index)
            .and_then(gpu_from_device)
            .filter(|g| g.free_measured)
            .map(|g| g.free_bytes)
    }
}
