//! The backend trait: the one seam between the app and whatever runs the model. The sidecar
//! (llama.cpp's server, ADR 0022) implements it for real; `FakeBackend` implements it for tests, the e2e
//! build and CI.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use world_engine::{Model, ModelTier};

use crate::benchmark::{benchmark_texts, RunTiming, GENERATION_TOKENS, PROMPT};

/// One GPU as the picker shows it and the budget reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    /// Stable across launches (vendor, device and name), so the saved choice survives a reorder.
    pub key: String,
    /// Vulkan's physical-device index, which the sidecar is given.
    pub index: u32,
    pub name: String,
    /// Shares system memory.
    pub integrated: bool,
    /// The size of the device-local heap.
    pub device_local_bytes: u64,
    /// The vendor's PCI id (NVIDIA is 0x10DE). CUDA runs only on NVIDIA GPUs (ticket 08).
    pub vendor_id: u32,
    /// The adapter LUID as Windows names it, and the device UUID, both from Vulkan. CUDA matches its device
    /// to this GPU by them, never by index (ticket 08).
    pub luid: Option<String>,
    /// Kept in memory for CUDA's matching only. Never serialised: logs and the diagnostic bundle must not
    /// carry it (ADR 0021).
    #[serde(skip)]
    pub uuid: Option<String>,
    /// The driver's version text. A self-test failure is remembered only for this driver (ticket 08).
    pub driver_version: String,
    /// Free device-local memory now. Measured with VK_EXT_memory_budget when `free_measured`; else the heap
    /// size, which overstates it.
    pub free_bytes: u64,
    pub free_measured: bool,
}

/// Why a backend cannot run a model on a GPU (ticket 08). The AI panel shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Unusable {
    /// The backend does not list this GPU.
    NotListed,
    /// CUDA runs only on NVIDIA GPUs.
    NotNvidia,
    /// The NVIDIA driver library (nvcuda.dll) did not load.
    LibraryMissing,
    /// The driver supports an older CUDA version than the backend's pinned build.
    DriverTooOld {
        driver_cuda: String,
        required: String,
    },
    /// CUDA lists no device with this GPU's LUID or UUID.
    NoMatchingDevice,
    /// The first-run self-test failed on this GPU with this driver, so the backend is skipped.
    SelfTestFailed { detail: String },
    /// A model load failed (not a self-test) or the backend stopped while loading, on this GPU with this driver,
    /// so the backend is skipped until the driver changes (ticket 27).
    LoadFailed { detail: String },
    /// The backend stopped while loading a model on this GPU this many times in a row, so it is skipped until
    /// Retry from the picker (ticket 08).
    LoadCrashed { attempts: u32 },
    /// The hidden developer setting names another backend, so this one is not used.
    Overridden { backend: String },
}

/// Where a usable backend runs a GPU: the index its server is given, and the GPU as that backend measures
/// it (its own free memory, ticket 08).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub device_index: u32,
    pub gpu: Gpu,
}

/// Where a CUDA GPU's free memory and load measurement come from (ticket 25). Other backends have none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MemorySource {
    /// NVIDIA's management library, matched to the GPU by UUID.
    Nvml,
    /// NVML is not available for this GPU, so the free memory is Vulkan's reading and a load is measured by
    /// the CUDA driver, which can miss memory other programs hold.
    Unavailable,
}

/// A device's memory in use, as the driver's management library reports it (ticket 31). Only NVML does, for CUDA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryUse {
    /// The device's memory in all, in bytes.
    pub total: u64,
    /// The memory in use on the device, in bytes: this app's and other programs'.
    pub used: u64,
}

/// What to load: the tier's two models on one GPU, within a budget.
#[derive(Clone, Debug)]
pub struct LoadPlan {
    pub gpu: Gpu,
    /// The GPU's index in the backend's own numbering (Vulkan's, or CUDA's ordinal), which the server is given.
    pub device_index: u32,
    pub tier: ModelTier,
    pub generation: Model,
    pub embedding: Model,
    pub budget_bytes: u64,
}

/// What a load reports back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// Device memory the load took, measured after it (VK_EXT_memory_budget). None when it cannot be
    /// measured; the estimate from the tier file then stands.
    pub device_bytes_used: Option<u64>,
    /// Each model file that was loaded, for the log.
    pub models: Vec<LoadedModel>,
}

/// One loaded model file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedModel {
    /// `generation` or `embedding`.
    pub role: String,
    pub path: String,
    pub size_bytes: u64,
    /// The file's sha256 as checked at load.
    pub sha256: String,
    /// From starting the load to the model answering.
    pub load_ms: u64,
}

