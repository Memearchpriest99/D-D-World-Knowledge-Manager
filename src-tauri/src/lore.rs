//! The shell's side of embeddings (ticket 04, ADR 0012): one background refresher for the open World, its
//! progress for the UI, lore search, the lore assistant (ticket 05) and its saved conversations (ticket 10). The rules live in the `embeddings` crate; the engine stores and
//! searches the vectors and the inference supervisor makes them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use embeddings::{
    Answer, Conversation, LoreSearch, Progress, Refresher, SavedConversation, MIN_SCORE,
    REFRESH_DELAY,
};
use inference::{Ai, Cancel};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use world_engine::{ConversationSummary, EngineError};

/// Emitted with a Progress whenever the open World's index counts change.
const PROGRESS_EVENT: &str = "embedding-progress";

pub struct LoreShell {
    ai: Arc<Ai>,
    /// The embedding model every tier shares; vectors made by another model are stale.
    model: String,
    refresher: Refresher,
    /// The assistant's weak-retrieval threshold.
    min_score: f32,
    /// Running assistant answers by the UI's request id, so Cancel can reach them.
    answers: Mutex<HashMap<u32, Cancel>>,
}

/// The assistant's weak-retrieval threshold: MIN_SCORE, or in a debug build the fake AI file's
/// `assistantMinScore` (the e2e harness sets it to suit the fake's word-overlap scores).
fn min_score() -> f32 {
    let fake = cfg!(debug_assertions)
        .then(|| std::env::var_os(crate::ai::FAKE_AI_ENV))
        .flatten()
        .filter(|v| !v.is_empty())
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok())
        .and_then(|config| config.get("assistantMinScore")?.as_f64());
    fake.map_or(MIN_SCORE, |score| score as f32)
}

/// Starts the refresher. Call after `ai::init`.
pub fn init(app: &AppHandle) -> Result<(), String> {
    let ai = app.state::<crate::ai::AiShell>().ai();
    let tiers = world_engine::parse_model_tiers(crate::ai::TIER_FILE).map_err(|e| e.to_string())?;
    let model = embeddings::shared_embedding_model(&tiers)
        .ok_or_else(|| "the model tier file lists no tiers".to_string())?;
    let emitter = app.clone();
    let refresher = Refresher::new(ai.clone(), model.clone(), REFRESH_DELAY, move |p| {
        let _ = emitter.emit(PROGRESS_EVENT, p);
    });
    app.manage(LoreShell {
        ai,
        model,
        refresher,
        min_score: min_score(),
        answers: Mutex::new(HashMap::new()),
    });
    Ok(())
}

/// The window opened (or restored) this World: keep its vectors fresh, backfilling what is missing.
pub fn world_opened(app: &AppHandle, path: &str) {
    if let Some(shell) = app.try_state::<LoreShell>() {
        shell.refresher.open(Path::new(path));
    }
}

pub fn world_closed(app: &AppHandle) {
    if let Some(shell) = app.try_state::<LoreShell>() {
        shell.refresher.close();
    }
}

/// The open World's index counts, or None before the refresher has looked at it.
#[tauri::command]
pub fn embedding_status(state: State<LoreShell>) -> Option<Progress> {
    state.refresher.progress()
}

/// Searches by meaning (public index, or the full index with `include_secrets`), or by keyword over titles
/// and hooks when the embedding model is unavailable.
#[tauri::command]
pub async fn search_lore(
    state: State<'_, LoreShell>,
    world_path: String,
    query: String,
    include_secrets: bool,
) -> Result<LoreSearch, String> {
    crate::diag::tracked("search_lore", async move {
        let ai = state.ai.clone();
        let model = state.model.clone();
        tauri::async_runtime::spawn_blocking(move || {
            embeddings::search(
                &ai,
                &model,
                &PathBuf::from(world_path),
                &query,
                include_secrets,
            )
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(crate::to_message)
    })
    .await
}

/// Answers a question about the World in a conversation (the UI holds it), streaming the reply over
/// `on_token`. Retrieval uses the full index only when the conversation includes secrets; without AI the
/// answer is keyword results. Reads the World; writes nothing.
#[tauri::command]
pub async fn ask_lore(
    state: State<'_, LoreShell>,
    world_path: String,
    request_id: u32,
    conversation: Conversation,
    question: String,
    on_token: Channel<String>,
) -> Result<Answer, String> {
    crate::diag::tracked("ask_lore", async move {
        let cancel = Cancel::new();
        state
            .answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(request_id, cancel.clone());
        let ai = state.ai.clone();
        let model = state.model.clone();
        let min_score = state.min_score;
        let result = tauri::async_runtime::spawn_blocking(move || {
            embeddings::ask(
                &ai,
                &model,
                &PathBuf::from(world_path),
                &conversation,
                &question,
                min_score,
                &mut |piece| {
                    let _ = on_token.send(piece.to_string());
                },
                &cancel,
            )
        })
        .await;
        state
            .answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&request_id);
        result
            .map_err(|e| e.to_string())?
            .map_err(crate::to_message)
    })
    .await
}

/// Cancels a running assistant answer; does nothing when it has finished.
#[tauri::command]
pub fn cancel_lore_answer(state: State<LoreShell>, request_id: u32) {
    if let Some(cancel) = state
        .answers
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&request_id)
    {
        cancel.cancel();
    }
}

/// Runs a conversation-history call off the main thread (a delete also cleans every Checkpoint).
async fn history<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, EngineError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
        .map_err(crate::to_message)
}

/// Saves the conversation after an answer (ADR 0023): a new one when `id` is None. Not undoable and does not
/// move the World revision.
#[tauri::command]
pub async fn save_conversation(
    world_path: String,
    id: Option<String>,
    conversation: Conversation,
) -> Result<ConversationSummary, String> {
    crate::diag::tracked("save_conversation", async move {
        history(move || embeddings::save_chat(Path::new(&world_path), id.as_deref(), &conversation))
            .await
    })
    .await
}

/// The World's saved conversations, most recently updated first.
#[tauri::command]
pub async fn list_conversations(world_path: String) -> Result<Vec<ConversationSummary>, String> {
    crate::diag::tracked("list_conversations", async move {
        history(move || embeddings::list_saved_conversations(Path::new(&world_path))).await
    })
    .await
}

/// Reopens a saved conversation.
#[tauri::command]
pub async fn load_conversation(
    world_path: String,
    id: String,
) -> Result<SavedConversation, String> {
    crate::diag::tracked("load_conversation", async move {
        history(move || embeddings::open_saved_conversation(Path::new(&world_path), &id)).await
    })
    .await
}

/// Deletes a saved conversation from the World file and every Checkpoint of it.
#[tauri::command]
pub async fn delete_conversation(world_path: String, id: String) -> Result<(), String> {
    crate::diag::tracked("delete_conversation", async move {
        history(move || embeddings::delete_saved_conversation(Path::new(&world_path), &id)).await
    })
    .await
}
