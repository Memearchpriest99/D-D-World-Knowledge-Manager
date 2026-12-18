//! The CUDA probe (ticket 08, ADR 0007): whether CUDA can really run a model on an NVIDIA GPU that Vulkan
//! lists. The user's driver library must load, its supported CUDA version must cover the pinned build, and
//! CUDA's device must be the same GPU as Vulkan's, matched by LUID (then UUID) and never by index. The driver
//! library sits behind `CudaDriver` so tests use `FakeCudaDriver` and need no GPU.

use std::fmt;

use super::probe::GpuProbe;
use crate::backend::{Gpu, Placement, Unusable};

/// NVIDIA's PCI vendor id (what Vulkan reports).
pub const NVIDIA_VENDOR_ID: u32 = 0x10DE;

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
    /// The free device memory of the device with this ordinal, in bytes, when the driver reports it.
    fn free_memory(&self, ordinal: u32) -> Option<u64>;
}

/// A driver library that answers as given. `library` is the supported CUDA version (`12.6`), or None for a
/// library that does not load.
pub struct FakeCudaDriver {
    version: Option<CudaVersion>,
    devices: Vec<CudaDevice>,
    /// Free bytes by device ordinal; a device not listed reports none.
    free: Vec<(u32, u64)>,
}

impl FakeCudaDriver {
    pub fn new(library: Option<&str>, devices: Vec<CudaDevice>) -> FakeCudaDriver {
        FakeCudaDriver {
            version: library.and_then(CudaVersion::parse),
            devices,
            free: Vec::new(),
        }
    }

    /// The free memory each device ordinal reports.
    pub fn with_free_memory(mut self, free: Vec<(u32, u64)>) -> FakeCudaDriver {
        self.free = free;
        self
    }
}

impl CudaDriver for FakeCudaDriver {
    fn supported_version(&self) -> Option<CudaVersion> {
        self.version
    }

    fn devices(&self) -> Vec<CudaDevice> {
        self.devices.clone()
    }

