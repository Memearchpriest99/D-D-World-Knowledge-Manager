//! The shell's side of saved onboarding summaries (ADR 0023, ADR 0037): lists, opens and deletes the summaries a
//! World holds. Onboarding itself is removed; no new summaries are made. A delete also cleans every Checkpoint.

use std::path::Path;

use inference::SavedOnboardingSummary;
use world_engine::{ConversationSummary, EngineError};

/// Runs an onboarding-summary record call off the main thread (a delete also cleans every Checkpoint).
async fn record<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, EngineError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
        .map_err(crate::to_message)
}

/// The World's onboarding summaries, most recent first.
#[tauri::command]
pub async fn list_onboarding_summaries(
    world_path: String,
) -> Result<Vec<ConversationSummary>, String> {
    crate::diag::tracked("list_onboarding_summaries", async move {
        record(move || inference::list_onboarding_summaries(Path::new(&world_path))).await
    })
    .await
}

/// Reopens a saved onboarding summary.
#[tauri::command]
pub async fn load_onboarding_summary(
    world_path: String,
    id: String,
) -> Result<SavedOnboardingSummary, String> {
    crate::diag::tracked("load_onboarding_summary", async move {
        record(move || inference::open_onboarding_summary(Path::new(&world_path), &id)).await
    })
    .await
}

/// Deletes an onboarding summary from the World file and every Checkpoint of it.
#[tauri::command]
pub async fn delete_onboarding_summary(world_path: String, id: String) -> Result<(), String> {
    crate::diag::tracked("delete_onboarding_summary", async move {
        record(move || inference::delete_onboarding_summary(Path::new(&world_path), &id)).await
    })
    .await
}
