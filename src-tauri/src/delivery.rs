//! The shell's side of model delivery (ADR 0011): offers the download when the chosen tier's files are
//! missing, runs it off the UI thread with progress over a channel, then re-checks AI so the new model
//! loads. The rules live in the `model-delivery` crate; the tier comes from the AI supervisor.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use diagnostics::{log, Level, Origin};
use inference::{Ai, AiState, AiStatus, Cancel, ModelFolder, MODEL_FOLDER_ENV};
use model_delivery::{
    parse_asset_manifest, plan_delivery, AssetManifest, DeliveryPlan, Downloader, Progress,
    BASE_URL_ENV,
};
use serde::Serialize;
use serde_json::json;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ai::{AiShell, FAKE_AI_ENV, STATUS_EVENT, TIER_FILE};

/// The pinned release assets, validated against the tier file at start-up.
const ASSET_FILE: &str = include_str!("../../data/ai/model-assets.json");

pub struct DeliveryShell {
    manifest: Option<AssetManifest>,
    folder: ModelFolder,
    checksum_cache: PathBuf,
    base_url: String,
    /// The running download, so Cancel can reach it; also stops a second one starting.
    running: Mutex<Option<Cancel>>,
}

/// What the AI panel offers: the plan, whether this build knows where to download from, and the part of the
/// plan that only the backend benchmark needs (ticket 11).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadOffer {
    configured: bool,
    plan: DeliveryPlan,
    benchmark: Option<BenchmarkOffer>,
}

/// The extra download the backend benchmark needs: the other backend's engine and the smallest model, which the
/// offer shows before anything is fetched (ticket 11). The DM can see it, then decide.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkOffer {
    /// The backends the benchmark times that are not yet installed.
    backends: Vec<String>,
    labels: Vec<String>,
    /// The bytes those files add to the plan.
    bytes: u64,
}

pub fn init(app: &AppHandle, data_dir: &Path) {
    let manifest = world_engine::parse_model_tiers(TIER_FILE)
        .map_err(|e| e.to_string())
        .and_then(|tiers| parse_asset_manifest(ASSET_FILE, &tiers).map_err(|e| e.to_string()));
    let manifest = match manifest {
        Ok(m) => Some(m),
        Err(detail) => {
            log(
                Level::Error,
                Origin::Engine,
                "model_manifest_invalid",
                json!({ "detail": detail }),
            );
            None
        }
    };
    let base_url = std::env::var(BASE_URL_ENV)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| manifest.as_ref().map(|m| m.base_url.clone()))
        .unwrap_or_default();
    app.manage(DeliveryShell {
        manifest,
        folder: ModelFolder::resolve(data_dir, std::env::var_os(MODEL_FOLDER_ENV)),
        checksum_cache: data_dir.join("ai-checksums.json"),
        base_url,
        running: Mutex::new(None),
    });
}

impl DeliveryShell {
    /// What the licence screen reads (ticket 32): the pinned manifest (None when this build's manifest is invalid), the
    /// model folder and the checksum cache.
    pub fn licence_facts(&self) -> (Option<&AssetManifest>, &ModelFolder, &Path) {
        (
            self.manifest.as_ref(),
            &self.folder,
            self.checksum_cache.as_path(),
        )
    }

    /// The files the tier the supervisor would load still needs, plus what the backend benchmark needs (ticket
    /// 11), or None when nothing is missing (or no tier fits, which the AI banner already explains).
    fn plan(&self, ai: &Ai) -> Option<(DeliveryPlan, Option<BenchmarkOffer>)> {
        let manifest = self.manifest.as_ref()?;
        let install = ai.install_choice()?;
        let mut plan = plan_delivery(
            manifest,
            &install.tier,
            &install.backend,
            &self.folder,
            &self.checksum_cache,
        );
        let benchmark = self.benchmark_extra(ai, manifest, &mut plan);
        plan.device = Some(install.gpu.name);
        (!plan.is_empty()).then_some((plan, benchmark))
    }

    /// Adds to the plan the engine and smallest model of each backend the benchmark still needs (ticket 11).
    /// Files already in the plan are not added twice.
    fn benchmark_extra(
        &self,
        ai: &Ai,
        manifest: &AssetManifest,
        plan: &mut DeliveryPlan,
    ) -> Option<BenchmarkOffer> {
        let backends = ai.benchmark_downloads();
        if backends.is_empty() {
            return None;
        }
        let tiers = world_engine::parse_model_tiers(TIER_FILE).ok()?;
        let mut offer = BenchmarkOffer {
            backends: Vec::new(),
            labels: Vec::new(),
            bytes: 0,
        };
        // The extra files are collected first and merged once every backend has resolved, so an early return
        // leaves the plan exactly as it was.
        let mut extra_files = Vec::new();
        for backend in backends {
            let spec = tiers.backend(&backend)?;
            let smallest = spec.tiers.first()?;
            let extra = plan_delivery(
                manifest,
                smallest,
                &backend,
                &self.folder,
                &self.checksum_cache,
            );
            for file in extra.files {
                let listed = plan
                    .files
                    .iter()
                    .chain(&extra_files)
                    .any(|f| f.path == file.path);
                if listed {
                    continue;
                }
                offer.bytes += file.size_bytes;
                extra_files.push(file);
            }
            offer.backends.push(backend);
            offer.labels.push(spec.label.clone());
        }
        plan.files.extend(extra_files);
        plan.refresh(manifest);
        Some(offer)
    }