/// One chat message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Message {
    /// `system`, `user` or `assistant`.
    pub role: String,
    pub content: String,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Message {
            role: "system".into(),
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Message {
            role: "user".into(),
            content: content.into(),
        }
    }
}

/// A generation request.
#[derive(Clone, Debug, PartialEq)]
pub struct GenerateRequest {
    /// What the request is for, a code word such as `chat`, `proposal.predicate` or `self-test`. Logged,
    /// and the fake backend keys its canned replies by it.
    pub kind: String,
    pub messages: Vec<Message>,
    pub max_tokens: u32,
    /// Constrains the reply to JSON matching this schema (constrained decoding).
    pub json_schema: Option<serde_json::Value>,
    /// The sampling temperature. None keeps the default: 0 for a schema-constrained reply, 0.6 otherwise.
    pub temperature: Option<f64>,
}

impl GenerateRequest {
    pub fn chat(kind: impl Into<String>, messages: Vec<Message>, max_tokens: u32) -> Self {
        GenerateRequest {
            kind: kind.into(),
            messages,
            max_tokens,
            json_schema: None,
            temperature: None,
        }
    }
}

/// A finished (or cancelled) generation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    pub tokens: u32,
    /// From the request to the first token.
    pub first_token: Option<Duration>,
    pub total: Duration,
    pub cancelled: bool,
}

/// Cancels a generation or a load from another thread, or when its deadline passes (ticket 28: the benchmark's
/// limit is a deadline, so a slow load or reply is abandoned while it waits). Cheap to clone; clones share the flag.
#[derive(Clone, Debug, Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    deadline: Option<Instant>,
}

impl Cancel {
    pub fn new() -> Self {
        Cancel::default()
    }
    /// Cancelled once `deadline` has passed, or when `cancel` is called.
    pub fn with_deadline(deadline: Instant) -> Self {
        Cancel {
            flag: Arc::new(AtomicBool::new(false)),
            deadline: Some(deadline),
        }
    }
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }
    /// Cancelled by `cancel`, or past the deadline.
    pub fn is_cancelled(&self) -> bool {
        self.is_requested() || self.is_expired()
    }
    /// Cancelled by a call to `cancel`, not by the clock.
    pub fn is_requested(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
    /// Past the deadline, if there is one.
    pub fn is_expired(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }
}

/// Waits up to `total`, checking `cancel` as it goes. True when the time ran out, false when cancelled first.
/// A fake's stand-in for a load or a reply that takes time.
pub(crate) fn wait_cancellable(total: Duration, cancel: &Cancel) -> bool {
    let started = Instant::now();
    while started.elapsed() < total {
        if cancel.is_cancelled() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5).min(total));
    }
    !cancel.is_cancelled()
}

/// Why a backend call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendError {
    /// No model is loaded.
    NotLoaded,
    /// The inference engine (llama-server) is not installed.
    EngineMissing,
    /// A model file is not in the model folder.
    ModelMissing { file: String },
    /// A model file's sha256 is not the one in the tier file.
    ChecksumMismatch { file: String },
    /// The load failed without the process dying (for example it never became ready).
    LoadFailed { detail: String },
    /// The sidecar process died. `exit` is its exit code when it has one, and `output` the last lines it
    /// printed (ticket 11), so a failure says why. The display text leaves the output out for the panel.
    Crashed { exit: Option<i32>, output: String },
    /// The sidecar answered with something unreadable.
    Protocol { detail: String },
    /// The load or the run was stopped by its `Cancel` (ticket 28): a request came, or the benchmark's limit passed.
    Cancelled,
}

impl BackendError {
    /// A code word for the log.
    pub fn kind(&self) -> &'static str {
        match self {
            BackendError::NotLoaded => "NotLoaded",
            BackendError::EngineMissing => "EngineMissing",
            BackendError::ModelMissing { .. } => "ModelMissing",
            BackendError::ChecksumMismatch { .. } => "ChecksumMismatch",
            BackendError::LoadFailed { .. } => "LoadFailed",
            BackendError::Crashed { .. } => "Crashed",
            BackendError::Protocol { .. } => "Protocol",
            BackendError::Cancelled => "Cancelled",
        }
    }
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BackendError::NotLoaded => write!(f, "no model is loaded"),
            BackendError::EngineMissing => write!(f, "the inference engine is not installed"),
            BackendError::ModelMissing { file } => write!(f, "model file {file} is missing"),
            BackendError::ChecksumMismatch { file } => {
                write!(f, "model file {file} does not match its checksum")
            }
            BackendError::LoadFailed { detail } => write!(f, "the model did not load: {detail}"),
            BackendError::Crashed {
                exit: Some(code), ..
            } => {
                write!(f, "the inference engine stopped (exit code {code})")
            }
            BackendError::Crashed { exit: None, .. } => write!(f, "the inference engine stopped"),
            BackendError::Protocol { detail } => {
                write!(
                    f,
                    "the inference engine gave an unreadable answer: {detail}"
                )
            }
            BackendError::Cancelled => write!(f, "the inference engine was stopped"),
        }
    }
}

