//! Onboarding summaries (ADR 0023, onboarding section). When an onboarding conversation ends, the model
//! writes a short summary of what it established, from the Nodes accepted during onboarding alone: the
//! harness sends the compact summary of those Nodes (titles, Labels, hooks and the Edges between them, never
//! DM Secrets) and the stages covered, never the chat. The DM edits or discards it; only the version the DM
//! approves is saved, in the World file, as a conversation of kind `OnboardingSummary`, in place of the
//! transcript, which is never stored. The log gets ids, counts and lengths only (ADR 0021).

use std::path::Path;

use diagnostics::{log, Level, Origin};
use serde::{Deserialize, Serialize};
use serde_json::json;
use world_engine::{
    delete_conversation, list_conversations, load_conversation, save_conversation,
    ConversationKind, ConversationRecord, ConversationSummary, EngineError, GraphSummary,
};

use crate::ai::{AiError, ProposeError};
use crate::backend::{Cancel, GenerateRequest, Message};
use crate::onboarding::{Onboarding, OnboardingError};
use crate::Ai;

/// The request kind of a summary generation (the fake backend keys canned replies by it).
pub const SUMMARY_KIND: &str = "onboarding.summary";
const SUMMARY_MAX_TOKENS: u32 = 400;

/// What the model is given to summarise.
#[derive(Clone, Debug, Default)]
pub struct SummaryRequest {
    pub mode: String,
    /// The index of the last stage the DM reached; every stage up to it is named as covered.
    pub stage: usize,
    /// The Nodes accepted during onboarding, as `world_engine::graph_summary` gives them for that subset.
    pub summary: GraphSummary,
}

/// A Node onboarding created, as the summary lists it (its title when the summary was saved).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedNode {
    pub id: i64,
    pub title: String,
}

/// The summary the DM approved, as it is saved: the mode, the text, and the Nodes onboarding created.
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

impl Onboarding {
    /// Asks the model for a short summary of what onboarding established. Writes nothing: the DM edits or
    /// discards the text, and only an approved summary is saved (ADR 0009).
    pub fn summarize(&self, ai: &Ai, request: &SummaryRequest) -> Result<String, OnboardingError> {
        let mode = self
            .mode(&request.mode)
            .ok_or_else(|| OnboardingError::UnknownMode(request.mode.clone()))?;
        let covered: Vec<&str> = mode
            .stages
            .iter()
            .take(request.stage + 1)
            .map(|s| s.name.as_str())
            .collect();
        let generate = GenerateRequest::chat(
            SUMMARY_KIND,
            vec![
                Message::system(format!(
                    "{}\n\nOnboarding mode: {}. Stages covered: {}.",
                    self.summary_prompt.trim(),
                    mode.name,
                    covered.join(", ")
                )),
                Message::user(format!(
                    "Accepted during onboarding:\n{}",
                    request.summary.to_text()
                )),
            ],
            SUMMARY_MAX_TOKENS,
        );
        let reply = ai
            .generate(&generate, &mut |_| {}, &Cancel::new())
            .map_err(|e| match e {
                AiError::Unavailable(reason) => {
                    OnboardingError::Propose(ProposeError::Unavailable(reason))
                }
                AiError::Backend(_) => OnboardingError::SummaryFailed,
            })?;
        let text = reply.text.trim().to_string();
        summary_log(
            "onboarding_summary_generated",
            json!({
                "mode": mode.id,
                "stage": request.stage,
                "nodes": request.summary.nodes.len(),
                "chars": text.chars().count(),
            }),
        );
        if text.is_empty() {
            return Err(OnboardingError::NoSummary);
        }
        Ok(text)
    }
}

/// Saves the summary the DM approved (ADR 0023). Not undoable and does not move the World revision.
pub fn save_onboarding_summary(
    world: &Path,
    summary: &OnboardingSummary,
) -> Result<ConversationSummary, EngineError> {
    let body = serde_json::to_string(summary)
        .map_err(|e| EngineError::Io(std::io::Error::other(e.to_string())))?;
    let record = ConversationRecord {
        kind: ConversationKind::OnboardingSummary,
        title: match summary.mode_name.trim() {
            "" => "Onboarding".to_string(),
            name => format!("{name} onboarding"),
        },
        turns: 0,
        read_secrets: false,
        body,
    };
    let saved = save_conversation(world, None, &record)?;
    summary_log(
        "onboarding_summary_saved",
        json!({
            "id": saved.id,
            "mode": summary.mode,
            "nodes": summary.nodes.len(),
            "chars": summary.text.chars().count(),
        }),
    );
    Ok(saved)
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
