//! Embedding refresh, lore search (ticket 04, ADR 0012), the lore assistant built on them (ticket 05) and its
//! saved conversations (ticket 10, ADR 0023). The World Engine stores and searches the two
//! vectors per Node; the inference supervisor runs the embedding model. This crate joins them: a background
//! worker keeps the open World's vectors fresh, and `search` answers a query by meaning, or by keyword over
//! titles and hooks when the embedding model is unavailable.
//!
//! The worker embeds at background priority, so every foreground request (the DM waiting on a reply) goes
//! first. A Node is re-embedded once its text has been unchanged for the refresh delay (about 5 seconds), so
//! typing never queues a vector per keystroke. Vectors that are stale when a World opens (a World that has
//! none yet, or one made with another embedding model) are embedded at once, and reported as a backfill.
//! The embedding model id is the one every tier shares, so changing GPU or tier never re-embeds.

mod assistant;
mod history;
mod refresh;
mod search;

pub use assistant::{
    ask, citation_ids, lore_context, provisional_note, Answer, AnswerKind, AskError, ChatTurn,
    Citation, ContextEdge, ContextNode, ContextSecret, Conversation, LoreContext, ASSISTANT_KIND,
    CONTEXT_EDGES_PER_NODE, CONTEXT_NODES, MAX_TOKENS, MIN_SCORE, NOT_IN_WORLD, SYSTEM_PROMPT,
    TIMELINE_BUDGET_TOKENS,
};
pub use history::{
    delete_saved_conversation, list_saved_conversations, open_saved_conversation, save_chat,
    SavedConversation, TITLE_CHARS,
};
pub use refresh::{Progress, Refresher, REFRESH_DELAY};
pub use search::{
    retrieve, search, FallbackReason, LoreHit, LoreSearch, SearchMode, QUERY_PREFIX, SEARCH_LIMIT,
};

use world_engine::ModelTiers;

/// The embedding model every tier of every backend shares (the tier file is validated to have one), or None
/// for a tier file with no tiers.
pub fn shared_embedding_model(tiers: &ModelTiers) -> Option<String> {
    tiers
        .backends
        .iter()
        .flat_map(|b| b.tiers.iter())
        .next()
        .map(|t| t.embedding.clone())
}
