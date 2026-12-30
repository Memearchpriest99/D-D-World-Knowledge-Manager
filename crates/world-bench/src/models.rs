//! The local models of a run: loading a chosen Model Tier, bringing it back after a crash, and the lock that keeps
//! two runs off the GPU.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use inference::{Ai, AiState, AiStatus, Backend, ModelFolder, SidecarBackend};
use serde::{Deserialize, Serialize};
use world_engine::{parse_model_tiers, ModelTier, ModelTiers};

use crate::BenchError;

/// The environment variable that allows a run on the real GPU, with the value `1`.
pub const REAL_ENV: &str = "DM_AI_REAL";
/// The tier file the app ships.
const TIER_FILE: &str = include_str!("../../../data/ai/model-tiers.json");
/// The lock file of real runs, in the system's temporary folder: one for the machine, whatever the output folder.
const LOCK_FILE: &str = "world-bench.lock";

/// The environment variable that names a tier file to use in place of the built-in one, for benchmarking research
/// models or a larger memory budget. The file is read and checked as the built-in one is (`parse_model_tiers`).
pub const TIERS_ENV: &str = "WORLD_BENCH_TIERS";

/// The Model Tiers of TIER_FILE, or of the file that TIERS_ENV names when it is set.
///
/// Fails with BenchError::Plan, naming the file, when that file cannot be read or is not a valid tier file.
pub fn model_tiers() -> Result<ModelTiers, BenchError> {
    tiers_from(std::env::var_os(TIERS_ENV).map(PathBuf::from).as_deref())
}

/// The Model Tiers of the file at `path`, or of TIER_FILE when `path` is None. See `model_tiers`.
fn tiers_from(path: Option<&Path>) -> Result<ModelTiers, BenchError> {
    let Some(path) = path else {
        return parse_model_tiers(TIER_FILE).map_err(|e| BenchError::Plan(e.to_string()));
    };
    let text = fs::read_to_string(path).map_err(|e| {
        BenchError::Plan(format!(
            "{TIERS_ENV} names {}, which cannot be read: {e}",
            path.display()
        ))
    })?;
    parse_model_tiers(&text).map_err(|e| BenchError::Plan(format!("{}: {e}", path.display())))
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
    opt_in: Option<OsString>,
    folder: &ModelFolder,
    out: &Path,
) -> Result<Models, BenchError> {
    if opt_in.as_deref() != Some(OsStr::new("1")) {
        return Err(BenchError::NotOptedIn);
    }
    let tiers = model_tiers()?;
    let checksum_cache = out.join("ai-checksums.json");
    let mut backends: Vec<Arc<dyn Backend>> = Vec::new();
    for spec in &tiers.backends {
        let backend = SidecarBackend::new(folder.clone(), checksum_cache.clone(), spec)
            .map_err(BenchError::Plan)?;
        backends.push(Arc::new(backend));
    }
    Ok(Models {
        backends,
        tiers,
        settings_file: out.join("ai-settings.json"),
        lock_file: run_lock_file(),
    })
}

/// The lock file of a real run on this machine: LOCK_FILE in `std::env::temp_dir()`.
pub fn run_lock_file() -> PathBuf {
    std::env::temp_dir().join(LOCK_FILE)
}

/// Takes the lock `file`, or fails with BenchError::Busy at once when another run holds it, in this process or
/// another. Creates the file if needed.
///
/// `File::try_lock` (`std::fs::TryLockError::WouldBlock` is Busy, any other error BenchError::Io). The system frees
/// it when the file is closed or the process dies, so no run is ever blocked by one that crashed. Do not delete the
/// file.
pub(crate) fn lock_run(file: &Path) -> Result<RunLock, BenchError> {
    let io = |e| BenchError::Io(file.to_path_buf(), e);
    let opened = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(file)
        .map_err(io)?;
    match opened.try_lock() {
        Ok(()) => Ok(RunLock(opened)),
        Err(TryLockError::WouldBlock) => Err(BenchError::Busy(file.to_path_buf())),
        Err(TryLockError::Error(e)) => Err(io(e)),
    }
}

impl Models {
    /// Takes the run lock (`lock_run` of `lock_file`).
    pub(crate) fn lock(&self) -> Result<RunLock, BenchError> {
        lock_run(&self.lock_file)
    }

