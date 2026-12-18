//! The CUDA probe (ticket 08, ADR 0007): whether CUDA can really run a model on an NVIDIA GPU that Vulkan
//! lists. The user's driver library must load, its supported CUDA version must cover the pinned build, and
//! CUDA's device must be the same GPU as Vulkan's, matched by LUID (then UUID) and never by index. The driver
//! library sits behind `CudaDriver` so tests use `FakeCudaDriver` and need no GPU.

use std::fmt;

use super::probe::GpuProbe;
use crate::backend::{Gpu, MemorySource, MemoryUse, Placement, Unusable};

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

/// One GPU's device memory as NVML reports it, in bytes (ticket 25).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceMemory {
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

/// NVIDIA's management library (NVML, ticket 25), read for a GPU's device memory by its UUID. It ships with the
/// user's driver and is never bundled (ADR 0013). The real one loads `nvml.dll`; tests use `FakeNvml`.
pub trait Nvml: Send + Sync {
    /// The memory of the GPU with this UUID (the text `CudaDevice::uuid` uses), or None when NVML is not
    /// available or does not list the GPU.
    fn memory(&self, uuid: &str) -> Option<DeviceMemory>;
}

/// An NVML that answers from a table of UUIDs. Clones share the table, so a test can change a figure after the
/// probe is built, as a load does.
#[derive(Clone, Default)]
pub struct FakeNvml {
    devices: std::sync::Arc<std::sync::Mutex<Vec<(String, DeviceMemory)>>>,
}

impl FakeNvml {
    pub fn new(devices: Vec<(&str, DeviceMemory)>) -> FakeNvml {
        FakeNvml {
            devices: std::sync::Arc::new(std::sync::Mutex::new(
                devices
                    .into_iter()
                    .map(|(uuid, memory)| (uuid.to_string(), memory))
                    .collect(),
            )),
        }
    }

    /// Sets the free memory of the GPU with this UUID; its used memory follows from the total.
    pub fn set_free(&self, uuid: &str, free: u64) {
        let mut devices = self.devices.lock().unwrap_or_else(|e| e.into_inner());
        for (listed, memory) in devices.iter_mut() {
            if listed == uuid {
                memory.free = free;
                memory.used = memory.total - free;
            }
        }
    }
}

impl Nvml for FakeNvml {
    fn memory(&self, uuid: &str) -> Option<DeviceMemory> {
        self.devices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(listed, _)| listed == uuid)
            .map(|(_, memory)| *memory)
    }
}

