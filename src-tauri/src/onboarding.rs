//! The shell's side of onboarding (ADR 0014): reads the World for the harness, runs a turn on the AI
//! supervisor off the UI thread, and accepts a proposal through the engine. The rules live in
//! `inference::Onboarding` (prompts and stages from data/onboarding/modes.json) and the World Engine.

use std::path::Path;
use std::sync::OnceLock;

use inference::{parse_onboarding, Message, Onboarding, OnboardingMode, Redo, Turn, TurnReply};
use serde::Deserialize;
use tauri::State;
use world_engine::{AcceptedProposal, GraphSummary, NodeProposal};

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

/// What the harness needs from the World: the accepted-content summary, every title and the Labels.
fn world_context(world_path: &str) -> Result<(GraphSummary, Vec<String>, Vec<String>), String> {
    let path = Path::new(world_path);
    let summary = world_engine::graph_summary(path, None).map_err(crate::to_message)?;
    let titles = world_engine::list_nodes(path)
        .map_err(crate::to_message)?
        .into_iter()
        .map(|n| n.title)
        .collect();
    let labels = world_engine::list_labels(path)
        .map_err(crate::to_message)?
        .into_iter()
        .map(|l| l.name)
        .filter(|name| name != world_engine::SESSION_LOG_LABEL)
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
            let (summary, known_titles, labels) = world_context(&world_path)?;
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
            let (summary, known_titles, labels) = world_context(&world_path)?;
            let redo = Redo {
                mode,
                stage,
                summary,
                known_titles,
                labels,
                proposal,
                note,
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
