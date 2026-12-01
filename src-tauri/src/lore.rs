//! The shell's side of embeddings (ticket 04, ADR 0012): one background refresher for the open World, its
//! progress for the UI, and lore search. The rules live in the `embeddings` crate; the engine stores and
//! searches the vectors and the inference supervisor makes them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use embeddings::{LoreSearch, Progress, Refresher, REFRESH_DELAY};
use inference::Ai;
use tauri::{AppHandle, Emitter, Manager, State};

/// Emitted with a Progress whenever the open World's index counts change.
const PROGRESS_EVENT: &str = "embedding-progress";

pub struct LoreShell {
    ai: Arc<Ai>,
    /// The embedding model every tier shares; vectors made by another model are stale.
    model: String,
    refresher: Refresher,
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
}