    /// Loads the Model Tier with this id, and only that one.
    ///
    /// The supervisor picks the largest tier that fits, so it is given (`Ai::with_backends`) the tier file with every
    /// other tier taken out of each backend, then `Ai::start`. A backend without the tier stays, with no tiers.
    /// Unless the status is then Ready it fails with BenchError::NotLoaded, giving the status's reason.
    ///
    /// Do not call `Ai::run_benchmark`: a timed run would load other models over this one.
    pub(crate) fn load(&self, model: &str) -> Result<LoadedModel, BenchError> {
        let mut only = self.tiers.clone();
        for backend in &mut only.backends {
            backend.tiers.retain(|t| t.id == model);
        }
        let ai = Ai::with_backends(self.backends.clone(), only, self.settings_file.clone());
        let status = ai.start();
        if status.state != AiState::Ready {
            ai.shutdown();
            return Err(BenchError::NotLoaded {
                model: model.to_string(),
                reason: status.unavailable,
            });
        }
        let tier = ai.loaded_tier().ok_or_else(|| BenchError::NotLoaded {
            model: model.to_string(),
            reason: None,
        })?;
        let setup = setup_of(&status, &tier, &self.tiers);
        Ok(LoadedModel {
            ai,
            tier,
            setup,
            tiers: self.tiers.clone(),
        })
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
    /// The whole tier file: the model files' names are looked up in it (`setup_of`).
    pub tiers: ModelTiers,
}

impl LoadedModel {
    /// After a failed reply: does nothing while the AI is Ready; else loads the model again (`Ai::recheck`). It can
    /// come back on another backend, so `tier` and `setup` are read again. Fails with BenchError::NotLoaded when it
    /// does not come back.
    pub fn recover(&mut self) -> Result<(), BenchError> {
        if self.ai.status().state == AiState::Ready {
            return Ok(());
        }
        let status = self.ai.recheck();
        if status.state != AiState::Ready {
            return Err(BenchError::NotLoaded {
                model: self.tier.id.clone(),
                reason: status.unavailable,
            });
        }
        let tier = self.ai.loaded_tier().ok_or_else(|| BenchError::NotLoaded {
            model: self.tier.id.clone(),
            reason: None,
        })?;
        self.setup = setup_of(&status, &tier, &self.tiers);
        self.tier = tier;
        Ok(())
    }
}

/// What answers for `tier` on the GPU that `status` describes: the GPU, its driver, the backend, the context length,
/// and the names of the tier's two model files from `tiers`.
fn setup_of(status: &AiStatus, tier: &ModelTier, tiers: &ModelTiers) -> Setup {
    let file_of = |id: &str| {
        tiers
            .models
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.file.clone())
            .unwrap_or_default()
    };
    let (gpu, driver) = status
        .device
        .as_ref()
        .map(|d| (d.name.clone(), d.driver_version.clone()))
        .unwrap_or_default();
    Setup {
        gpu,
        driver,
        backend: status.backend.clone().unwrap_or_default(),
        context_length: tier.context_length,
        generation_file: file_of(&tier.generation),
        embedding_file: file_of(&tier.embedding),
    }
}

impl Drop for LoadedModel {
    fn drop(&mut self) {
        self.ai.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_tiers_are_read_without_a_path() {
        let tiers = tiers_from(None).unwrap();
        assert_eq!(tiers.schema_version, 2);
    }

    #[test]
    fn a_tier_file_at_a_path_is_read_and_checked_as_the_built_in_one_is() {
        let dir = std::env::temp_dir().join(format!("world-bench-tiers-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tiers.json");
        fs::write(&file, TIER_FILE).unwrap();
        assert_eq!(tiers_from(Some(&file)).unwrap(), tiers_from(None).unwrap());
        fs::write(&file, "{ not json").unwrap();
        let Err(BenchError::Plan(text)) = tiers_from(Some(&file)) else {
            panic!("a file that is not JSON is a plan error");
        };
        assert!(text.contains("tiers.json"), "{text}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_tier_file_is_a_clear_plan_error() {
        let missing = std::env::temp_dir().join("world-bench-no-such-tiers.json");
        let Err(BenchError::Plan(text)) = tiers_from(Some(&missing)) else {
            panic!("a missing file is a plan error");
        };
        assert!(
            text.contains(TIERS_ENV) && text.contains("no-such-tiers"),
            "{text}"
        );
    }
}
