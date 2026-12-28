//! Saved onboarding summaries (ADR 0023, ADR 0037): the summaries a World already holds can be listed, opened
//! and deleted. Nothing here makes a new one; the saved row is the only record. The log gets ids, counts and
//! lengths only (ADR 0021).

use std::path::Path;

use diagnostics::{log, Level, Origin};
use serde::{Deserialize, Serialize};
use serde_json::json;
use world_engine::{
    delete_conversation, list_conversations, load_conversation, ConversationKind,
    ConversationSummary, EngineError,
};

/// A Node onboarding created, as the summary lists it (its title when the summary was saved).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedNode {
    pub id: i64,
    pub title: String,
}

/// The summary the DM approved, as it was saved: the mode, the text, and the Nodes onboarding created.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingSummary {
    pub mode: String,
    pub mode_name: String,
    pub text: String,
    pub nodes: Vec<CreatedNode>,
}

/// A saved onboarding summary, reopened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedOnboardingSummary {
    pub summary: ConversationSummary,
    pub record: OnboardingSummary,
}

fn summary_log(event: &str, fields: serde_json::Value) {
    log(Level::Info, Origin::Engine, event, fields);
}

/// The World's onboarding summaries, most recent first.
pub fn list_onboarding_summaries(world: &Path) -> Result<Vec<ConversationSummary>, EngineError> {
    list_conversations(world, ConversationKind::OnboardingSummary)
}

/// The id's summary, or ConversationNotFound when the id is not an onboarding summary.
fn summary_with_id(
    world: &Path,
    id: &str,
) -> Result<world_engine::StoredConversation, EngineError> {
    let stored = load_conversation(world, id)?;
    if stored.summary.kind != ConversationKind::OnboardingSummary {
        return Err(EngineError::ConversationNotFound(id.to_string()));
    }
    Ok(stored)
}

/// Reopens a saved onboarding summary. A body this build cannot read reports the World as damaged.
pub fn open_onboarding_summary(
    world: &Path,
    id: &str,
) -> Result<SavedOnboardingSummary, EngineError> {
    let stored = summary_with_id(world, id)?;
    let record: OnboardingSummary = serde_json::from_str(&stored.body)
        .map_err(|_| EngineError::CorruptWorld(world.to_path_buf()))?;
    summary_log(
        "onboarding_summary_opened",
        json!({ "id": id, "nodes": record.nodes.len(), "chars": record.text.chars().count() }),
    );
    Ok(SavedOnboardingSummary {
        summary: stored.summary,
        record,
    })
}

/// Deletes an onboarding summary from the World file and every Checkpoint of it. Not undoable.
pub fn delete_onboarding_summary(world: &Path, id: &str) -> Result<(), EngineError> {
    let result = summary_with_id(world, id).and_then(|_| delete_conversation(world, id));
    summary_log(
        "onboarding_summary_deleted",
        json!({ "id": id, "ok": result.is_ok(), "error": result.as_ref().err().map(EngineError::kind) }),
    );
    result
}
