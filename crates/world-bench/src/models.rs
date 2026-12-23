//! The local models of a run: loading a chosen Model Tier, bringing it back after a crash, and the lock that keeps
//! two runs off the GPU.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use inference::{Ai, Backend, ModelFolder};
use serde::{Deserialize, Serialize};
use world_engine::{parse_model_tiers, ModelTier, ModelTiers};

use crate::BenchError;

/// The environment variable that allows a run on the real GPU, with the value `1`.
pub const REAL_ENV: &str = "DM_AI_REAL";
/// The tier file the app ships.
const TIER_FILE: &str = include_str!("../../../data/ai/model-tiers.json");
/// The lock file of real runs, in the system's temporary folder: one for the machine, whatever the output folder.
const LOCK_FILE: &str = "world-bench.lock";

/// The Model Tiers of TIER_FILE.
pub fn model_tiers() -> Result<ModelTiers, BenchError> {
    parse_model_tiers(TIER_FILE).map_err(|e| BenchError::Plan(e.to_string()))
}

/// What a run loads its models with.
#[derive(Clone)]
pub struct Models {
    /// The inference backends, of which the supervisor (`inference::Ai`) picks one per GPU.
    pub backends: Vec<Arc<dyn Backend>>,
    pub tiers: ModelTiers,
    /// The supervisor's settings file. Never the app's: a run must not change what the app remembers.
    pub settings_file: PathBuf,
    /// Held locked for the whole run. Two runs that could share a GPU have the same one.
    pub lock_file: PathBuf,
}

/// The models of this machine, for a run that writes to `out`. The only way to the real GPU.
///
/// Fails with BenchError::NotOptedIn, before anything else, unless `opt_in` (the value of REAL_ENV) is exactly `1`.
///
/// The backends are built as the app does (`init` in src-tauri/src/ai.rs): a `SidecarBackend` over `folder` for each
/// backend of `model_tiers`; one that cannot be built is BenchError::Plan with its reason. The checksum cache is
/// `ai-checksums.json` and the settings file `ai-settings.json`, both in `out`. The lock file is LOCK_FILE in
/// `std::env::temp_dir()`. Loads nothing, downloads nothing and creates no file.
pub fn real_models(
    _opt_in: Option<OsString>,
    _folder: &ModelFolder,
    _out: &Path,
) -> Result<Models, BenchError> {
    let _ = LOCK_FILE;
    todo!("ticket 07")
}

impl Models {
    /// Takes the run lock, or fails with BenchError::Busy at once when another run holds it, in this process or
    /// another. Creates the file if needed.
    ///
    /// `File::try_lock` (`std::fs::TryLockError::WouldBlock` is Busy, any other error BenchError::Io). The system
    /// frees it when the file is closed or the process dies, so no run is ever blocked by one that crashed. Do not
    /// delete the file.
    pub(crate) fn lock(&self) -> Result<RunLock, BenchError> {
        todo!("ticket 07")
    }

    /// Loads the Model Tier with this id, and only that one.
    ///
    /// The supervisor picks the largest tier that fits, so it is given (`Ai::with_backends`) the tier file with every
    /// other tier taken out of each backend, then `Ai::start`. A backend without the tier stays, with no tiers.
    /// Unless the status is then Ready it fails with BenchError::NotLoaded, giving the status's reason.
    ///
    /// Do not call `Ai::run_benchmark`: a timed run would load other models over this one.
    pub(crate) fn load(&self, _model: &str) -> Result<LoadedModel, BenchError> {
        todo!("ticket 07")
    }
}

/// The run lock, held until it is dropped.
pub(crate) struct RunLock(#[allow(dead_code)] pub(crate) File);

/// What replies came from, so that two runs can be compared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// The GPU's name and its driver's version (empty when it is not known).
    pub gpu: String,
    pub driver: String,
    /// The id of the inference backend, such as `cuda`.
    pub backend: String,
    /// The tier's context length in tokens.
    pub context_length: u32,
    /// The file names of the tier's two models.
    pub generation_file: String,
    pub embedding_file: String,
}

/// A Model Tier that is loaded. Dropping it frees the GPU, also when the run stops with an error.
pub(crate) struct LoadedModel {
    pub ai: Ai,
    pub tier: ModelTier,
    pub setup: Setup,
}

impl LoadedModel {
    /// After a failed reply: does nothing while the AI is Ready; else loads the model again (`Ai::recheck`). It can
    /// come back on another backend, so `tier` and `setup` are read again. Fails with BenchError::NotLoaded when it
    /// does not come back.
    pub fn recover(&mut self) -> Result<(), BenchError> {
        todo!("ticket 07")
    }
}

impl Drop for LoadedModel {
    fn drop(&mut self) {
        self.ai.shutdown();
    }
}
