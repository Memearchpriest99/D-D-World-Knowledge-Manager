//! The supervisor: owns the rules around the backend. It picks the GPU, sizes the tier to the budget,
//! loads and self-tests, runs one request at a time, counts load crashes, and turns proposal output into
//! checked values. It never writes a World.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use diagnostics::{ai_text, log, Level, Origin};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use world_engine::{BackendTiers, ModelTier, ModelTiers};

use crate::backend::{
    Backend, BackendError, Cancel, GenerateRequest, Gpu, LoadPlan, Loaded, Message, Reply, Unusable,
};
use crate::benchmark::{
    cache_is_fresh, cache_key, decide, engine_build, is_cached_outcome, is_quiet, summarise,
    unix_seconds_now, BenchOutcome, BenchmarkReport, LoadMonitor, RunTiming, Summary,
    SystemMonitor, BENCH_LIMIT, RUNS,
};
use crate::budget::{budget_bytes, largest_tier, smallest_need, tiers_that_fit};
use crate::other_programs;
use crate::pinned::NO_TIER_BUDGET_TOKENS;
use crate::scheduler::{Priority, Scheduler};
use crate::settings::{AiSettings, FailureStage, SelfTestFailure};
use crate::status::{
    AiState, AiStatus, BackendChoice, Notice, PickerDevice, TierSummary, Unavailable,
};

/// Load crashes in a row that mark a backend failed on a GPU.
const FAILED_AFTER_CRASHES: u32 = 2;
/// What the self-test embeds.
const SELF_TEST_TEXT: &str = "Self-test: the app checks that the embedding model answers.";

/// Why a generation or embedding was refused or failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiError {
    /// AI is not ready; the reason when it is unavailable (None while starting).
    Unavailable(Option<Unavailable>),
    Backend(BackendError),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiError::Unavailable(_) => write!(f, "AI is unavailable."),
            AiError::Backend(e) => write!(f, "{e}"),
        }
    }
}

/// Why a proposal call produced nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProposeError {
    Unavailable(Option<Unavailable>),
    /// Two attempts gave unreadable or nonsensical output.
    CouldNotPropose,
}

impl std::fmt::Display for ProposeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProposeError::Unavailable(_) => write!(f, "AI is unavailable."),
            ProposeError::CouldNotPropose => write!(f, "Couldn't propose anything. Try again."),
        }
    }
}

fn ai_log(level: Level, event: &str, fields: Value) {
    log(level, Origin::Sidecar, event, fields);
}

fn verbose_ai() -> bool {
    diagnostics::global().is_some_and(|l| l.verbose_ai())
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn summary(tier: &ModelTier) -> TierSummary {
    TierSummary {
        id: tier.id.clone(),
        label: tier.label.clone(),
    }
}

/// The supervisor. Share it behind an `Arc`; every method takes `&self`.
pub struct Ai {
    /// The inference backends the app ships, in preference order (CUDA before Vulkan, ticket 08).
    slots: Vec<Slot>,
    /// Which slot the GPU in use runs on; set when a bring-up chooses a backend.
    active: Mutex<usize>,
    /// Every backend's answer for the GPU in use, shown in the AI panel (ticket 08).
    choices: Mutex<Vec<BackendChoice>>,
    tiers: ModelTiers,
    settings_file: PathBuf,
    status: Mutex<AiStatus>,
    /// Serialises start, recheck and choose_gpu: one load decision at a time.
    loading: Mutex<()>,
    scheduler: Scheduler,
    /// How busy the machine is, read before and during the backend benchmark (ticket 11).
    monitor: Box<dyn LoadMonitor>,
    /// The most time the backend benchmark may take.
    benchmark_limit: Duration,
    /// The benchmark's result for the GPU in use, shown in the AI panel.
    benchmark: Mutex<Option<BenchmarkReport>>,
    /// What the backend in use is doing for the benchmark (ticket 28).
    hold: Mutex<Hold>,
    /// Signalled when a timed run ends, so a background request waiting for the run's end wakes (ticket 34).
    idle: Condvar,
}

/// What the backend in use is doing for the benchmark (ticket 28). One lock, so a request and the start of a timed
/// run see each other: a request stops the run that is going on, and a run does not start while a request waits.
#[derive(Default)]
struct Hold {
    /// The timed run going on. Any AI request stops it.
    running: Option<Cancel>,
    /// AI requests in flight or waiting for their turn, of either priority.
    requests: usize,
    /// A timed run loaded its own models over the backend in use, so the DM's plan must be loaded back before the
    /// next request is answered.
    displaced: bool,
    /// The plan the backend in use runs for the DM. Loaded back after a timed run displaced it.
    live: Option<LoadPlan>,
}

/// An AI request waiting for or in its turn. It stops a timed run that is going on and keeps a new one from
/// starting until it ends.
struct Request<'a>(&'a Ai);

impl Drop for Request<'_> {
    fn drop(&mut self) {
        self.0.hold_lock().requests -= 1;
    }
}

/// What the benchmark does for this start, decided without loading anything (ticket 28).
enum Decision {
    /// Settled before AI is ready: the backend to use, and the report to show (None when the benchmark does not
    /// apply). Covers a cached verdict, the off setting, a pending download and a failed setup.
    Settled {
        index: usize,
        report: Option<BenchmarkReport>,
    },
    /// Two backends can run this GPU and nothing settles it. The run happens after AI is ready.
    Time {
        candidates: Vec<usize>,
        plans: Vec<(usize, LoadPlan)>,
        key: String,
        rerun: bool,
    },
}

/// The GPU to use and any notice the choice raises.
struct Chosen {
    gpu: Gpu,
    notice: Option<Notice>,
}

/// What the installer fetches for the GPU AI would use (ADR 0011).
#[derive(Clone, Debug)]
pub struct InstallChoice {
    pub gpu: Gpu,
    /// The backend whose engine and footprints the tier uses (ticket 08).
    pub backend: String,
    pub tier: ModelTier,
}

/// One inference backend and its tier-file entry.
struct Slot {
    backend: Arc<dyn Backend>,
    spec: BackendTiers,
}

/// Where a backend sits in the preference order: CUDA first, then Vulkan, then any other (ticket 08).
fn preference_rank(id: &str) -> u8 {
    match id {
        "cuda" => 0,
        "vulkan" => 1,
        _ => 2,
    }
}

/// The load crashes this backend has had on this GPU, not yet cleared by a load that finished or a Retry.
fn crashes(settings: &AiSettings, backend: &str, gpu: &Gpu) -> u32 {
    settings
        .load_attempts
        .get(&AiSettings::backend_gpu_key(backend, &gpu.key))
        .copied()
        .unwrap_or(0)
}

impl Ai {
    /// A supervisor over a backend, the validated tier file, and this machine's AI settings file. Nothing
    /// is loaded until `start`.
    /// Panics when the tier file has no entry for the backend's id: the file is part of the build, and a test
    /// checks that every backend the app ships is listed.
    pub fn new(backend: Arc<dyn Backend>, tiers: ModelTiers, settings_file: PathBuf) -> Ai {
        Ai::with_backends(vec![backend], tiers, settings_file)
    }

