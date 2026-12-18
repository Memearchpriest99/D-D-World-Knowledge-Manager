//! The CUDA probe (ticket 08, ADR 0007): whether CUDA can really run a model on an NVIDIA GPU that Vulkan
//! lists. The user's driver library must load, its supported CUDA version must cover the pinned build, and
//! CUDA's device must be the same GPU as Vulkan's, matched by LUID (then UUID) and never by index. The driver
//! library sits behind `CudaDriver` so tests use `FakeCudaDriver` and need no GPU.

use std::fmt;

use super::probe::GpuProbe;
use crate::backend::{Gpu, Placement, Unusable};

/// NVIDIA's PCI vendor id (what Vulkan reports).
pub const NVIDIA_VENDOR_ID: u32 = 0x10DE;

/// The CUDA version the pinned CUDA build is made with. A driver must support at least this. Ticket 09 ships
/// the CUDA assets built against it; until then no CUDA backend is in the shipped data.
pub const PINNED_CUDA_VERSION: CudaVersion = CudaVersion { major: 12, minor: 4 };

/// A CUDA version as `major.minor`, ordered by major then minor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CudaVersion {
    pub major: u32,
    pub minor: u32,
}

impl CudaVersion {
    /// `12.4` gives 12.4; anything else gives None.
    pub fn parse(text: &str) -> Option<CudaVersion> {
        let (major, minor) = text.trim().split_once('.')?;
        Some(CudaVersion {
            major: major.parse().ok()?,
            minor: minor.parse().ok()?,
        })
    }
}

impl fmt::Display for CudaVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// One device as CUDA lists it: the ordinal CUDA gives it, and the identifiers that match it to Vulkan's
/// entry. LUID and UUID use the same text as `Gpu::luid` and `Gpu::uuid`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CudaDevice {
    pub ordinal: u32,
    pub name: String,
    pub luid: Option<String>,
    pub uuid: Option<String>,
}

/// The NVIDIA driver library as CUDA sees it. The real one loads the user's `nvcuda.dll`; tests use
/// `FakeCudaDriver`.
pub trait CudaDriver: Send + Sync {
    /// The CUDA version the driver supports, or None when its library does not load.
    fn supported_version(&self) -> Option<CudaVersion>;
    /// Every CUDA device, each with its ordinal.
    fn devices(&self) -> Vec<CudaDevice>;
}

/// A driver library that answers as given. `library` is the supported CUDA version (`12.6`), or None for a
/// library that does not load.
pub struct FakeCudaDriver {
    version: Option<CudaVersion>,
    devices: Vec<CudaDevice>,
}

impl FakeCudaDriver {
    pub fn new(library: Option<&str>, devices: Vec<CudaDevice>) -> FakeCudaDriver {
        FakeCudaDriver {
            version: library.and_then(CudaVersion::parse),
            devices,
        }
    }
}

impl CudaDriver for FakeCudaDriver {
    fn supported_version(&self) -> Option<CudaVersion> {
        self.version
    }

    fn devices(&self) -> Vec<CudaDevice> {
        self.devices.clone()
    }
}

/// Whether CUDA can run on this GPU, and where: the rules of ticket 08, in order. The first failing rule is
/// the reason.
pub(crate) fn usable(
    driver: &dyn CudaDriver,
    required: CudaVersion,
    gpu: &Gpu,
) -> Result<Placement, Unusable> {
    if gpu.vendor_id != NVIDIA_VENDOR_ID {
        return Err(Unusable::NotNvidia);
    }
    let supported = driver.supported_version().ok_or(Unusable::LibraryMissing)?;
    if supported < required {
        return Err(Unusable::DriverTooOld {
            driver_cuda: supported.to_string(),
            required: required.to_string(),
        });
    }
    let device = driver
        .devices()
        .into_iter()
        .find(|d| matches_gpu(d, gpu))
        .ok_or(Unusable::NoMatchingDevice)?;
    Ok(Placement {
        device_index: device.ordinal,
        gpu: gpu.clone(),
    })
}

/// The CUDA device is this GPU when their LUIDs match; without a LUID on either side, their UUIDs.
fn matches_gpu(device: &CudaDevice, gpu: &Gpu) -> bool {
    match (&device.luid, &gpu.luid) {
        (Some(a), Some(b)) => a == b,
        _ => match (&device.uuid, &gpu.uuid) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        },
    }
}

/// The CUDA probe: `usable` over a driver library. It lists no GPUs of its own; the supervisor's inventory
/// is Vulkan's (ticket 08).
pub struct CudaProbe {
    driver: Box<dyn CudaDriver>,
    required: CudaVersion,
}

impl CudaProbe {
    pub fn new(driver: Box<dyn CudaDriver>, required: CudaVersion) -> CudaProbe {
        CudaProbe { driver, required }
    }
}

impl GpuProbe for CudaProbe {
    fn devices(&self) -> Vec<Gpu> {
        Vec::new()
    }

    fn free_now(&self, _index: u32) -> Option<u64> {
        None
    }

    fn usable(&self, gpu: &Gpu) -> Result<Placement, Unusable> {
        usable(self.driver.as_ref(), self.required, gpu)
    }
}
