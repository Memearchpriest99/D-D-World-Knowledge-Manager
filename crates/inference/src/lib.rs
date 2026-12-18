//! Local AI inference (ADR 0006, 0007, 0010, 0022): the backend trait, its fake and sidecar
//! implementations, and the supervisor (`Ai`) that owns the rules: which GPU, which tier within the 50%
//! budget, one request at a time, crash-loop protection, the first-run self-test, and proposal calls with
//! constrained decoding and one retry.
//!
//! The World Engine does not depend on this crate. Nothing here writes a World: model output leaves only as
//! replies, vectors and proposal values, and accepting a proposal is the engine's ordinary (undoable)
//! command (ADR 0009, ADR 0020).

mod ai;
mod backend;
pub mod benchmark;
mod budget;
mod fake;
mod models;
mod onboarding;
mod onboarding_summary;
mod other_programs;
mod pinned;
mod scheduler;
mod session;
mod settings;
mod sidecar;
mod status;

pub use ai::{Ai, AiError, InstallChoice, ProposeError};
pub use backend::{
    Backend, BackendError, Cancel, GenerateRequest, Gpu, LoadPlan, Loaded, LoadedModel,
    MemorySource, MemoryUse, Message, Placement, Reply, Unusable,
};
pub use budget::{budget_bytes, tiers_that_fit};
pub use fake::{FakeBackend, FakeLoad, Scripted, DEFAULT_FAKE_PROPOSAL_TEXT, DEFAULT_FAKE_REPLY};
pub use models::{file_sha256, ModelFolder, MODEL_FOLDER_ENV};
pub use onboarding::{
    parse_onboarding, Onboarding, OnboardingError, OnboardingMode, OnboardingStage, Redo, Turn,
    TurnReply,
};
pub use onboarding_summary::{
    delete_onboarding_summary, list_onboarding_summaries, open_onboarding_summary,
    save_onboarding_summary, CreatedNode, OnboardingSummary, SavedOnboardingSummary,
    SummaryRequest, SUMMARY_KIND,
};
pub use pinned::{pinned_rules, with_pinned_rules};
pub use scheduler::Priority;
pub use session::{suggest_session_proposals, SessionSuggestError, SESSION_PROPOSAL_KIND};
pub use sidecar::{embedding_args, generation_args, gpu_from_device, SidecarBackend};
pub use sidecar::{
    CudaDevice, CudaDriver, CudaProbe, CudaVersion, DeviceMemory, FakeCudaDriver, FakeNvml, Nvml,
};
pub use status::{
    AiState, AiStatus, BackendChoice, Notice, PickerDevice, TierSummary, Unavailable,
};
