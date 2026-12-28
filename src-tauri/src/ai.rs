//! The shell's side of local AI (ADR 0022): builds the backend, starts the supervisor off the UI thread,
//! and converts its values for the UI. The rules live in the `inference` crate.
//!
//! The e2e build runs the fake backend: a debug build with DM_WORLD_FAKE_AI set to a JSON file describing
//! fake GPUs. Release builds ignore it and always run the real sidecar.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use inference::{
    Ai, AiStatus, Backend, Cancel, FakeBackend, GenerateRequest, Message, ModelFolder,
    PickerDevice, SidecarBackend, MODEL_FOLDER_ENV,
};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

/// Debug builds only: a JSON file describing the fake backend (the e2e harness writes it).
pub(crate) const FAKE_AI_ENV: &str = "DM_WORLD_FAKE_AI";
/// Emitted with the new AiStatus whenever it changes outside a command (the start-up load).
pub(crate) const STATUS_EVENT: &str = "ai-status";
/// The tier data file, validated by the engine (ADR 0010); a test in world-engine checks it parses.
pub(crate) const TIER_FILE: &str = include_str!("../../data/ai/model-tiers.json");

pub struct AiShell {
    ai: Arc<Ai>,
    /// Running generations by the UI's request id, so Cancel can reach them.
    cancels: Mutex<HashMap<u32, Cancel>>,
}

impl AiShell {
    /// The inference backend in use, named in the diagnostic bundle (ticket 07).
    pub(crate) fn backend_id(&self) -> String {
        self.ai.backend_id().to_string()
    }
}

/// The fake backends the description names (the primary, and a second one when it names one, ticket 35).
fn fake_backends(data_dir: &Path) -> Option<Vec<FakeBackend>> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let path = std::env::var_os(FAKE_AI_ENV).filter(|v| !v.is_empty())?;
    let json = std::fs::read_to_string(path).ok()?;
    let folder = ModelFolder::resolve(data_dir, std::env::var_os(MODEL_FOLDER_ENV));
    FakeBackend::from_config(&json, &folder).ok()
}

/// Creates the supervisor and starts it on a worker thread: probing Vulkan and loading a model can take
/// seconds, and a broken driver must not stop the window from opening.
pub fn init(app: &AppHandle, data_dir: &Path) -> Result<(), String> {
    let tiers = world_engine::parse_model_tiers(TIER_FILE).map_err(|e| e.to_string())?;
    // One backend per entry in the tier file (ticket 08). The shipped data lists Vulkan only, so the
    // choice is Vulkan until CUDA's assets are added as data (ticket 09).
    let backends: Vec<Arc<dyn Backend>> = match fake_backends(data_dir) {
        Some(fakes) => fakes
            .into_iter()
            .map(|fake| -> Arc<dyn Backend> { Arc::new(fake) })
            .collect(),
        None => {
            let mut backends: Vec<Arc<dyn Backend>> = Vec::new();
            for spec in &tiers.backends {
                backends.push(Arc::new(SidecarBackend::new(
                    ModelFolder::resolve(data_dir, std::env::var_os(MODEL_FOLDER_ENV)),
                    data_dir.join("ai-checksums.json"),
                    spec,
                )?));
            }
            backends
        }
    };
    let ai = Arc::new(Ai::with_backends(
        backends,
        tiers,
        data_dir.join("ai-settings.json"),
    ));
    app.manage(AiShell {
        ai: ai.clone(),
        cancels: Mutex::new(HashMap::new()),
    });
    let app = app.clone();
    std::thread::spawn(move || {
        let status = ai.start();
        let _ = app.emit(STATUS_EVENT, status);
        // AI is ready on the rule's choice already; the backend benchmark runs after it, off the startup path (ticket 28).
        ai.run_benchmark(&|status| {
            let _ = app.emit(STATUS_EVENT, status.clone());
        });
    });
    Ok(())
}

/// Runs the backend benchmark on its own thread once a start, recheck or GPU choice has brought AI up (ticket 28).
/// Nothing waits for it: AI already answers on the rule's choice.
pub(crate) fn spawn_benchmark(app: &AppHandle, ai: Arc<Ai>) {
    let app = app.clone();
    std::thread::spawn(move || {
        ai.run_benchmark(&|status| {
            let _ = app.emit(STATUS_EVENT, status.clone());
        });
    });
}

