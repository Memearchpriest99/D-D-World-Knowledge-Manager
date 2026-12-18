//! The shell's side of model delivery (ADR 0011): offers the download when the chosen tier's files are
//! missing, runs it off the UI thread with progress over a channel, then re-checks AI so the new model
//! loads. The rules live in the `model-delivery` crate; the tier comes from the AI supervisor.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use diagnostics::{log, Level, Origin};
use inference::{Ai, AiStatus, Cancel, ModelFolder, MODEL_FOLDER_ENV};
use model_delivery::{
    parse_asset_manifest, plan_delivery, AssetManifest, DeliveryPlan, Downloader, Progress,
    BASE_URL_ENV,
};
use serde::Serialize;
use serde_json::json;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ai::{AiShell, STATUS_EVENT, TIER_FILE};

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

/// What the AI panel offers: the plan, and whether this build knows where to download from.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadOffer {
    configured: bool,
    plan: DeliveryPlan,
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
    /// The files the tier the supervisor would load still needs, or None when nothing is missing (or no
    /// tier fits, which the AI banner already explains).
    fn plan(&self, ai: &Ai) -> Option<DeliveryPlan> {
        let manifest = self.manifest.as_ref()?;
        let install = ai.install_choice()?;
        let mut plan = plan_delivery(
            manifest,
            &install.tier,
            &install.backend,
            &self.folder,
            &self.checksum_cache,
        );
        plan.device = Some(install.gpu.name);
        (!plan.is_empty()).then_some(plan)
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
            shell.plan(&ai).map(|plan| DownloadOffer {
                configured: shell.configured(&plan),
                plan,
            })
        })
        .await
    })
    .await
}

/// Downloads the missing files, streaming progress, then re-checks AI so the model loads. Parts already
/// fetched are kept when it stops, so pressing Download again continues.
#[tauri::command]
pub async fn download_models(
    app: AppHandle,
    on_progress: Channel<Progress>,
) -> Result<AiStatus, String> {
    crate::diag::tracked("download_models", async move {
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
        result?;
        let ai = app.state::<AiShell>().ai();
        let status = blocking(move || ai.recheck()).await?;
        let _ = app.emit(STATUS_EVENT, status.clone());
        Ok(status)
    })
    .await
}

fn fetch(app: &AppHandle, on_progress: &Channel<Progress>, cancel: &Cancel) -> Result<(), String> {
    let shell = app.state::<DeliveryShell>();
    let ai = app.state::<AiShell>().ai();
    let Some(plan) = shell.plan(&ai) else {
        return Ok(());
    };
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
        .map_err(|e| e.to_string())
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