    /// A supervisor over several backends (ticket 08). Each GPU runs on the first usable backend in
    /// preference order: CUDA, then Vulkan, then any other in the order given.
    /// Panics when the tier file has no entry for one of the backends' ids.
    pub fn with_backends(
        backends: Vec<Arc<dyn Backend>>,
        tiers: ModelTiers,
        settings_file: PathBuf,
    ) -> Ai {
        let mut slots: Vec<Slot> = backends
            .into_iter()
            .map(|backend| {
                let spec = tiers
                    .backend(backend.id())
                    .cloned()
                    .unwrap_or_else(|| panic!("the tier file has no backend {}", backend.id()));
                Slot { backend, spec }
            })
            .collect();
        slots.sort_by_key(|slot| preference_rank(slot.backend.id()));
        Ai {
            slots,
            active: Mutex::new(0),
            choices: Mutex::new(Vec::new()),
            tiers,
            settings_file,
            status: Mutex::new(AiStatus::starting()),
            loading: Mutex::new(()),
            scheduler: Scheduler::default(),
            monitor: Box::new(SystemMonitor),
            benchmark_limit: BENCH_LIMIT,
            benchmark: Mutex::new(None),
            hold: Mutex::new(Hold::default()),
            idle: Condvar::new(),
        }
    }

    /// Replaces how the machine's load is read and how long the backend benchmark may take. Tests use this to
    /// script a busy machine and a short limit; the app keeps the defaults.
    pub fn with_benchmark(mut self, monitor: Box<dyn LoadMonitor>, limit: Duration) -> Ai {
        self.monitor = monitor;
        self.benchmark_limit = limit;
        self
    }

    /// The backends whose engine or model files are still to download for the benchmark on this GPU (ticket 11),
    /// so the download offer can show them before anything is fetched. Empty when nothing is pending.
    pub fn benchmark_downloads(&self) -> Vec<String> {
        let settings = AiSettings::load(&self.settings_file);
        let Some(Chosen { gpu, .. }) = choose(&self.inventory(), &settings, &|g| {
            self.fits_some_tier(g, &settings)
        }) else {
            return Vec::new();
        };
        self.benchmark_pending_downloads(&gpu, &settings)
    }

    /// The backend the GPU in use runs on (the first one before any choice).
    fn backend(&self) -> Arc<dyn Backend> {
        self.slots[self.active_slot()].backend.clone()
    }

    /// The tier file's entry for the loaded tier: its models, context length and budgets. None when none is loaded.
    pub fn loaded_tier(&self) -> Option<ModelTier> {
        let loaded = self.status().tier?.id;
        self.spec().tiers.into_iter().find(|t| t.id == loaded)
    }

    /// The World Rules budget in tokens for the tier in use (ADR 0027): the tier file's figure for the loaded
    /// tier, or the smallest tier's when none is loaded, so a prompt is never sent without a budget.
    pub fn pinned_rules_budget(&self) -> usize {
        let spec = self.spec();
        let loaded = self.status().tier.map(|t| t.id);
        spec.tiers
            .iter()
            .find(|t| Some(&t.id) == loaded.as_ref())
            .or_else(|| spec.tiers.iter().min_by_key(|t| t.footprint_bytes))
            .map_or(NO_TIER_BUDGET_TOKENS, |t| t.pinned_rules_tokens as usize)
    }

    /// The tier file's entry for the backend in use: its tiers and footprints (ticket 07).
    fn spec(&self) -> BackendTiers {
        self.slots[self.active_slot()].spec.clone()
    }

