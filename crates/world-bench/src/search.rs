//! What the Lore Assistant's retrieval finds for a question, for Search only and Full. The retrieval itself is
//! `embeddings::retrieve`, so the benchmark measures what the app does.

use std::path::Path;

use inference::Ai;

use crate::world::{Question, WorldFolder};
use crate::BenchError;

/// Embeds every Node of the generated World with `model`, so that it can be searched by meaning. The app's
/// background worker does this over time; a run does it once, before the first question.
///
/// For each `world_engine::stale_embeddings` job: `Ai::embed` at `Priority::Background`, then
/// `world_engine::store_embedding`. A failed embedding stops the run (BenchError::Ai).
pub(crate) fn index(ai: &Ai, model: &str, world_file: &Path) -> Result<(), BenchError> {
    todo!()
}

/// The ids of the Nodes relevant to the question, best match first; empty is a weak match. Pinned World Rules are
/// still among them, and count towards the limit, as in the Lore Assistant.
///
/// `embeddings::retrieve` over the index of the question's secrets setting, then `LoreSearch::relevant` with
/// `embeddings::MIN_SCORE`. The most hits asked for is `embeddings::CONTEXT_NODES` when the World's `size_class` is
/// `SizeClass::Nodes300`, else the World's number of Nodes (so no limit). `Facts::control` changes nothing here: the
/// control has 1,500 Nodes.
///
/// A result in `SearchMode::Keyword` means the embedding model failed. That is not what is measured, so it stops the
/// run with BenchError::Ai(AiError::Unavailable(None)).
pub(crate) fn relevant(
    ai: &Ai,
    model: &str,
    world: &WorldFolder,
    world_file: &Path,
    question: &Question,
) -> Result<Vec<i64>, BenchError> {
    todo!()
}
