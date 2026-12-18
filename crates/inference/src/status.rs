//! What the supervisor reports: its state, why AI is unavailable, and notices for the DM. These are the
//! values the Tauri commands return (camelCase), and the UI turns them into words (src/ai.ts).

use serde::Serialize;

use crate::backend::{Gpu, MemorySource, Unusable};
use crate::benchmark::BenchmarkReport;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AiState {
    /// Choosing a GPU and loading, or not yet started.
    Starting,
    Ready,
    /// AI is off; `unavailable` says why and the rule-based fallbacks apply.
    Unavailable,
}

/// Why AI is unavailable. Every case shows the persistent banner, which links to the GPU picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Unavailable {
    /// No Vulkan GPU was found.
    NoGpu,
    /// Every inference backend refuses this GPU (ticket 08); the panel shows each reason.
    NoUsableBackend {
        device: String,
    },
    /// No tier fits the budget on this device.
    NothingFits {
        device: String,
        free_bytes: u64,
        /// The free memory the smallest tier needs.
        needed_free_bytes: u64,
    },
    /// The device crashed twice in a row while loading; it stays off until retried from the picker.
    DeviceFailed {
        device: String,
    },
    /// The last load crashed (once).
    LoadCrashed {
        device: String,
        exit: Option<i32>,
    },
    /// The load failed without a crash.
    LoadFailed {
        device: String,
        detail: String,
    },
    /// The inference engine is not installed.
    EngineMissing,
    /// No tier's model files are installed; `file` is one that is missing.
    ModelMissing {
        file: String,
    },
    ChecksumMismatch {
        file: String,
    },
    /// The first-run self-test failed. There is no CPU fallback.
    SelfTestFailed {
        device: String,
        detail: String,
    },
    /// The inference engine stopped while running.
    Crashed {
        exit: Option<i32>,
    },
}

impl Unavailable {
    /// A code word for the log.
    pub fn kind(&self) -> &'static str {
        match self {
            Unavailable::NoGpu => "NoGpu",
            Unavailable::NoUsableBackend { .. } => "NoUsableBackend",
            Unavailable::NothingFits { .. } => "NothingFits",
            Unavailable::DeviceFailed { .. } => "DeviceFailed",
            Unavailable::LoadCrashed { .. } => "LoadCrashed",
            Unavailable::LoadFailed { .. } => "LoadFailed",
            Unavailable::EngineMissing => "EngineMissing",
            Unavailable::ModelMissing { .. } => "ModelMissing",
            Unavailable::ChecksumMismatch { .. } => "ChecksumMismatch",
            Unavailable::SelfTestFailed { .. } => "SelfTestFailed",
            Unavailable::Crashed { .. } => "Crashed",
        }
    }
}

/// Something the DM should know while AI works.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Notice {
    /// The device's free memory forced a smaller tier than the largest.
    SmallerTier {
        tier: String,
        device: String,
        free_bytes: u64,
    },
    /// The saved GPU is not present; the default is used instead.
    DeviceGone { saved: String, using: String },
    /// Other programs hold `bytes` of the GPU's memory, more than a quarter of it or enough to make the tier
    /// smaller (ticket 31). `changed_tier` says it made the tier smaller. Carries no process name, path or id.
    OtherPrograms { bytes: u64, changed_tier: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TierSummary {
    pub id: String,
    pub label: String,
}

/// One inference backend as the AI panel shows the choice for the GPU in use (ticket 08).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendChoice {
    pub id: String,
    pub label: String,
    /// This is the backend the GPU runs on.
    pub chosen: bool,
    /// Why this backend cannot run on the GPU; None when it can.
    pub unusable: Option<Unusable>,
    /// The GPU's index in this backend's own numbering (Vulkan's index, or CUDA's ordinal); None when unusable.
    pub device_index: Option<u32>,
    /// Where the free memory for this GPU comes from, for a backend that reads it from more than one place (CUDA,
    /// ticket 25). None for the others.
    pub memory_source: Option<MemorySource>,
}

/// The supervisor's state as the UI shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub state: AiState,
    pub unavailable: Option<Unavailable>,
    pub tier: Option<TierSummary>,
    /// The GPU in use or last tried.
    pub device: Option<Gpu>,
    pub budget_bytes: Option<u64>,
    pub notices: Vec<Notice>,
    /// The backend the GPU runs on, such as `cuda` or `vulkan` (ticket 08).
    pub backend: Option<String>,
    /// Every backend, in preference order, with whether it can run the GPU and why not (ticket 08).
    pub backends: Vec<BackendChoice>,
    /// The backend benchmark for the GPU in use (ticket 11). None when the GPU has one usable backend.
    pub benchmark: Option<BenchmarkReport>,
}

impl AiStatus {
    pub(crate) fn starting() -> AiStatus {
        AiStatus {
            state: AiState::Starting,
            unavailable: None,
            tier: None,
            device: None,
            budget_bytes: None,
            notices: Vec::new(),
            backend: None,
            backends: Vec::new(),
            benchmark: None,
        }
    }
}

/// One row of the GPU picker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickerDevice {
    #[serde(flatten)]
    pub gpu: Gpu,
    /// The device AI uses (or will use).
    pub selected: bool,
    /// Crashed twice while loading; offer Retry.
    pub failed: bool,
    /// The largest tier that fits this device's budget now, if any.
    pub fits: Option<TierSummary>,
}
