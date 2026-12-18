//! What the supervisor remembers on this machine (ai-settings.json in the data folder): the chosen GPU,
//! load crashes per GPU, which self-tests passed, and the hidden developer budget override.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::benchmark::BenchmarkReport;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AiSettings {
    /// The chosen GPU's key and, for the "device gone" notice, its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    /// Consecutive load attempts per backend and GPU (`backend/gpu key`) that did not finish. Counted before the
    /// load starts, so a load that takes the whole app down still counts. Two mark that backend failed on the GPU
    /// until Retry. Entries under a bare GPU key come from older builds and are dropped.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub load_attempts: BTreeMap<String, u32>,
    /// Backend and GPU key (`backend/gpu key`) to the tier ids whose self-test passed on it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub self_tests: BTreeMap<String, Vec<String>>,
    /// GPU key to backend id to the first-run self-test, or load, that failed there (ticket 08). Forgotten when
    /// the driver version changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub self_test_failures: BTreeMap<String, BTreeMap<String, SelfTestFailure>>,
    /// Hidden developer override: this backend id is used whatever the rules say (ticket 08). Edited by hand only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_override: Option<String>,
    /// Hidden developer override: the budget never exceeds this many bytes. Edited by hand only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_override_bytes: Option<u64>,
    /// Hidden setting for the backend benchmark (ticket 11): `off` never times the backends, `rerun` times them once
    /// even when a result is cached, then clears itself. Edited by hand only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub benchmark: Option<String>,
    /// The benchmark's result per cache key (GPU, driver and engine builds), so it runs again only when one changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub benchmarks: BTreeMap<String, BenchmarkReport>,
}

/// A failure that set one backend aside on one GPU, with the driver it failed on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SelfTestFailure {
    pub driver_version: String,
    pub detail: String,
    /// Which step failed. Files written before ticket 27 have none, and their failures were self-tests.
    #[serde(default)]
    pub stage: FailureStage,
}

/// The step that failed on a backend: its first-run self-test, or a model load (or a crash while loading).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FailureStage {
    #[default]
    SelfTest,
    Load,
}

impl AiSettings {
    /// The key of one backend on one GPU, used for its self-tests and its load-crash count.
    pub fn backend_gpu_key(backend: &str, gpu_key: &str) -> String {
        format!("{backend}/{gpu_key}")
    }

    /// Forgets the self-test failures of this GPU that were recorded with another driver version. Returns
    /// whether anything was forgotten, so the caller saves the file.
    pub fn forget_changed_drivers(&mut self, gpu_key: &str, driver_version: &str) -> bool {
        let Some(failures) = self.self_test_failures.get_mut(gpu_key) else {
            return false;
        };
        let before = failures.len();
        failures.retain(|_, failure| failure.driver_version == driver_version);
        let changed = failures.len() != before;
        if failures.is_empty() {
            self.self_test_failures.remove(gpu_key);
        }
        changed
    }

    /// The settings, or defaults when the file is missing or unreadable.
    pub fn load(path: &Path) -> AiSettings {
        fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Saves the settings. A failure is logged by the caller and otherwise ignored: losing a remembered
    /// choice must never stop AI.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_string_pretty(self)? + "\n")
    }
}
