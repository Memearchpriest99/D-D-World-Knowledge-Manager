//! Model-assisted Session Log Proposals (ticket 09, ADR 0009): runs the engine's request through `Ai::propose`
//! (constrained decoding with the engine's schema, the engine's check, one retry). The engine owns the prompt,
//! schema, check and mapping; this only runs the call. Nothing is written.

use std::path::Path;

use world_engine::{session_ai_request, AiSessionReply, AiSessionSuggestions, SESSION_AI_SYSTEM};

use crate::ai::{Ai, ProposeError};
use crate::backend::{GenerateRequest, Message};
use crate::pinned::{pinned_rules_without_secret_texts, with_pinned_rules};

/// The request kind of the call: logged, and the fake backend keys canned replies by it.
pub const SESSION_PROPOSAL_KIND: &str = "proposal.session";
/// Enough for a handful of Predicates and flips.
const MAX_TOKENS: u32 = 512;

/// Why no suggestions came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionSuggestError {
    /// The World could not be read (for example the Node is gone); the engine's message.
    Engine(String),
    Propose(ProposeError),
}

impl std::fmt::Display for SessionSuggestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionSuggestError::Engine(message) => write!(f, "{message}"),
            SessionSuggestError::Propose(e) => write!(f, "{e}"),
        }
    }
}

/// The model's Predicates and flips for a Session Log's candidates. A log with no candidates gets none
/// without a model call.
pub fn suggest_session_proposals(
    ai: &Ai,
    path: &Path,
    session_node_id: i64,
) -> Result<AiSessionSuggestions, SessionSuggestError> {
    let request = session_ai_request(path, session_node_id)
        .map_err(|e| SessionSuggestError::Engine(e.to_string()))?;
    let Some(request) = request else {
        return Ok(AiSessionSuggestions::none(session_node_id));
    };
    let rules = pinned_rules_without_secret_texts(ai, path)
        .map_err(|e| SessionSuggestError::Engine(e.to_string()))?;
    let call = GenerateRequest {
        kind: SESSION_PROPOSAL_KIND.to_string(),
        messages: vec![
            Message::system(with_pinned_rules(&rules.text, SESSION_AI_SYSTEM)),
            Message::user(request.prompt.clone()),
        ],
        max_tokens: MAX_TOKENS,
        json_schema: Some(request.schema.clone()),
        temperature: None,
    };
    let reply: AiSessionReply = ai
        .propose(&call, |reply| request.check(reply))
        .map_err(SessionSuggestError::Propose)?;
    request
        .suggestions(path, &reply)
        .map_err(|e| SessionSuggestError::Engine(e.to_string()))
}
