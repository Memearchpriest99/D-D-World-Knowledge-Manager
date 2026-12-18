//! The GPU probe of one inference backend: which GPUs it can run on, and how much device memory each has
//! free now. Adding a backend means adding a probe here and an entry in the tier file (ticket 07).

use crate::backend::{Gpu, Placement, Unusable};

/// Lists a backend's GPUs and reads their free memory.
pub(crate) trait GpuProbe: Send + Sync {
    /// Every GPU the backend can run a model on, with its free memory now.
    fn devices(&self) -> Vec<Gpu>;
    /// Free device-local memory of the GPU at this index, when the driver reports it.
    fn free_now(&self, index: u32) -> Option<u64>;
    /// Where this GPU's free memory comes from, for a backend that has more than one source (ticket 25).
    fn memory_source(&self, _gpu: &Gpu) -> Option<crate::backend::MemorySource> {
        None
    }
    /// The device's memory in use, when the driver reports it (ticket 31). None by default.
    fn memory_use(&self, _gpu: &Gpu) -> Option<crate::backend::MemoryUse> {
        None
    }
    /// Whether the backend can run a model on this GPU, and where. The default is the GPUs `devices` lists.
    fn usable(&self, gpu: &Gpu) -> Result<Placement, Unusable> {
        self.devices()
            .into_iter()
            .find(|g| g.key == gpu.key)
            .map(|g| Placement {
                device_index: g.index,
                gpu: g,
            })
            .ok_or(Unusable::NotListed)
    }
}

/// The probe for a backend of the tier file, or None when no probe is built for it. The CUDA probe needs the
/// CUDA version the backend's build was made with, which the tier file records (ticket 09).
pub(crate) fn probe_for(spec: &world_engine::BackendTiers) -> Option<Box<dyn GpuProbe>> {
    match spec.id.as_str() {
        "vulkan" => Some(Box::new(super::vulkan::VulkanProbe)),
        "cuda" => {
            let required = super::cuda::CudaVersion::parse(spec.cuda_version.as_deref()?)?;
            Some(Box::new(super::cuda::CudaProbe::with_nvml(
                Box::new(super::cuda::NvcudaDriver),
                required,
                Some(Box::new(super::cuda::NvmlLibrary)),
            )))
        }
        _ => None,
    }
}
