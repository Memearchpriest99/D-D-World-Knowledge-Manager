//! The shell's side of onboarding (ADR 0014): reads the World for the harness, runs a turn on the AI
//! supervisor off the UI thread, and accepts a proposal through the engine. When onboarding ends, the model
//! drafts a summary of the Nodes it created and the summary the DM approves is kept in the World in place of
//! the transcript, which is never stored (ADR 0023). The rules live in
//! `inference::Onboarding` (prompts and stages from data/onboarding/modes.json) and the World Engine.

use std::path::Path;
use std::sync::OnceLock;

use inference::{
    parse_onboarding, CreatedNode, Message, Onboarding, OnboardingMode, OnboardingSummary, Redo,
    SavedOnboardingSummary, SummaryRequest, Turn, TurnReply,
};
use serde::Deserialize;
use tauri::State;
use world_engine::{
    AcceptedProposal, ConversationSummary, EngineError, GraphSummary, NodeProposal,
};

use crate::ai::AiShell;

/// Stage lists and prompts (ticket 07 adds modes here without code changes).
const ONBOARDING_FILE: &str = include_str!("../../data/onboarding/modes.json");

fn onboarding() -> Result<&'static Onboarding, String> {
    static DATA: OnceLock<Result<Onboarding, String>> = OnceLock::new();
    DATA.get_or_init(|| parse_onboarding(ONBOARDING_FILE))
        .as_ref()
        .map_err(Clone::clone)
}

#[derive(Deserialize)]
pub struct MessageDto {
    role: String,
    content: String,
}

/// What the harness needs from the World: the accepted-content summary, every title and the Labels. The
/// summary leaves out the World Rules the pinned text already holds (`pinned_ids`), so each is sent once (ADR
/// 0027). The World Rules and Needs detail Labels are not offered to the model, as the Session Log Label is not.
fn world_context(
    world_path: &str,
    pinned_ids: &[i64],
) -> Result<(GraphSummary, Vec<String>, Vec<String>), String> {
    let path = Path::new(world_path);
    let mut summary = world_engine::graph_summary(path, None).map_err(crate::to_message)?;
    summary.nodes.retain(|n| !pinned_ids.contains(&n.id));
    let titles = world_engine::list_nodes(path)
        .map_err(crate::to_message)?
        .into_iter()
        .map(|n| n.title)
        .collect();
    let labels = world_engine::list_labels(path)
        .map_err(crate::to_message)?
        .into_iter()
        .map(|l| l.name)
        .filter(|name| {
            name != world_engine::SESSION_LOG_LABEL
                && name != world_engine::WORLD_RULES_LABEL
                && name != world_engine::NEEDS_DETAIL_LABEL
        })
        .collect();
    Ok((summary, titles, labels))
}

/// Every Onboarding Mode with its stages, for the chooser and the no-AI checklist.
#[tauri::command]
pub fn onboarding_modes() -> Result<Vec<OnboardingMode>, String> {
    Ok(onboarding()?.modes.clone())
}

