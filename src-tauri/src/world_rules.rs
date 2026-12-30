//! World Rules as pinned context (ADR 0027), as the Label catalogue reads it: the pinned text, how much of the
//! budget it uses and which rules it leaves out. The engine builds the text and the AI prompts send it
//! (`inference::pinned_rules`); this only passes it on. Reads the World; writes nothing.

use std::path::Path;

use tauri::State;
use world_engine::PinnedContext;

use crate::ai::AiShell;

/// The World Rules pinned text for the Label catalogue, with each rule's DM Secrets, as the Lore Assistant sends it
/// (ADR 0027, ADR 0034).
#[tauri::command]
pub async fn world_rules_status(
    state: State<'_, AiShell>,
    world_path: String,
) -> Result<PinnedContext, String> {
    crate::diag::tracked("world_rules_status", async move {
        let ai = state.ai();
        tauri::async_runtime::spawn_blocking(move || {
            inference::pinned_rules(&ai, Path::new(&world_path)).map_err(crate::to_message)
        })
        .await
        .map_err(|e| e.to_string())?
    })
    .await
}
