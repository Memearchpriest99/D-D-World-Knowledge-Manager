//! The GPU probe of one inference backend: which GPUs it can run on, and how much device memory each has
//! free now. Adding a backend means adding a probe here and an entry in the tier file (ticket 07).

use crate::backend::{Gpu, Placement, Unusable};

/// Lists a backend's GPUs and reads their free memory.
pub(crate) trait GpuProbe: Send + Sync {
    /// Every GPU the backend can run a model on, with its free memory now.
    fn devices(&self) -> Vec<Gpu>;
    /// Free device-local memory of the GPU at this index, when the driver reports it.
    fn free_now(&self, index: u32) -> Option<u64>;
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

/// The probe for a backend id from the tier file, or None when no probe is built for it.
pub(crate) fn probe_for(backend: &str) -> Option<Box<dyn GpuProbe>> {
    match backend {
        "vulkan" => Some(Box::new(super::vulkan::VulkanProbe)),
        "cuda" => Some(Box::new(super::cuda::CudaProbe::new(
            Box::new(super::cuda::NvcudaDriver),
            super::cuda::PINNED_CUDA_VERSION,
        ))),
        _ => None,
    }
}