/// One onboarding turn: the model's reply and its proposals. Writes nothing.
#[tauri::command]
pub async fn onboarding_turn(
    state: State<'_, AiShell>,
    world_path: String,
    mode: String,
    stage: usize,
    history: Vec<MessageDto>,
    text: String,
) -> Result<TurnReply, String> {
    crate::diag::tracked("onboarding_turn", async move {
        let ai = state.ai();
        tauri::async_runtime::spawn_blocking(move || {
            let data = onboarding()?;
            let rules = inference::pinned_rules(&ai, Path::new(&world_path), false)
                .map_err(crate::to_message)?;
            let (summary, known_titles, labels) = world_context(&world_path, &rules.ids())?;
            let turn = Turn {
                mode,
                stage,
                summary,
                known_titles,
                labels,
                history: history
                    .into_iter()
                    .map(|m| Message {
                        role: m.role,
                        content: m.content,
                    })
                    .collect(),
                text,
                rules,
            };
            data.turn(&ai, &turn).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    })
    .await
}

/// Sends one proposal back with the DM's note; the model's replacement. Writes nothing.
#[tauri::command]
pub async fn onboarding_redo(
    state: State<'_, AiShell>,
    world_path: String,
    mode: String,
    stage: usize,
    proposal: NodeProposal,
    note: String,
) -> Result<NodeProposal, String> {
    crate::diag::tracked("onboarding_redo", async move {
        let ai = state.ai();
        tauri::async_runtime::spawn_blocking(move || {
            let data = onboarding()?;
            let rules = inference::pinned_rules(&ai, Path::new(&world_path), false)
                .map_err(crate::to_message)?;
            let (summary, known_titles, labels) = world_context(&world_path, &rules.ids())?;
            let redo = Redo {
                mode,
                stage,
                summary,
                known_titles,
                labels,
                proposal,
                note,
                rules,
            };
            data.redo(&ai, &redo).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    })
    .await
}

/// Accepts a proposal (as the DM may have edited it): the engine's undoable write.
#[tauri::command]
pub fn accept_node_proposal(
    world_path: String,
    proposal: NodeProposal,
) -> Result<AcceptedProposal, String> {
    world_engine::accept_node_proposal(Path::new(&world_path), &proposal).map_err(crate::to_message)
}

/// The Nodes onboarding created that are still in the World, oldest first, with their current titles. An
/// accept the DM undid, or a Node deleted since, is left out.
fn created_nodes(world: &Path, node_ids: &[i64]) -> Result<Vec<CreatedNode>, EngineError> {
    let mut nodes: Vec<CreatedNode> = world_engine::list_nodes(world)?
        .into_iter()
        .filter(|n| node_ids.contains(&n.id))
        .map(|n| CreatedNode {
            id: n.id,
            title: n.title,
        })
        .collect();
    nodes.sort_by_key(|n| n.id);
    Ok(nodes)
}

/// The Nodes onboarding created that are still in the World, for the summary step (with or without AI).
#[tauri::command]
pub fn onboarding_created_nodes(
    world_path: String,
    node_ids: Vec<i64>,
) -> Result<Vec<CreatedNode>, String> {
    created_nodes(Path::new(&world_path), &node_ids).map_err(crate::to_message)
}

/// The model's draft summary of a finished onboarding, from the Nodes it created alone (never the chat).
/// Writes nothing: the DM edits or discards it.
#[tauri::command]
pub async fn onboarding_summary(
    state: State<'_, AiShell>,
    world_path: String,
    mode: String,
    stage: usize,
    node_ids: Vec<i64>,
) -> Result<String, String> {
    crate::diag::tracked("onboarding_summary", async move {
        let ai = state.ai();
        tauri::async_runtime::spawn_blocking(move || {
            let data = onboarding()?;
            let path = Path::new(&world_path);
            let ids: Vec<i64> = created_nodes(path, &node_ids)
                .map_err(crate::to_message)?
                .into_iter()
                .map(|n| n.id)
                .collect();
            let summary =
                world_engine::graph_summary(path, Some(&ids)).map_err(crate::to_message)?;
            data.summarize(
                &ai,
                &SummaryRequest {
                    mode,
                    stage,
                    summary,
                },
            )
            .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    })
    .await
}

/// Runs an onboarding-summary record call off the main thread (a delete also cleans every Checkpoint).
async fn record<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, EngineError> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
        .map_err(crate::to_message)
}

/// Saves the summary the DM approved or wrote (ADR 0023). Not undoable and does not move the revision.
#[tauri::command]
pub async fn save_onboarding_summary(
    world_path: String,
    summary: OnboardingSummary,
) -> Result<ConversationSummary, String> {
    crate::diag::tracked("save_onboarding_summary", async move {
        record(move || inference::save_onboarding_summary(Path::new(&world_path), &summary)).await
    })
    .await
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