    fn free_memory(&self, ordinal: u32) -> Option<u64> {
        self.free
            .iter()
            .find(|(o, _)| *o == ordinal)
            .map(|(_, bytes)| *bytes)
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

/// The user's NVIDIA driver library, `nvcuda.dll`, loaded and read through the CUDA driver API (ticket 08). It
/// is loaded for each call and released again, so a missing or broken driver is only ever a refusal.
#[cfg(windows)]
pub(crate) struct NvcudaDriver;

#[cfg(windows)]
mod library {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    /// A loaded `nvcuda.dll`, released on drop.
    pub(super) struct Nvcuda {
        module: *mut c_void,
    }

    impl Nvcuda {
        pub(super) fn load() -> Option<Nvcuda> {
            let name: Vec<u16> = "nvcuda.dll\0".encode_utf16().collect();
            // Only the system folder is searched, so a planted nvcuda.dll beside the app is never loaded.
            // SAFETY: the name is a NUL-terminated UTF-16 string that lives across the call; no file handle is passed.
            let module = unsafe {
                LoadLibraryExW(
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            };
            (!module.is_null()).then_some(Nvcuda { module })
        }

        /// The exported function `name` (NUL-terminated), as the type `F` the caller names.
        pub(super) fn function<F: Copy>(&self, name: &[u8]) -> Option<F> {
            debug_assert_eq!(
                std::mem::size_of::<F>(),
                std::mem::size_of::<*const c_void>()
            );
            // SAFETY: the module is loaded and the name is NUL-terminated; the caller names the signature.
            let proc = unsafe { GetProcAddress(self.module, name.as_ptr()) }?;
            // SAFETY: a function pointer has the size of `F`, a function pointer type the caller chose.
            Some(unsafe { std::mem::transmute_copy::<_, F>(&proc) })
        }
    }

    impl Drop for Nvcuda {
        fn drop(&mut self) {
            // SAFETY: the module was loaded by `load` and is released exactly once.
            unsafe {
                FreeLibrary(self.module);
            }
        }
    }

    pub(super) type CuInit = unsafe extern "system" fn(u32) -> i32;
    pub(super) type CuDriverGetVersion = unsafe extern "system" fn(*mut i32) -> i32;
    pub(super) type CuDeviceGetCount = unsafe extern "system" fn(*mut i32) -> i32;
    pub(super) type CuDeviceGet = unsafe extern "system" fn(*mut i32, i32) -> i32;
    pub(super) type CuDeviceGetName = unsafe extern "system" fn(*mut u8, i32, i32) -> i32;
    pub(super) type CuDeviceGetUuid = unsafe extern "system" fn(*mut [u8; 16], i32) -> i32;
    pub(super) type CuDeviceGetLuid = unsafe extern "system" fn(*mut [u8; 8], *mut u32, i32) -> i32;
    pub(super) type CuDevicePrimaryCtxRetain =
        unsafe extern "system" fn(*mut *mut c_void, i32) -> i32;
    pub(super) type CuDevicePrimaryCtxRelease = unsafe extern "system" fn(i32) -> i32;
    pub(super) type CuCtxPushCurrent = unsafe extern "system" fn(*mut c_void) -> i32;
    pub(super) type CuCtxPopCurrent = unsafe extern "system" fn(*mut *mut c_void) -> i32;
    pub(super) type CuMemGetInfo = unsafe extern "system" fn(*mut usize, *mut usize) -> i32;
}

#[cfg(windows)]
impl CudaDriver for NvcudaDriver {
    fn supported_version(&self) -> Option<CudaVersion> {
        use library::*;
        let nv = Nvcuda::load()?;
        let init: CuInit = nv.function(b"cuInit\0")?;
        let version: CuDriverGetVersion = nv.function(b"cuDriverGetVersion\0")?;
        let mut value = 0i32;
        // SAFETY: the driver's own functions, called with valid pointers to locals.
        unsafe {
            if init(0) != 0 || version(&mut value) != 0 {
                return None;
            }
        }
        // CUDA encodes the version as 1000 * major + 10 * minor.
        Some(CudaVersion {
            major: (value / 1000) as u32,
            minor: ((value % 1000) / 10) as u32,
        })
    }

    fn free_memory(&self, ordinal: u32) -> Option<u64> {
        use library::*;
        let nv = Nvcuda::load()?;
        let init: CuInit = nv.function(b"cuInit\0")?;
        let get: CuDeviceGet = nv.function(b"cuDeviceGet\0")?;
        let retain: CuDevicePrimaryCtxRetain = nv.function(b"cuDevicePrimaryCtxRetain\0")?;
        let release: CuDevicePrimaryCtxRelease = nv
            .function(b"cuDevicePrimaryCtxRelease_v2\0")
            .or_else(|| nv.function(b"cuDevicePrimaryCtxRelease\0"))?;
        let push: CuCtxPushCurrent = nv
            .function(b"cuCtxPushCurrent_v2\0")
            .or_else(|| nv.function(b"cuCtxPushCurrent\0"))?;
        let pop: CuCtxPopCurrent = nv
            .function(b"cuCtxPopCurrent_v2\0")
            .or_else(|| nv.function(b"cuCtxPopCurrent\0"))?;
        let mem: CuMemGetInfo = nv
            .function(b"cuMemGetInfo_v2\0")
            .or_else(|| nv.function(b"cuMemGetInfo\0"))?;
        // SAFETY: the driver's own functions, each called with pointers to locals of the type it writes. The
        // primary context is retained for the reading and released again, so the probe leaves no context.
        unsafe {
            if init(0) != 0 {
                return None;
            }
            let mut device = 0i32;
            if get(&mut device, ordinal as i32) != 0 {
                return None;
            }
            let mut ctx: *mut std::ffi::c_void = std::ptr::null_mut();
            if retain(&mut ctx, device) != 0 {
                return None;
            }
            let mut free = 0usize;
            let mut total = 0usize;
            let mut previous: *mut std::ffi::c_void = std::ptr::null_mut();
            let read = push(ctx) == 0 && {
                let ok = mem(&mut free, &mut total) == 0;
                pop(&mut previous);
                ok
            };
            release(device);
            read.then_some(free as u64)
        }
    }

    fn devices(&self) -> Vec<CudaDevice> {
        use library::*;
        let Some(nv) = Nvcuda::load() else {
            return Vec::new();
        };
        let (Some(init), Some(count_fn), Some(get), Some(name_fn)) = (
            nv.function::<CuInit>(b"cuInit\0"),
            nv.function::<CuDeviceGetCount>(b"cuDeviceGetCount\0"),
            nv.function::<CuDeviceGet>(b"cuDeviceGet\0"),
            nv.function::<CuDeviceGetName>(b"cuDeviceGetName\0"),
        ) else {
            return Vec::new();
        };
        let uuid_fn = nv
            .function::<CuDeviceGetUuid>(b"cuDeviceGetUuid_v2\0")
            .or_else(|| nv.function::<CuDeviceGetUuid>(b"cuDeviceGetUuid\0"));
        let luid_fn = nv.function::<CuDeviceGetLuid>(b"cuDeviceGetLuid\0");
        let mut out = Vec::new();
        // SAFETY: every call passes pointers to locals or buffers of the size the driver writes.
        unsafe {
            if init(0) != 0 {
                return out;
            }
            let mut count = 0i32;
            if count_fn(&mut count) != 0 {
                return out;
            }
            for ordinal in 0..count {
                let mut device = 0i32;
                if get(&mut device, ordinal) != 0 {
                    continue;
                }
                let mut buffer = [0u8; 256];
                let name = if name_fn(buffer.as_mut_ptr(), buffer.len() as i32, device) == 0 {
                    let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
                    String::from_utf8_lossy(&buffer[..end]).into_owned()
                } else {
                    String::new()
                };
                let uuid = uuid_fn.and_then(|f| {
                    let mut bytes = [0u8; 16];
                    (f(&mut bytes, device) == 0).then(|| diagnostics::uuid_text(bytes))
                });
                let luid = luid_fn.and_then(|f| {
                    let mut bytes = [0u8; 8];
                    let mut node_mask = 0u32;
                    (f(&mut bytes, &mut node_mask, device) == 0).then(|| {
                        let mut eight = [0u8; 8];
                        eight.copy_from_slice(&bytes);
                        diagnostics::luid_text(eight)
                    })
                });
                out.push(CudaDevice {
                    ordinal: ordinal as u32,
                    name,
                    luid,
                    uuid,
                });
            }
        }
        out
    }
}

/// Off Windows there is no `nvcuda.dll`: CUDA is always refused.
#[cfg(not(windows))]
pub(crate) struct NvcudaDriver;

#[cfg(not(windows))]
impl CudaDriver for NvcudaDriver {
    fn supported_version(&self) -> Option<CudaVersion> {
        None
    }

    fn devices(&self) -> Vec<CudaDevice> {
        Vec::new()
    }

    fn free_memory(&self, _ordinal: u32) -> Option<u64> {
        None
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

impl CudaProbe {
    /// The free device memory of the CUDA device with this ordinal, when the driver reports it (ticket 09).
    pub fn free_memory(&self, ordinal: u32) -> Option<u64> {
        self.driver.free_memory(ordinal)
    }
}

impl GpuProbe for CudaProbe {
    fn devices(&self) -> Vec<Gpu> {
        Vec::new()
    }

    fn free_now(&self, index: u32) -> Option<u64> {
        self.free_memory(index)
    }

    fn usable(&self, gpu: &Gpu) -> Result<Placement, Unusable> {
        usable(self.driver.as_ref(), self.required, gpu)
    }
}