impl AiShell {
    /// The supervisor, for features that run models on it (embedding refresh in lore.rs, Session Log proposals) and
    /// for model delivery, which asks it which tier to fetch (delivery.rs).
    pub fn ai(&self) -> Arc<Ai> {
        self.ai.clone()
    }
}

/// Frees the GPU when the app exits.
pub fn end(app: &AppHandle) {
    if let Some(shell) = app.try_state::<AiShell>() {
        shell.ai.shutdown();
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())
}

/// The state now; never waits for a load.
#[tauri::command]
pub fn ai_status(state: State<AiShell>) -> AiStatus {
    state.ai.status()
}

/// Every GPU with its memory now, the selected one, failed marks, and what each would fit.
#[tauri::command]
pub async fn gpu_picker(state: State<'_, AiShell>) -> Result<Vec<PickerDevice>, String> {
    crate::diag::tracked("gpu_picker", async move {
        let ai = state.ai.clone();
        blocking(move || ai.picker()).await
    })
    .await
}

/// Remembers the GPU, clears its failed mark (the picker's Retry), and loads on it.
#[tauri::command]
pub async fn choose_gpu(
    app: AppHandle,
    state: State<'_, AiShell>,
    key: String,
) -> Result<AiStatus, String> {
    crate::diag::tracked("choose_gpu", async move {
        let ai = state.ai.clone();
        let status = blocking({
            let ai = ai.clone();
            move || ai.choose_gpu(&key)
        })
        .await?;
        let _ = app.emit(STATUS_EVENT, status.clone());
        spawn_benchmark(&app, ai);
        Ok(status)
    })
    .await
}

/// Checks VRAM again: loads if AI is off and now fits; never evicts a running model.
#[tauri::command]
pub async fn recheck_ai(app: AppHandle, state: State<'_, AiShell>) -> Result<AiStatus, String> {
    crate::diag::tracked("recheck_ai", async move {
        let ai = state.ai.clone();
        let status = blocking({
            let ai = ai.clone();
            move || ai.recheck()
        })
        .await?;
        let _ = app.emit(STATUS_EVENT, status.clone());
        spawn_benchmark(&app, ai);
        Ok(status)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyDto {
    text: String,
    tokens: u32,
    cancelled: bool,
    first_token_ms: Option<u64>,
}

/// One plain chat turn, streamed piece by piece over `on_token`. Used by the AI panel's "Try the model";
/// later features build their own prompts on the same supervisor.
#[tauri::command]
pub async fn ai_generate(
    state: State<'_, AiShell>,
    request_id: u32,
    prompt: String,
    on_token: Channel<String>,
) -> Result<ReplyDto, String> {
    crate::diag::tracked("ai_generate", async move {
        let cancel = Cancel::new();
        state
            .cancels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(request_id, cancel.clone());
        let ai = state.ai.clone();
        let result = blocking(move || {
            let request = GenerateRequest::chat(
                "chat",
                vec![
                    Message::system("You are a concise assistant for a Dungeon Master."),
                    Message::user(prompt),
                ],
                256,
            );
            ai.generate(
                &request,
                &mut |piece| {
                    let _ = on_token.send(piece.to_string());
                },
                &cancel,
            )
        })
        .await;
        state
            .cancels
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&request_id);
        let reply = result?.map_err(|e| e.to_string())?;
        Ok(ReplyDto {
            text: reply.text,
            tokens: reply.tokens,
            cancelled: reply.cancelled,
            first_token_ms: reply
                .first_token
                .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
        })
    })
    .await
}

/// Model-assisted Session Log Proposals (ticket 09): the model's Predicates and flips for the Session Log's
/// mention-based candidates. Reads the World and asks the model; writes nothing. Accepting a suggestion is the
/// ordinary Edge command through mutate().
#[tauri::command]
pub async fn ai_session_proposals(
    state: State<'_, AiShell>,
    world_path: String,
    session_node_id: i64,
) -> Result<world_engine::AiSessionSuggestions, String> {
    crate::diag::tracked("ai_session_proposals", async move {
        let ai = state.ai.clone();
        blocking(move || {
            inference::suggest_session_proposals(&ai, Path::new(&world_path), session_node_id)
                .map_err(|e| e.to_string())
        })
        .await?
    })
    .await
}

/// Cancels a running or queued generation; does nothing when it has finished.
#[tauri::command]
pub fn ai_cancel(state: State<AiShell>, request_id: u32) {
    if let Some(cancel) = state
        .cancels
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&request_id)
    {
        cancel.cancel();
    }
}