    fn active_slot(&self) -> usize {
        *self.active.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Why slot `index` cannot run this GPU now: the backend refuses it, its first-run self-test or a load failed
    /// on this GPU with this driver, or it crashed too often loading on this GPU (ticket 08). None when it can.
    fn refusal(&self, index: usize, gpu: &Gpu, settings: &AiSettings) -> Option<Unusable> {
        let backend = self.slots[index].backend.id();
        if let Some(forced) = self.forced(settings).filter(|forced| *forced != backend) {
            return Some(Unusable::Overridden {
                backend: forced.to_string(),
            });
        }
        if let Err(reason) = self.slots[index].backend.usable(gpu) {
            return Some(reason);
        }
        if let Some(failure) = settings
            .self_test_failures
            .get(&gpu.key)
            .and_then(|failures| failures.get(backend))
            .filter(|failure| failure.driver_version == gpu.driver_version)
        {
            let detail = failure.detail.clone();
            return Some(match failure.stage {
                FailureStage::SelfTest => Unusable::SelfTestFailed { detail },
                FailureStage::Load => Unusable::LoadFailed { detail },
            });
        }
        let attempts = crashes(settings, backend, gpu);
        (attempts >= FAILED_AFTER_CRASHES).then_some(Unusable::LoadCrashed { attempts })
    }

    /// The developer override, when it names a backend this build has (an unknown name is ignored).
    fn forced<'a>(&self, settings: &'a AiSettings) -> Option<&'a str> {
        settings
            .backend_override
            .as_deref()
            .filter(|name| self.slots.iter().any(|slot| slot.backend.id() == *name))
    }

    /// The first backend, in preference order, that can run this GPU now; its slot index.
    fn slot_for(&self, gpu: &Gpu, settings: &AiSettings) -> Option<usize> {
        (0..self.slots.len()).find(|&i| self.refusal(i, gpu, settings).is_none())
    }

    /// Whether no backend can run this GPU because a backend has crashed too often loading on it (ticket 08).
    fn device_failed(&self, gpu: &Gpu, settings: &AiSettings) -> bool {
        self.slot_for(gpu, settings).is_none()
            && (0..self.slots.len()).any(|i| {
                matches!(
                    self.refusal(i, gpu, settings),
                    Some(Unusable::LoadCrashed { .. })
                )
            })
    }

    /// Whether another backend can run this GPU if slot `index` is set aside after a failed load.
    fn has_fallback(&self, index: usize, gpu: &Gpu, settings: &AiSettings) -> bool {
        (0..self.slots.len()).any(|i| i != index && self.refusal(i, gpu, settings).is_none())
    }

    /// Every backend in preference order, with whether it can run the GPU and why not (ticket 08).
    fn backend_choices(
        &self,
        gpu: &Gpu,
        chosen: usize,
        settings: &AiSettings,
    ) -> Vec<BackendChoice> {
        self.slots
            .iter()
            .enumerate()
            .map(|(i, slot)| BackendChoice {
                id: slot.backend.id().to_string(),
                label: slot.spec.label.clone(),
                chosen: i == chosen,
                device_index: slot.backend.usable(gpu).ok().map(|p| p.device_index),
                unusable: self.refusal(i, gpu, settings),
                memory_source: slot.backend.memory_source(gpu),
            })
            .collect()
    }

    fn choices_lock(&self) -> MutexGuard<'_, Vec<BackendChoice>> {
        self.choices.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn benchmark_lock(&self) -> MutexGuard<'_, Option<BenchmarkReport>> {
        self.benchmark.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn hold_lock(&self) -> MutexGuard<'_, Hold> {
        self.hold.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The GPUs AI is choosing from: Vulkan's inventory (the common one, ticket 08), or the first backend's
    /// when there is no Vulkan backend.
    fn inventory(&self) -> Vec<Gpu> {
        let slot = self
            .slots
            .iter()
            .find(|slot| slot.backend.id() == "vulkan")
            .unwrap_or(&self.slots[0]);
        slot.backend.devices()
    }

    /// The GPU as backend `index` measures it: its own free memory (ticket 08). The GPU itself when the backend
    /// does not list it.
    fn measured(&self, index: usize, gpu: &Gpu) -> Gpu {
        self.slots[index]
            .backend
            .usable(gpu)
            .map(|placement| placement.gpu)
            .unwrap_or_else(|_| gpu.clone())
    }

    /// Whether some backend can run a model on this GPU within its budget.
    fn fits_some_tier(&self, gpu: &Gpu, settings: &AiSettings) -> bool {
        self.slot_for(gpu, settings).is_some_and(|i| {
            let free = self.measured(i, gpu).free_bytes;
            let budget = budget_bytes(&self.tiers, free, settings.budget_override_bytes);
            !tiers_that_fit(&self.slots[i].spec, budget).is_empty()
        })
    }

    /// The inference backend in use, such as `vulkan` (ticket 07). The log and the diagnostic bundle name it.
    pub fn backend_id(&self) -> &str {
        self.slots[self.active_slot()].backend.id()
    }

    fn status_lock(&self) -> MutexGuard<'_, AiStatus> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn loading_lock(&self) -> MutexGuard<'_, ()> {
        self.loading.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_status(&self, status: AiStatus) -> AiStatus {
        if let Some(reason) = &status.unavailable {
            ai_log(
                Level::Warn,
                "ai_unavailable",
                json!({ "reason": reason.kind(), "detail": reason }),
            );
        }
        *self.status_lock() = status.clone();
        status
    }

    /// The state now. Never blocks on a load. The benchmark's part is read live, so a run shows as it goes (ticket 28).
    pub fn status(&self) -> AiStatus {
        let mut status = self.status_lock().clone();
        status.benchmark = self.benchmark_lock().clone();
        status
    }

    /// Asks a timed run going on to stop, so a bring-up does not wait for it (ticket 28). The run stops at its
    /// next check, which a load or reply in progress also makes.
    fn stop_benchmark(&self) {
        if let Some(run) = self.hold_lock().running.as_ref() {
            run.cancel();
        }
    }

    /// Marks an AI request as waiting. A foreground request stops a timed run going on; a background one does not
    /// (ticket 34, finding 3). Either keeps a new run from starting until it ends.
    fn request(&self, priority: Priority) -> Request<'_> {
        let mut hold = self.hold_lock();
        hold.requests += 1;
        if priority == Priority::Foreground {
            if let Some(run) = hold.running.as_ref() {
                run.cancel();
            }
        }
        Request(self)
    }

    /// Waits until no timed run is going on. A background request waits here, outside the scheduler, so it never
    /// interleaves with a run's steps or its load-back (ticket 34, finding 3).
    fn wait_until_idle(&self) {
        let hold = self.hold_lock();
        let _hold = self
            .idle
            .wait_while(hold, |hold| hold.running.is_some())
            .unwrap_or_else(|e| e.into_inner());
    }

    /// Chooses the GPU, loads the largest tier that fits its budget, and runs the first-run self-test.
    /// Blocks until done; call it off the UI thread. A timed run going on is stopped first (ticket 28).
    pub fn start(&self) -> AiStatus {
        self.stop_benchmark();
        let _loading = self.loading_lock();
        self.bring_up()
    }

    /// Checks VRAM again. A running model is kept whatever the memory now says (it is never evicted);
    /// otherwise this tries to load again, so memory freed in another program takes effect.
    pub fn recheck(&self) -> AiStatus {
        self.stop_benchmark();
        let _loading = self.loading_lock();
        let current = self.status();
        // A benchmark waiting for its engine runs once the download is in, which needs a fresh bring-up.
        let benchmark_waiting = matches!(
            current.benchmark.as_ref().map(|r| &r.outcome),
            Some(BenchOutcome::NeedsDownload { .. })
        );
        if current.state == AiState::Ready && !benchmark_waiting {
            let mut status = current;
            if let Some(device) = status.device.as_mut() {
                if let Some(now) = self
                    .backend()
                    .devices()
                    .into_iter()
                    .find(|g| g.key == device.key)
                {
                    *device = now;
                }
            }
            return self.set_status(status);
        }
        self.bring_up()
    }

    /// Every GPU with its memory now, which one is selected, which are marked failed, and the largest
    /// tier each would fit.
    pub fn picker(&self) -> Vec<PickerDevice> {
        let devices = self.inventory();
        let settings = AiSettings::load(&self.settings_file);
        let status = self.status();
        let selected = status.device.as_ref().map(|g| g.key.clone()).or_else(|| {
            choose(&devices, &settings, &|g| self.fits_some_tier(g, &settings)).map(|c| c.gpu.key)
        });
        devices
            .into_iter()
            .map(|gpu| {
                let in_use = status.state == AiState::Ready
                    && status.device.as_ref().is_some_and(|d| d.key == gpu.key);
                // The running model's memory is not free any more; the device fits what it runs.
                let fits = if in_use {
                    status.tier.clone()
                } else {
                    self.slot_for(&gpu, &settings).and_then(|i| {
                        let free = self.measured(i, &gpu).free_bytes;
                        let budget =
                            budget_bytes(&self.tiers, free, settings.budget_override_bytes);
                        tiers_that_fit(&self.slots[i].spec, budget)
                            .first()
                            .map(|t| summary(t))
                    })
                };
                PickerDevice {
                    selected: selected.as_deref() == Some(gpu.key.as_str()),
                    failed: self.device_failed(&gpu, &settings),
                    fits,
                    gpu,
                }
            })
            .collect()
    }

    /// Remembers the GPU, clears its failed mark (this is the picker's Retry), and loads on it.
    pub fn choose_gpu(&self, key: &str) -> AiStatus {
        self.stop_benchmark();
        let _loading = self.loading_lock();
        let mut settings = AiSettings::load(&self.settings_file);
        let name = self
            .inventory()
            .into_iter()
            .find(|g| g.key == key)
            .map(|g| g.name);
        settings.device = Some(key.to_string());
        settings.device_name = name;
        self.forget_crashes(&mut settings, key);
        self.save(&settings);
        ai_log(Level::Info, "ai_gpu_chosen", json!({ "device": key }));
        self.scheduler
            .run(Priority::Foreground, || self.backend().unload());
        self.bring_up()
    }

    /// What the installer fetches (ADR 0011): the GPU AI would use, the backend it runs on and the largest tier
    /// that fits its budget. None when there is no GPU or nothing fits.
    pub fn install_choice(&self) -> Option<InstallChoice> {
        let settings = AiSettings::load(&self.settings_file);
        let Chosen { gpu, .. } = choose(&self.inventory(), &settings, &|g| {
            self.fits_some_tier(g, &settings)
        })?;
        let index = self.slot_for(&gpu, &settings)?;
        let free = self.measured(index, &gpu).free_bytes;
        let budget = budget_bytes(&self.tiers, free, settings.budget_override_bytes);
        let tier = tiers_that_fit(&self.slots[index].spec, budget)
            .first()
            .map(|t| (*t).clone())?;
        Some(InstallChoice {
            gpu,
            backend: self.slots[index].backend.id().to_string(),
            tier,
        })
    }

    /// The GPU and the largest tier the installer fetches (see `install_choice`).
    pub fn tier_to_install(&self) -> Option<(Gpu, ModelTier)> {
        self.install_choice()
            .map(|install| (install.gpu, install.tier))
    }

    /// Frees the GPU. The app calls it on exit.
    pub fn shutdown(&self) {
        self.backend().unload();
    }

    fn save(&self, settings: &AiSettings) {
        if let Err(e) = settings.save(&self.settings_file) {
            ai_log(
                Level::Warn,
                "ai_settings_not_saved",
                json!({ "io_kind": format!("{:?}", e.kind()) }),
            );
        }
    }

    /// Clears every backend's crash count on this GPU (the picker's Retry).
    fn forget_crashes(&self, settings: &mut AiSettings, gpu_key: &str) {
        for slot in &self.slots {
            settings
                .load_attempts
                .remove(&AiSettings::backend_gpu_key(slot.backend.id(), gpu_key));
        }
    }

    /// Remembers that backend `backend` failed on this GPU with this driver, so it is skipped until the driver
    /// changes (ticket 08).
    fn remember_failure(
        &self,
        settings: &mut AiSettings,
        gpu: &Gpu,
        backend: &str,
        stage: FailureStage,
        detail: String,
    ) {
        settings
            .self_test_failures
            .entry(gpu.key.clone())
            .or_default()
            .insert(
                backend.to_string(),
                SelfTestFailure {
                    driver_version: gpu.driver_version.clone(),
                    detail,
                    stage,
                },
            );
        self.save(settings);
    }

    /// Sets backend `backend` aside for this GPU and driver after a failed load, and brings up the next usable
    /// backend (ticket 08). Nothing is retried with the same driver.
    fn fall_back(
        &self,
        settings: &mut AiSettings,
        gpu: &Gpu,
        backend: &str,
        detail: String,
    ) -> AiStatus {
        ai_log(
            Level::Warn,
            "ai_backend_fallback",
            json!({ "backend": backend, "device": gpu.key, "detail": detail }),
        );
        self.remember_failure(settings, gpu, backend, FailureStage::Load, detail);
        self.bring_up()
    }

    fn unavailable(
        &self,
        reason: Unavailable,
        device: Option<Gpu>,
        notices: Vec<Notice>,
    ) -> AiStatus {
        self.set_status(AiStatus {
            state: AiState::Unavailable,
            unavailable: Some(reason),
            tier: None,
            device,
            budget_bytes: None,
            notices,
            backend: None,
            backends: self.choices_lock().clone(),
            benchmark: self.benchmark_lock().clone(),
        })
    }

    fn bring_up(&self) -> AiStatus {
        self.set_status(AiStatus::starting());
        self.choices_lock().clear();
        *self.benchmark_lock() = None;
        let mut settings = AiSettings::load(&self.settings_file);
        // Crash counts are kept per backend and GPU; entries under a bare GPU key (older builds) are not read.
        settings.load_attempts.retain(|key, _| {
            key.split_once('/').is_some_and(|(backend, _)| {
                self.slots.iter().any(|slot| slot.backend.id() == backend)
            })
        });
        let devices = self.inventory();
        ai_log(
            Level::Info,
            "ai_devices",
            json!({ "count": devices.len(), "devices": devices }),
        );
        let Some(Chosen { gpu, notice }) =
            choose(&devices, &settings, &|g| self.fits_some_tier(g, &settings))
        else {
            return self.unavailable(Unavailable::NoGpu, None, Vec::new());
        };
        if settings.forget_changed_drivers(&gpu.key, &gpu.driver_version) {
            self.save(&settings);
        }
        let Some(rule) = self.slot_for(&gpu, &settings) else {
            let reason = if self.device_failed(&gpu, &settings) {
                Unavailable::DeviceFailed {
                    device: gpu.name.clone(),
                }
            } else {
                Unavailable::NoUsableBackend {
                    device: gpu.name.clone(),
                }
            };
            *self.choices_lock() = self.backend_choices(&gpu, self.slots.len(), &settings);
            return self.unavailable(reason, Some(gpu), notice.into_iter().collect());
        };
        // The backend in use is the rule's, unless a cached verdict settles the choice now (ticket 11). A timed run
        // happens after AI is ready, off this path (ticket 28), and its verdict applies from the next start.
        let index = match self.benchmark_decide(&gpu, rule, &settings) {
            Decision::Settled { index, report } => {
                if let Some(report) = report {
                    self.settle(report);
                }
                index
            }
            Decision::Time { .. } => rule,
        };
        *self.active.lock().unwrap_or_else(|e| e.into_inner()) = index;
        // Logged once the backend is chosen, so the event names the one that runs (ticket 09).
        ai_log(
            Level::Info,
            "ai_backend",
            json!({ "backend": self.slots[index].backend.id(), "label": self.slots[index].spec.label }),
        );
        *self.choices_lock() = self.backend_choices(&gpu, index, &settings);
        let measured = self.measured(index, &gpu);
        let mut notices: Vec<Notice> = notice.into_iter().collect();
        // Ticket 31: the device's memory in use is other programs' (no model of this app is loaded yet).
        let memory_use = self.slots[index].backend.memory_use(&gpu);
        notices.extend(memory_use.and_then(|memory| {
            other_programs::notice(
                &self.tiers,
                &self.slots[index].spec,
                memory,
                measured.free_bytes,
                settings.budget_override_bytes,
            )
        }));

        let budget = budget_bytes(
            &self.tiers,
            measured.free_bytes,
            settings.budget_override_bytes,
        );
        let fits: Vec<ModelTier> = tiers_that_fit(&self.spec(), budget)
            .into_iter()
            .cloned()
            .collect();
        ai_log(
            Level::Info,
            "ai_plan",
            json!({
                "device": gpu.key,
                "free_bytes": measured.free_bytes,
                "free_measured": measured.free_measured,
                "used_by_others_bytes": memory_use.map(|m| m.used),
                "budget_bytes": budget,
                "budget_override_bytes": settings.budget_override_bytes,
                "tiers": fits.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            }),
        );
        let nothing_fits = |gpu: &Gpu| Unavailable::NothingFits {
            device: gpu.name.clone(),
            free_bytes: measured.free_bytes,
            needed_free_bytes: smallest_need(&self.spec()),
        };
        let largest = largest_tier(&self.spec()).map(|t| t.id.clone());
        let mut forced_smaller = fits.first().map(|t| &t.id) != largest.as_ref();
        let mut missing: Option<Unavailable> = None;

        for tier in &fits {
            let plan = match self.plan(&gpu, tier, budget) {
                Some(plan) => plan,
                None => continue,
            };
            let backend_id = self.backend().id().to_string();
            let key = AiSettings::backend_gpu_key(&backend_id, &gpu.key);
            *settings.load_attempts.entry(key.clone()).or_insert(0) += 1;
            self.save(&settings);
            let started = Instant::now();
            let result = self.scheduler.run(Priority::Foreground, || {
                self.backend().load(&plan, &Cancel::new())
            });
            let attempts = settings.load_attempts.get(&key).copied().unwrap_or(0);
            match result {
                Ok(loaded) => {
                    settings.load_attempts.remove(&key);
                    self.save(&settings);
                    log_load(self.backend().id(), &plan, &loaded, started.elapsed());
                    if let Some(used) = loaded.device_bytes_used.filter(|used| *used > budget) {
                        ai_log(
                            Level::Warn,
                            "ai_over_budget",
                            json!({ "tier": tier.id, "used_bytes": used, "budget_bytes": budget }),
                        );
                        self.backend().unload();
                        forced_smaller = true;
                        continue;
                    }
                    if let Err(detail) = self.self_test_once(&mut settings, &gpu, tier) {
                        self.backend().unload();
                        // Remember the failure for this backend and driver, then try the next usable
                        // backend on this GPU (ticket 08). Nothing is retried with the same driver.
                        ai_log(
                            Level::Warn,
                            "ai_backend_fallback",
                            json!({ "backend": backend_id, "device": gpu.key, "detail": detail }),
                        );
                        self.remember_failure(
                            &mut settings,
                            &gpu,
                            &backend_id,
                            FailureStage::SelfTest,
                            detail.clone(),
                        );
                        if self.slot_for(&gpu, &settings).is_some() {
                            return self.bring_up();
                        }
                        let reason = Unavailable::SelfTestFailed {
                            device: gpu.name.clone(),
                            detail,
                        };
                        return self.unavailable(reason, Some(gpu), notices);
                    }
                    if forced_smaller {
                        notices.push(Notice::SmallerTier {
                            tier: tier.label.clone(),
                            device: gpu.name.clone(),
                            free_bytes: measured.free_bytes,
                        });
                    }
                    ai_log(
                        Level::Info,
                        "ai_ready",
                        json!({ "device": gpu.key, "tier": tier.id, "budget_bytes": budget }),
                    );
                    self.keep_live(&plan);
                    return self.set_status(AiStatus {
                        state: AiState::Ready,
                        unavailable: None,
                        tier: Some(summary(tier)),
                        device: Some(gpu),
                        budget_bytes: Some(budget),
                        notices,
                        backend: Some(self.backend().id().to_string()),
                        backends: self.choices_lock().clone(),
                        benchmark: self.benchmark_lock().clone(),
                    });
                }
                Err(BackendError::Crashed { exit, .. }) => {
                    ai_log(
                        Level::Error,
                        "ai_load_crashed",
                        json!({ "device": gpu.key, "tier": tier.id, "exit": exit, "attempts": attempts }),
                    );
                    // Another usable backend takes over, and this one is skipped on this driver (ticket 08).
                    if self.has_fallback(self.active_slot(), &gpu, &settings) {
                        let detail = BackendError::Crashed {
                            exit,
                            output: String::new(),
                        }
                        .to_string();
                        return self.fall_back(&mut settings, &gpu, &backend_id, detail);
                    }
                    let reason = if attempts >= FAILED_AFTER_CRASHES {
                        Unavailable::DeviceFailed {
                            device: gpu.name.clone(),
                        }
                    } else {
                        Unavailable::LoadCrashed {
                            device: gpu.name.clone(),
                            exit,
                        }
                    };
                    return self.unavailable(reason, Some(gpu), notices);
                }
                Err(error) => {
                    // Not a crash: the GPU is not to blame, so the attempt does not count.
                    settings.load_attempts.remove(&key);
                    self.save(&settings);
                    ai_log(
                        Level::Warn,
                        "ai_load_failed",
                        json!({ "device": gpu.key, "tier": tier.id, "error": error.kind() }),
                    );
                    match error {
                        BackendError::ModelMissing { file } => {
                            missing = Some(Unavailable::ModelMissing { file });
                        }
                        BackendError::ChecksumMismatch { file } => {
                            missing = Some(Unavailable::ChecksumMismatch { file });
                        }
                        BackendError::EngineMissing => {
                            return self.unavailable(
                                Unavailable::EngineMissing,
                                Some(gpu),
                                notices,
                            );
                        }
                        other => {
                            if self.has_fallback(self.active_slot(), &gpu, &settings) {
                                let detail = other.to_string();
                                return self.fall_back(&mut settings, &gpu, &backend_id, detail);
                            }
                            let reason = Unavailable::LoadFailed {
                                device: gpu.name.clone(),
                                detail: other.to_string(),
                            };
                            return self.unavailable(reason, Some(gpu), notices);
                        }
                    }
                }
            }
        }
        let reason = missing.unwrap_or_else(|| nothing_fits(&gpu));
        self.unavailable(reason, Some(gpu), notices)
    }

    fn plan(&self, gpu: &Gpu, tier: &ModelTier, budget: u64) -> Option<LoadPlan> {
        self.plan_for(self.active_slot(), gpu, tier, budget)
    }

    /// The load plan for one slot's backend on this GPU (ticket 11 loads each candidate, not only the active one).
    fn plan_for(&self, index: usize, gpu: &Gpu, tier: &ModelTier, budget: u64) -> Option<LoadPlan> {
        let model = |id: &str| self.tiers.models.iter().find(|m| m.id == id).cloned();
        let device_index = self.slots[index].backend.usable(gpu).ok()?.device_index;
        Some(LoadPlan {
            gpu: gpu.clone(),
            device_index,
            tier: tier.clone(),
            generation: model(&tier.generation)?,
            embedding: model(&tier.embedding)?,
            budget_bytes: budget,
        })
    }

    /// The slots that can run the benchmark's models on this GPU now, in preference order. The rule's choice is
    /// always the first of them (`slot_for` picks the first usable one).
    fn benchmark_candidates(&self, gpu: &Gpu, settings: &AiSettings) -> Vec<usize> {
        (0..self.slots.len())
            .filter(|&i| self.refusal(i, gpu, settings).is_none())
            .collect()
    }

    /// The smallest tier's load plan for one candidate: the benchmark times the smallest generation model (ticket 11).
    fn benchmark_plan(&self, index: usize, gpu: &Gpu, settings: &AiSettings) -> Option<LoadPlan> {
        let tier = self.slots[index].spec.tiers.first()?.clone();
        let free = self.measured(index, gpu).free_bytes;
        let budget = budget_bytes(&self.tiers, free, settings.budget_override_bytes);
        self.plan_for(index, gpu, &tier, budget)
    }

    /// The cache key for the benchmark of these candidates on this GPU: the GPU, its driver and each engine build.
    fn benchmark_key(&self, gpu: &Gpu, candidates: &[usize]) -> String {
        let engines: Vec<(String, String)> = candidates
            .iter()
            .map(|&i| {
                (
                    self.slots[i].backend.id().to_string(),
                    engine_build(&self.slots[i].spec),
                )
            })
            .collect();
        cache_key(gpu, &engines)
    }

    /// Sets the benchmark's report for the panel and the log (ticket 11). The verdict it holds is the one the next start
    /// uses; the backend in use never changes under a live request (ticket 28).
    fn settle(&self, report: BenchmarkReport) {
        ai_log(
            Level::Info,
            "ai_benchmark",
            json!({ "outcome": report.outcome, "rule_choice": report.rule_choice, "chosen": report.chosen, "results": report.results, "combined": report.combined }),
        );
        *self.benchmark_lock() = Some(report);
    }

    /// Shows a report while a timed run goes on, without logging it, and tells `notify` (ticket 28).
    fn show(&self, report: BenchmarkReport, notify: &dyn Fn(&AiStatus)) {
        *self.benchmark_lock() = Some(report);
        notify(&self.status());
    }

    /// Decides the benchmark for this start, without loading anything (ticket 11, ticket 28). Settled when it does not
    /// apply, the setting is off, a verdict is cached, a download is pending or the setup failed. Time when two
    /// backends can run this GPU and nothing settles it. The backend it names is the one in use for this start.
    fn benchmark_decide(&self, gpu: &Gpu, rule: usize, settings: &AiSettings) -> Decision {
        let candidates = self.benchmark_candidates(gpu, settings);
        if candidates.len() < 2 {
            return Decision::Settled {
                index: rule,
                report: None,
            };
        }
        let rule_id = self.slots[rule].backend.id().to_string();
        let not_run = |outcome: BenchOutcome| BenchmarkReport {
            outcome,
            rule_choice: rule_id.clone(),
            chosen: rule_id.clone(),
            results: Vec::new(),
            combined: BTreeMap::new(),
            measured_at: None,
        };
        let setting = settings.benchmark.clone();
        if setting.as_deref() == Some("off") {
            return Decision::Settled {
                index: rule,
                report: Some(not_run(BenchOutcome::Off)),
            };
        }
        let rerun = setting.as_deref() == Some("rerun");
        let key = self.benchmark_key(gpu, &candidates);
        if !rerun {
            // A stored failure or busy skip answers only inside its retry window (ticket 34); past it, the run is due.
            let fresh = settings
                .benchmarks
                .get(&key)
                .filter(|cached| cache_is_fresh(cached, unix_seconds_now()));
            if let Some(cached) = fresh.cloned() {
                let index = candidates
                    .iter()
                    .copied()
                    .find(|&i| self.slots[i].backend.id() == cached.chosen)
                    .unwrap_or(rule);
                // A finished run is shown as cached; a stored failure or busy skip keeps its own outcome.
                let outcome = match cached.outcome {
                    BenchOutcome::Ran => BenchOutcome::Cached,
                    _ => cached.outcome.clone(),
                };
                let report = BenchmarkReport {
                    outcome,
                    rule_choice: rule_id,
                    chosen: self.slots[index].backend.id().to_string(),
                    ..cached
                };
                return Decision::Settled {
                    index,
                    report: Some(report),
                };
            }
        }
        let plans: Vec<(usize, LoadPlan)> = candidates
            .iter()
            .filter_map(|&i| self.benchmark_plan(i, gpu, settings).map(|plan| (i, plan)))
            .collect();
        if plans.len() != candidates.len() {
            return Decision::Settled {
                index: rule,
                report: Some(not_run(BenchOutcome::Failed {
                    detail: "a backend has no tiers to time".into(),
                })),
            };
        }
        let missing: Vec<String> = plans
            .iter()
            .filter(|(i, plan)| !self.slots[*i].backend.installed(plan))
            .map(|(i, _)| self.slots[*i].backend.id().to_string())
            .collect();
        if !missing.is_empty() {
            return Decision::Settled {
                index: rule,
                report: Some(not_run(BenchOutcome::NeedsDownload { backends: missing })),
            };
        }
        Decision::Time {
            candidates,
            plans,
            key,
            rerun,
        }
    }

    /// The backend benchmark (ticket 11), run after AI is ready (ticket 28). The app calls this on its own thread once
    /// `start` or `recheck` has returned Ready; it does nothing when no timed run is due. Each candidate is timed three
    /// times, interleaved, on the smallest model, and the verdict is cached for the next start. The backend in use does
    /// not change: a timed run loads its own models, so the DM's plan is loaded back afterwards. Any AI request stops
    /// the run, and the rule's choice stands; the next quiet start tries again. `notify` gets the report when the run
    /// starts and when it ends.
    pub fn run_benchmark(&self, notify: &dyn Fn(&AiStatus)) {
        let _loading = self.loading_lock();
        let status = self.status();
        if status.state != AiState::Ready {
            return;
        }
        let Some(gpu) = status.device.clone() else {
            return;
        };
        let settings = AiSettings::load(&self.settings_file);
        let Some(rule) = self.slot_for(&gpu, &settings) else {
            return;
        };
        let Decision::Time {
            candidates,
            plans,
            key,
            rerun,
        } = self.benchmark_decide(&gpu, rule, &settings)
        else {
            return;
        };
        let rule_id = self.slots[rule].backend.id().to_string();
        let shown = |outcome: BenchOutcome| BenchmarkReport {
            outcome,
            rule_choice: rule_id.clone(),
            chosen: rule_id.clone(),
            results: Vec::new(),
            combined: BTreeMap::new(),
            measured_at: None,
        };
        let run = Cancel::with_deadline(Instant::now() + self.benchmark_limit);
        let admitted = {
            let mut hold = self.hold_lock();
            let free = hold.requests == 0;
            if free {
                hold.running = Some(run.clone());
            }
            free
        };
        if !admitted {
            self.settle(shown(BenchOutcome::StoppedAiInUse));
            notify(&self.status());
            return;
        }
        self.show(shown(BenchOutcome::Running), notify);

        // The models' checksums are read before the first quiet check, so the hashing is not taken for a busy machine,
        // and no timed step waits on it (ticket 34). A request that comes meanwhile stops the run at its first step.
        for (index, plan) in &plans {
            self.slots[*index].backend.prepare(plan);
        }
        let timed = self.time_candidates(&plans, &run);
        let active = self.active_slot();
        // Frees the other candidates and puts the DM's plan back on the backend in use. One turn, at background priority:
        // a request that is waiting goes first and puts the plan back itself.
        let restored = self.scheduler.run(Priority::Background, || {
            for (index, _) in &plans {
                if *index != active {
                    self.slots[*index].backend.unload();
                }
            }
            self.restore()
        });
        self.hold_lock().running = None;
        self.idle.notify_all();
        if let Err(error) = restored {
            // The DM's model did not load back. It is loaded again through the start path before AI is marked
            // unavailable (ticket 34, finding 4); the timed results are still valid, so the report is kept.
            ai_log(
                Level::Warn,
                "ai_restore_retry",
                json!({ "detail": error.to_string() }),
            );
            if self.bring_up().state != AiState::Ready {
                notify(&self.status());
                return;
            }
        }

        let report = match timed {
            Err(outcome) => {
                let mut report = shown(outcome.clone());
                // A failure, timeout, abort or busy skip is kept, so the next start does not repeat it (ticket 34).
                // A run stopped by a request is not.
                if is_cached_outcome(&outcome) {
                    report.measured_at = Some(unix_seconds_now());
                    let mut settings = AiSettings::load(&self.settings_file);
                    settings.benchmarks.insert(key, report.clone());
                    if rerun {
                        settings.benchmark = None;
                    }
                    self.save(&settings);
                }
                report
            }
            Ok(runs) => {
                let summaries: Vec<Summary> = candidates
                    .iter()
                    .map(|&i| {
                        let backend = &self.slots[i];
                        summarise(backend.backend.id(), &backend.spec.label, &runs[&i])
                    })
                    .collect();
                let verdict = decide(&summaries);
                let report = BenchmarkReport {
                    outcome: BenchOutcome::Ran,
                    rule_choice: rule_id,
                    chosen: verdict.chosen,
                    results: summaries,
                    combined: verdict.combined,
                    measured_at: SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs()),
                };
                let mut settings = AiSettings::load(&self.settings_file);
                settings.benchmarks.insert(key, report.clone());
                if rerun {
                    settings.benchmark = None;
                }
                self.save(&settings);
                report
            }
        };
        self.settle(report);
        notify(&self.status());
    }

    /// Why a timed run must stop now, if it must: a request came, or its limit passed (ticket 28).
    fn stop_reason(run: &Cancel) -> Option<BenchOutcome> {
        if run.is_requested() {
            Some(BenchOutcome::StoppedAiInUse)
        } else if run.is_expired() {
            Some(BenchOutcome::TimedOut)
        } else {
            None
        }
    }

    /// The timed runs (ticket 11): RUNS rounds, each timing every candidate in turn, so the machine's state is shared
    /// out between them. The machine is read before the first step and around each one, outside the scheduler turn,
    /// so a request never waits for a read. Each step is one turn at background priority and checks `run`.
    fn time_candidates(
        &self,
        plans: &[(usize, LoadPlan)],
        run: &Cancel,
    ) -> Result<BTreeMap<usize, Vec<RunTiming>>, BenchOutcome> {
        let load = self.monitor.sample();
        if !is_quiet(load) {
            return Err(BenchOutcome::SkippedBusy { load });
        }
        let mut runs: BTreeMap<usize, Vec<RunTiming>> =
            plans.iter().map(|(i, _)| (*i, Vec::new())).collect();
        for _ in 0..RUNS {
            for (index, plan) in plans {
                if let Some(stop) = Self::stop_reason(run) {
                    return Err(stop);
                }
                let before = self.monitor.sample();
                if !is_quiet(before) {
                    return Err(BenchOutcome::AbortedBusy { load: before });
                }
                let timing = self.scheduler.run(Priority::Background, || {
                    self.time_step(*index, plan, plans, run)
                })?;
                runs.entry(*index).or_default().push(timing);
                let after = self.monitor.sample();
                if !is_quiet(after) {
                    return Err(BenchOutcome::AbortedBusy { load: after });
                }
            }
        }
        // A request that came during the last step still stops the run, so its result is not used.
        match Self::stop_reason(run) {
            Some(stop) => Err(stop),
            None => Ok(runs),
        }
    }

    /// One turn of the timed runs: loads the candidate's smallest models and times one run. A request or the limit
    /// stops a load or a reply in progress (ticket 28).
    fn time_step(
        &self,
        index: usize,
        plan: &LoadPlan,
        plans: &[(usize, LoadPlan)],
        run: &Cancel,
    ) -> Result<RunTiming, BenchOutcome> {
        if let Some(stop) = Self::stop_reason(run) {
            return Err(stop);
        }
        // From here the backend in use may lose its model: the DM's plan is loaded back before the next request.
        self.hold_lock().displaced = true;
        for (other, _) in plans {
            self.slots[*other].backend.unload();
        }
        let backend = self.slots[index].backend.clone();
        backend
            .load(plan, run)
            .map_err(|e| Self::interrupted(e, run))?;
        backend.time_run(run).map_err(|e| Self::interrupted(e, run))
    }

    /// Why a step failed: a request or the limit stopped it, or the backend failed.
    fn interrupted(error: BackendError, run: &Cancel) -> BenchOutcome {
        Self::stop_reason(run).unwrap_or_else(|| BenchOutcome::Failed {
            detail: error.to_string(),
        })
    }

    /// Loads the DM's plan back on the backend in use, when a timed run displaced it (ticket 28). Runs inside a
    /// scheduler turn, so it never overlaps a request or a step of a timed run.
    fn restore(&self) -> Result<(), AiError> {
        let plan = {
            let hold = self.hold_lock();
            if !hold.displaced {
                return Ok(());
            }
            hold.live.clone()
        };
        if let Some(plan) = plan {
            self.backend()
                .load(&plan, &Cancel::new())
                .map_err(AiError::Backend)?;
            ai_log(Level::Info, "ai_restored", json!({ "tier": plan.tier.id }));
        }
        self.hold_lock().displaced = false;
        Ok(())
    }

    /// Remembers the plan the backend in use runs for the DM, so a timed run can put it back (ticket 28).
    fn keep_live(&self, plan: &LoadPlan) {
        let mut hold = self.hold_lock();
        hold.live = Some(plan.clone());
        hold.displaced = false;
    }

    /// The backends the benchmark still needs installed, for the download offer (ticket 11). Empty when the
    /// benchmark is off, does not apply, or its result is cached.
    fn benchmark_pending_downloads(&self, gpu: &Gpu, settings: &AiSettings) -> Vec<String> {
        if settings.benchmark.as_deref() == Some("off") {
            return Vec::new();
        }
        let candidates = self.benchmark_candidates(gpu, settings);
        if candidates.len() < 2 {
            return Vec::new();
        }
        let rerun = settings.benchmark.as_deref() == Some("rerun");
        let fresh = settings
            .benchmarks
            .get(&self.benchmark_key(gpu, &candidates))
            .is_some_and(|cached| cache_is_fresh(cached, unix_seconds_now()));
        if !rerun && fresh {
            return Vec::new();
        }
        candidates
            .iter()
            .filter(|&&i| {
                self.benchmark_plan(i, gpu, settings)
                    .is_some_and(|plan| !self.slots[i].backend.installed(&plan))
            })
            .map(|&i| self.slots[i].backend.id().to_string())
            .collect()
    }

    /// The first-run self-test, once per GPU and tier: embed a string and generate a few tokens.
    fn self_test_once(
        &self,
        settings: &mut AiSettings,
        gpu: &Gpu,
        tier: &ModelTier,
    ) -> Result<(), String> {
        let key = AiSettings::backend_gpu_key(self.backend().id(), &gpu.key);
        let passed = settings
            .self_tests
            .get(&key)
            .is_some_and(|tiers| tiers.contains(&tier.id));
        if passed {
            return Ok(());
        }
        let started = Instant::now();
        let outcome = self
            .scheduler
            .run(Priority::Foreground, || self.self_test());
        ai_log(
            if outcome.is_ok() {
                Level::Info
            } else {
                Level::Error
            },
            "ai_self_test",
            json!({
                "device": gpu.key,
                "tier": tier.id,
                "ok": outcome.is_ok(),
                "ms": millis(started.elapsed()),
                "error": outcome.as_ref().err(),
            }),
        );
        if outcome.is_ok() {
            settings
                .self_tests
                .entry(key)
                .or_default()
                .push(tier.id.clone());
            self.save(settings);
        }
        outcome
    }

    fn self_test(&self) -> Result<(), String> {
        let vector = self
            .backend()
            .embed(SELF_TEST_TEXT)
            .map_err(|e| e.to_string())?;
        if vector.is_empty() || vector.iter().any(|x| !x.is_finite()) {
            return Err("the embedding model returned an unusable vector".into());
        }
        let request = GenerateRequest::chat(
            "self-test",
            vec![
                Message::system("Answer with one word."),
                Message::user("Say ready."),
            ],
            8,
        );
        let reply = self
            .backend()
            .generate(&request, &mut |_| {}, &Cancel::new())
            .map_err(|e| e.to_string())?;
        if reply.text.trim().is_empty() {
            return Err("the generation model returned no text".into());
        }
        Ok(())
    }

    fn ready(&self) -> Result<(), AiError> {
        let status = self.status();
        match status.state {
            AiState::Ready => Ok(()),
            _ => Err(AiError::Unavailable(status.unavailable)),
        }
    }

    /// A backend failure while running: a crash marks AI unavailable until rechecked.
    fn backend_failed(&self, error: BackendError) -> AiError {
        if let BackendError::Crashed { exit, .. } = error {
            ai_log(Level::Error, "ai_crashed", json!({ "exit": exit }));
            let mut status = self.status();
            status.state = AiState::Unavailable;
            status.unavailable = Some(Unavailable::Crashed { exit });
            status.tier = None;
            status.notices.clear();
            self.set_status(status);
        }
        AiError::Backend(error)
    }

    /// Generates a reply, streaming each piece to `on_token`. Requests run one at a time in arrival order;
    /// `cancel` stops this one (also while it waits its turn).
    pub fn generate(
        &self,
        request: &GenerateRequest,
        on_token: &mut dyn FnMut(&str),
        cancel: &Cancel,
    ) -> Result<Reply, AiError> {
        self.ready()?;
        let _request = self.request(Priority::Foreground);
        let result = self.scheduler.run(Priority::Foreground, || {
            if cancel.is_cancelled() {
                return Ok(Reply {
                    cancelled: true,
                    ..Reply::default()
                });
            }
            self.ready()?;
            self.restore()?;
            self.backend()
                .generate(request, on_token, cancel)
                .map_err(AiError::Backend)
        });
        match result {
            Ok(reply) => {
                log_generation(request, &reply);
                Ok(reply)
            }
            Err(AiError::Backend(e)) => Err(self.backend_failed(e)),
            Err(e) => Err(e),
        }
    }

    /// One embedding vector. Background requests yield to every foreground request, and do not stop a timed run: they
    /// wait for it to end (ticket 34, finding 3).
    pub fn embed(&self, text: &str, priority: Priority) -> Result<Vec<f32>, AiError> {
        self.ready()?;
        let _request = self.request(priority);
        if priority == Priority::Background {
            self.wait_until_idle();
        }
        let result = self.scheduler.run(priority, || {
            self.ready()?;
            self.restore()?;
            self.backend().embed(text).map_err(AiError::Backend)
        });
        match result {
            Err(AiError::Backend(e)) => Err(self.backend_failed(e)),
            other => other,
        }
    }

    /// A proposal call. The request must carry a JSON schema (constrained decoding). The reply is parsed
    /// as `T` and passed to `check` (for example: every Node id exists). Unreadable or rejected output is
    /// retried once; a second failure is `CouldNotPropose`. The value is returned to the caller, never
    /// applied: accepting it is the engine's ordinary command.
    pub fn propose<T: DeserializeOwned>(
        &self,
        request: &GenerateRequest,
        check: impl Fn(&T) -> Result<(), String>,
    ) -> Result<T, ProposeError> {
        debug_assert!(
            request.json_schema.is_some(),
            "proposal calls use constrained decoding"
        );
        for attempt in 1..=2 {
            let reply = match self.generate(request, &mut |_| {}, &Cancel::new()) {
                Ok(reply) => reply,
                Err(AiError::Unavailable(reason)) => return Err(ProposeError::Unavailable(reason)),
                Err(AiError::Backend(_)) if self.status().state != AiState::Ready => {
                    return Err(ProposeError::Unavailable(self.status().unavailable))
                }
                Err(AiError::Backend(_)) => continue,
            };
            let rejected = match serde_json::from_str::<T>(reply.text.trim()) {
                Ok(value) => match check(&value) {
                    Ok(()) => return Ok(value),
                    Err(_) => "check",
                },
                Err(_) => "parse",
            };
            ai_log(
                Level::Warn,
                "ai_proposal_rejected",
                json!({ "kind": request.kind, "attempt": attempt, "reason": rejected }),
            );
        }
        Err(ProposeError::CouldNotPropose)
    }
}

