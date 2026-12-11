//! Saved assistant conversations (ticket 10, ADR 0023): the World Engine stores each one as JSON in the World
//! file; this turns a Conversation into that record and back. The title is the first question, cut to
//! TITLE_CHARS. A conversation is marked as having read DM Secrets once any of its answers did, whatever its
//! toggle says now. The log gets counts, flags and lengths only.

use std::path::Path;

use diagnostics::{log, Level, Origin};
use serde::{Deserialize, Serialize};
use serde_json::json;
use world_engine::{
    delete_conversation, list_conversations, load_conversation, save_conversation,
    ConversationKind, ConversationRecord, ConversationSummary, EngineError,
};

use crate::assistant::Conversation;

/// The most characters of the first question kept as a conversation's title (an ellipsis follows a cut).
pub const TITLE_CHARS: usize = 60;
/// The title of a conversation with no question yet.
const UNTITLED: &str = "New conversation";

/// A saved conversation, reopened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedConversation {
    pub summary: ConversationSummary,
    pub conversation: Conversation,
}

/// The first question with its runs of whitespace collapsed, cut to TITLE_CHARS.
fn title_of(conversation: &Conversation) -> String {
    let Some(first) = conversation.turns.first() else {
        return UNTITLED.to_string();
    };
    let words = first
        .question
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if words.is_empty() {
        return UNTITLED.to_string();
    }
    if words.chars().count() <= TITLE_CHARS {
        return words;
    }
    let cut: String = words.chars().take(TITLE_CHARS).collect();
    format!("{cut}…")
}

/// Saves the conversation: a new one when `id` is None, else the saved one with that id. Not undoable and
/// does not move the World revision.
pub fn save_chat(
    world: &Path,
    id: Option<&str>,
    conversation: &Conversation,
) -> Result<ConversationSummary, EngineError> {
    let body = serde_json::to_string(conversation)
        .map_err(|e| EngineError::Io(std::io::Error::other(e.to_string())))?;
    let record = ConversationRecord {
        kind: ConversationKind::Assistant,
        title: title_of(conversation),
        turns: u32::try_from(conversation.turns.len()).unwrap_or(u32::MAX),
        read_secrets: conversation.turns.iter().any(|t| t.answer.include_secrets),
        body,
    };
    let saved = save_conversation(world, id, &record)?;
    log(
        Level::Info,
        Origin::Engine,
        "conversation_saved",
        json!({
            "new": id.is_none(),
            "turns": saved.turns,
            "read_secrets": saved.read_secrets,
            "include_secrets": conversation.include_secrets,
            "title_chars": saved.title.chars().count(),
            "body_chars": record.body.chars().count(),
        }),
    );
    Ok(saved)
}

/// The saved conversations, most recently updated first.
pub fn list_saved_conversations(world: &Path) -> Result<Vec<ConversationSummary>, EngineError> {
    list_conversations(world, ConversationKind::Assistant)
}

/// Reopens a saved conversation. A body this build cannot read reports the World as damaged.
pub fn open_saved_conversation(world: &Path, id: &str) -> Result<SavedConversation, EngineError> {
    let stored = load_conversation(world, id)?;
    if stored.summary.kind != ConversationKind::Assistant {
        return Err(EngineError::ConversationNotFound(id.to_string()));
    }
    let conversation: Conversation = serde_json::from_str(&stored.body)
        .map_err(|_| EngineError::CorruptWorld(world.to_path_buf()))?;
    log(
        Level::Info,
        Origin::Engine,
        "conversation_opened",
        json!({
            "turns": conversation.turns.len(),
            "read_secrets": stored.summary.read_secrets,
        }),
    );
    Ok(SavedConversation {
        summary: stored.summary,
        conversation,
    })
}

/// Deletes a saved conversation from the World file and every Checkpoint of it.
pub fn delete_saved_conversation(world: &Path, id: &str) -> Result<(), EngineError> {
    let result = delete_conversation(world, id);
    log(
        Level::Info,
        Origin::Engine,
        "conversation_deleted",
        json!({ "ok": result.is_ok(), "error": result.as_ref().err().map(EngineError::kind) }),
    );
    result
}