/// The CUDA device that is this GPU, when CUDA can run on it: the rules of ticket 08, in order. The first failing
/// rule is the reason.
fn matched_device(
    driver: &dyn CudaDriver,
    required: CudaVersion,
    gpu: &Gpu,
) -> Result<CudaDevice, Unusable> {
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
    driver
        .devices()
        .into_iter()
        .find(|d| matches_gpu(d, gpu))
        .ok_or(Unusable::NoMatchingDevice)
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

    /// A DLL loaded from the system folder, released on drop.
    pub(super) struct SystemLibrary {
        module: *mut c_void,
    }

    impl SystemLibrary {
        /// Loads `name` (such as `nvcuda.dll`) from the system folder only, so a planted copy beside the app is
        /// never loaded.
        pub(super) fn load(name: &str) -> Option<SystemLibrary> {
            let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: the name is a NUL-terminated UTF-16 string that lives across the call; no file handle is passed.
            let module = unsafe {
                LoadLibraryExW(
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            };
            (!module.is_null()).then_some(SystemLibrary { module })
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

    impl Drop for SystemLibrary {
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

    /// NVML's `nvmlMemory_t`: device memory in bytes.
    #[repr(C)]
    pub(super) struct NvmlMemory {
        pub total: u64,
        pub free: u64,
        pub used: u64,
    }
    pub(super) type NvmlInit = unsafe extern "system" fn() -> u32;
    pub(super) type NvmlShutdown = unsafe extern "system" fn() -> u32;
    pub(super) type NvmlDeviceGetHandleByUuid =
        unsafe extern "system" fn(*const u8, *mut *mut c_void) -> u32;
    pub(super) type NvmlDeviceGetMemoryInfo =
        unsafe extern "system" fn(*mut c_void, *mut NvmlMemory) -> u32;
}

#[cfg(windows)]
impl CudaDriver for NvcudaDriver {
    fn supported_version(&self) -> Option<CudaVersion> {
        use library::*;
        let nv = SystemLibrary::load("nvcuda.dll")?;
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
        let nv = SystemLibrary::load("nvcuda.dll")?;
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
        let Some(nv) = SystemLibrary::load("nvcuda.dll") else {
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

/// NVIDIA's management library, `nvml.dll`, read for a GPU's device memory by its UUID (ticket 25). It comes with the
/// user's driver and is loaded from the system folder only; like `nvcuda.dll` it is loaded and released for each
/// read, so a missing library is only ever None (no NVML: the driver's and Vulkan's readings stand).
pub(crate) struct NvmlLibrary;

#[cfg(windows)]
impl Nvml for NvmlLibrary {
    fn memory(&self, uuid: &str) -> Option<DeviceMemory> {
        use library::*;
        let nv = SystemLibrary::load("nvml.dll")?;
        let init: NvmlInit = nv.function(b"nvmlInit_v2\0")?;
        let shutdown: NvmlShutdown = nv.function(b"nvmlShutdown\0")?;
        let by_uuid: NvmlDeviceGetHandleByUuid = nv.function(b"nvmlDeviceGetHandleByUUID\0")?;
        let memory_of: NvmlDeviceGetMemoryInfo = nv.function(b"nvmlDeviceGetMemoryInfo\0")?;
        // NVML takes the `GPU-` form that nvidia-smi prints; the device list carries the bare form.
        let text = if uuid.starts_with("GPU-") {
            uuid.to_string()
        } else {
            format!("GPU-{uuid}")
        };
        let c_uuid = std::ffi::CString::new(text).ok()?;
        let mut info = NvmlMemory {
            total: 0,
            free: 0,
            used: 0,
        };
        // SAFETY: NVML's own functions. Each call passes a NUL-terminated UUID, a handle the previous call wrote, and
        // a pointer to a local of the struct NVML writes. NVML is initialised and shut down around the reads (0 is NVML_SUCCESS).
        let read = unsafe {
            if init() != 0 {
                return None;
            }
            let mut device: *mut std::ffi::c_void = std::ptr::null_mut();
            let found = by_uuid(c_uuid.as_ptr().cast(), &mut device) == 0
                && memory_of(device, &mut info) == 0;
            shutdown();
            found
        };
        read.then_some(DeviceMemory {
            total: info.total,
            free: info.free,
            used: info.used,
        })
    }
}

#[cfg(not(windows))]
impl Nvml for NvmlLibrary {
    fn memory(&self, _uuid: &str) -> Option<DeviceMemory> {
        None
    }
}

/// The CUDA probe: `usable` over a driver library. It lists no GPUs of its own; the supervisor's inventory
/// is Vulkan's (ticket 08).
pub struct CudaProbe {
    driver: Box<dyn CudaDriver>,
    required: CudaVersion,
    /// NVML, when the app has it (ticket 25). None keeps the driver's and Vulkan's readings.
    nvml: Option<Box<dyn Nvml>>,
}

impl CudaProbe {
    pub fn new(driver: Box<dyn CudaDriver>, required: CudaVersion) -> CudaProbe {
        CudaProbe::with_nvml(driver, required, None)
    }

    pub fn with_nvml(
        driver: Box<dyn CudaDriver>,
        required: CudaVersion,
        nvml: Option<Box<dyn Nvml>>,
    ) -> CudaProbe {
        CudaProbe {
            driver,
            required,
            nvml,
        }
    }
}

impl CudaProbe {
    /// The free device memory of the CUDA device with this ordinal (ticket 09). NVML's figure for the device
    /// when NVML has it (ticket 25); else the driver's, which can read stale around a load.
    pub fn free_memory(&self, ordinal: u32) -> Option<u64> {
        if self.nvml.is_some() {
            let device = self
                .driver
                .devices()
                .into_iter()
                .find(|d| d.ordinal == ordinal);
            if let Some(memory) = device.and_then(|d| self.memory_of(&d)) {
                return Some(memory.free);
            }
        }
        self.driver.free_memory(ordinal)
    }

    /// NVML's memory for this CUDA device, matched by its UUID. None without NVML or without a UUID.
    fn memory_of(&self, device: &CudaDevice) -> Option<DeviceMemory> {
        self.nvml.as_ref()?.memory(device.uuid.as_deref()?)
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
        let device = matched_device(self.driver.as_ref(), self.required, gpu)?;
        let mut gpu = gpu.clone();
        // The budget's free figure is NVML's when NVML lists the device (ticket 25).
        if let Some(memory) = self.memory_of(&device) {
            gpu.free_bytes = memory.free;
            gpu.free_measured = true;
        }
        Ok(Placement {
            device_index: device.ordinal,
            gpu,
        })
    }

    fn memory_source(&self, gpu: &Gpu) -> Option<MemorySource> {
        let device = matched_device(self.driver.as_ref(), self.required, gpu).ok()?;
        Some(if self.memory_of(&device).is_some() {
            MemorySource::Nvml
        } else {
            MemorySource::Unavailable
        })
    }

    /// NVML's total and used memory for this GPU's CUDA device (ticket 31). None without NVML.
    fn memory_use(&self, gpu: &Gpu) -> Option<MemoryUse> {
        let device = matched_device(self.driver.as_ref(), self.required, gpu).ok()?;
        let memory = self.memory_of(&device)?;
        Some(MemoryUse {
            total: memory.total,
            used: memory.used,
        })
    }
}