    fn configured(&self, plan: &DeliveryPlan) -> bool {
        !self.base_url.trim().is_empty()
            || plan
                .files
                .iter()
                .flat_map(|f| &f.parts)
                .all(|p| p.url.is_some())
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())
}

/// The download the AI panel offers, or null when the tier is installed.
#[tauri::command]
pub async fn model_download_plan(app: AppHandle) -> Result<Option<DownloadOffer>, String> {
    crate::diag::tracked("model_download_plan", async move {
        blocking(move || {
            let shell = app.state::<DeliveryShell>();
            let ai = app.state::<AiShell>().ai();
            shell.plan(&ai).map(|(plan, benchmark)| DownloadOffer {
                configured: shell.configured(&plan),
                plan,
                benchmark,
            })
        })
        .await
    })
    .await
}

/// Downloads the missing files, streaming progress, then re-checks AI so the model loads. Parts already
/// fetched are kept when it stops, so pressing Download again continues. AI that is on keeps running: nothing
/// is reloaded, and the new files take effect at Check Again (ticket 27).
#[tauri::command]
pub async fn download_models(
    app: AppHandle,
    on_progress: Channel<Progress>,
) -> Result<AiStatus, String> {
    crate::diag::tracked("download_models", async move {
        let ai = app.state::<AiShell>().ai();
        let was_on = ai.status().state == AiState::Ready;
        let cancel = {
            let shell = app.state::<DeliveryShell>();
            let mut running = shell.running.lock().unwrap_or_else(|e| e.into_inner());
            if running.is_some() {
                return Err("A download is already running.".into());
            }
            let cancel = Cancel::new();
            *running = Some(cancel.clone());
            cancel
        };
        let worker = app.clone();
        let result = blocking(move || {
            // reqwest's blocking client must not run on an async runtime thread, so it gets its own thread.
            std::thread::spawn(move || fetch(&worker, &on_progress, &cancel))
                .join()
                .unwrap_or_else(|_| Err("The download stopped unexpectedly.".into()))
        })
        .await
        .and_then(|r| r);
        *app.state::<DeliveryShell>()
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        // Licence texts alone leave AI as it is. A model or engine file means a recheck, which starts the benchmark
        // when a second backend's engine is now in place (ticket 34, finding 1).
        let fetched_models = result?;
        if was_on && !fetched_models {
            return Ok(ai.status());
        }
        let recheck = ai.clone();
        let status = blocking(move || recheck.recheck()).await?;
        let _ = app.emit(STATUS_EVENT, status.clone());
        crate::ai::spawn_benchmark(&app, ai);
        Ok(status)
    })
    .await
}

/// Fetches the plan's missing files. True when it fetched a model or engine file, not only licence texts.
fn fetch(
    app: &AppHandle,
    on_progress: &Channel<Progress>,
    cancel: &Cancel,
) -> Result<bool, String> {
    let shell = app.state::<DeliveryShell>();
    let ai = app.state::<AiShell>().ai();
    let Some((plan, _)) = shell.plan(&ai) else {
        return Ok(false);
    };
    let fetches_models = plan.fetches_models();
    if fake_downloads() {
        write_placeholders(&plan, &shell.folder).map_err(|e| e.to_string())?;
        return Ok(fetches_models);
    }
    let downloader = Downloader::new(
        shell.base_url.clone(),
        shell.folder.clone(),
        shell.checksum_cache.clone(),
    );
    // A few updates a second are enough for a progress bar.
    let mut last: Option<(Instant, String)> = None;
    let mut send = |p: &Progress| {
        let due = match &last {
            Some((at, file)) => {
                at.elapsed() >= Duration::from_millis(200)
                    || *file != p.file
                    || p.done_bytes == p.total_bytes
            }
            None => true,
        };
        if due {
            last = Some((Instant::now(), p.file.clone()));
            let _ = on_progress.send(p.clone());
        }
    };
    downloader
        .fetch(&plan, &mut send, cancel)
        .map_err(|e| e.to_string())?;
    Ok(fetches_models)
}

/// Debug builds whose fake AI description names a second backend (ticket 35). The e2e run then writes each planned
/// file as a placeholder instead of fetching it, so the recheck and the benchmark run on the real path without the
/// release's gigabytes. Release builds never read the description.
fn fake_downloads() -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    let Some(path) = std::env::var_os(FAKE_AI_ENV).filter(|v| !v.is_empty()) else {
        return false;
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok())
        .is_some_and(|value| value.get("secondBackend").is_some())
}

fn write_placeholders(plan: &DeliveryPlan, folder: &ModelFolder) -> std::io::Result<()> {
    for file in &plan.files {
        let path = folder.root().join(&file.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, b"fake")?;
    }
    Ok(())
}

/// Stops the running download; what has arrived is kept.
#[tauri::command]
pub fn cancel_model_download(state: State<DeliveryShell>) {
    if let Some(cancel) = state
        .running
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        cancel.cancel();
    }
}