/// The saved GPU when it is present. Otherwise the default, with a notice when a saved GPU has gone: a GPU
/// that fits a tier before one that does not, a discrete GPU before an integrated one (which shares system
/// memory and reports it as free), then the most free memory.
fn choose(devices: &[Gpu], settings: &AiSettings, fits: &dyn Fn(&Gpu) -> bool) -> Option<Chosen> {
    let best = devices
        .iter()
        .max_by_key(|g| (fits(g), !g.integrated, g.free_bytes))?;
    match &settings.device {
        Some(key) => match devices.iter().find(|g| &g.key == key) {
            Some(saved) => Some(Chosen {
                gpu: saved.clone(),
                notice: None,
            }),
            None => Some(Chosen {
                gpu: best.clone(),
                notice: Some(Notice::DeviceGone {
                    saved: settings.device_name.clone().unwrap_or_else(|| key.clone()),
                    using: best.name.clone(),
                }),
            }),
        },
        None => Some(Chosen {
            gpu: best.clone(),
            notice: None,
        }),
    }
}

fn log_load(backend: &str, plan: &LoadPlan, loaded: &Loaded, took: Duration) {
    for model in &loaded.models {
        ai_log(
            Level::Info,
            "model_load",
            json!({
                "backend": backend,
                "tier": plan.tier.id,
                "device": plan.gpu.key,
                "role": model.role,
                "path": model.path,
                "size_bytes": model.size_bytes,
                "sha256": model.sha256,
                "load_ms": model.load_ms,
            }),
        );
    }
    ai_log(
        Level::Info,
        "ai_loaded",
        json!({
            "backend": backend,
            "tier": plan.tier.id,
            "device": plan.gpu.key,
            "load_ms": millis(took),
            "estimated_bytes": plan.tier.footprint_bytes,
            "measured_bytes": loaded.device_bytes_used,
            "budget_bytes": plan.budget_bytes,
        }),
    );
}

fn log_generation(request: &GenerateRequest, reply: &Reply) {
    let generating = reply
        .total
        .saturating_sub(reply.first_token.unwrap_or_default())
        .max(Duration::from_millis(1));
    let verbose = verbose_ai();
    let prompt: String = request
        .messages
        .iter()
        .map(|m| format!("{}: {}", m.role, m.content))
        .collect::<Vec<_>>()
        .join("\n");
    ai_log(
        Level::Info,
        "ai_generation",
        json!({
            "kind": request.kind,
            "tokens": reply.tokens,
            "first_token_ms": reply.first_token.map(millis),
            "total_ms": millis(reply.total),
            "tokens_per_second": f64::from(reply.tokens) / generating.as_secs_f64(),
            "cancelled": reply.cancelled,
            "constrained": request.json_schema.is_some(),
            "prompt": ai_text(verbose, &prompt),
            "reply": ai_text(verbose, &reply.text),
        }),
    );
}