/// Runs models. One implementation per way of running them; the supervisor (`Ai`) owns the rules
/// (budget, tiers, queueing, crash protection) and calls these one at a time.
pub trait Backend: Send + Sync {
    /// The backend's id in the tier file, such as `vulkan`. The tiers and footprints used are that entry's.
    fn id(&self) -> &str;
    /// Every GPU that could run a model, with its free memory now.
    fn devices(&self) -> Vec<Gpu>;
    /// Whether this backend can run a model on the GPU, and where. The default is the GPUs `devices` lists.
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
    /// Where this backend's free memory for the GPU comes from (ticket 25). None for a backend that has no such
    /// choice, which is every backend but CUDA.
    fn memory_source(&self, _gpu: &Gpu) -> Option<MemorySource> {
        None
    }
    /// The device's memory in use, when the backend's driver reports it (ticket 31). None for a backend that has
    /// no such reading.
    fn memory_use(&self, _gpu: &Gpu) -> Option<MemoryUse> {
        None
    }
    /// Loads both models of the plan. Replaces anything loaded before. Stops with `Cancelled` when `cancel`
    /// fires while it waits (ticket 28); a load that nothing cancels passes `Cancel::new()`.
    fn load(&self, plan: &LoadPlan, cancel: &Cancel) -> Result<Loaded, BackendError>;
    /// Frees the GPU. Safe to call when nothing is loaded.
    fn unload(&self);
    /// Does the blocking work a load of this plan would otherwise do inside its turn, such as checking the model
    /// files' checksums (ticket 34). The benchmark calls it outside any scheduler turn. The default does nothing.
    fn prepare(&self, _plan: &LoadPlan) {}
    /// Whether this backend's engine and both model files of the plan are installed (ticket 11). The benchmark
    /// runs only when they all are; the download offer fetches the rest.
    fn installed(&self, _plan: &LoadPlan) -> bool {
        true
    }
    /// One timed run on the loaded models (ticket 11): a fixed prompt's first token and generation, then an
    /// embedding batch. The default times the real calls; a fake returns the timings it was given. Stops with
    /// `Cancelled` when `cancel` fires (ticket 28): the generation between tokens, the embeddings between texts.
    fn time_run(&self, cancel: &Cancel) -> Result<RunTiming, BackendError> {
        let request =
            GenerateRequest::chat("benchmark", vec![Message::user(PROMPT)], GENERATION_TOKENS);
        let reply = self.generate(&request, &mut |_| {}, cancel)?;
        if reply.cancelled {
            return Err(BackendError::Cancelled);
        }
        let first = reply.first_token.unwrap_or(reply.total);
        let started = Instant::now();
        for text in benchmark_texts() {
            self.embed_cancellable(&text, cancel)?;
        }
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        Ok(RunTiming {
            first_token_ms: ms(first),
            gen_tokens: reply.tokens.saturating_sub(1),
            gen_ms: ms(reply.total.saturating_sub(first)),
            embed_batch_ms: ms(started.elapsed()),
        })
    }
    /// One embedding vector for the text.
    fn embed(&self, text: &str) -> Result<Vec<f32>, BackendError>;
    /// One embedding vector, stopping with `Cancelled` when `cancel` fires (ticket 34), so a timed run never waits
    /// past a request. The default checks `cancel` before the call; a backend whose embedding can block overrides it.
    fn embed_cancellable(&self, text: &str, cancel: &Cancel) -> Result<Vec<f32>, BackendError> {
        if cancel.is_cancelled() {
            return Err(BackendError::Cancelled);
        }
        self.embed(text)
    }
    /// Generates a reply, passing each piece of text to `on_token` as it arrives. Stops early, with
    /// `cancelled` set, when `cancel` fires.
    fn generate(
        &self,
        request: &GenerateRequest,
        on_token: &mut dyn FnMut(&str),
        cancel: &Cancel,
    ) -> Result<Reply, BackendError>;
}
