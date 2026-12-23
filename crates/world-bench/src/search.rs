//! What the Lore Assistant's retrieval finds for a question, for Search only and Full. The retrieval itself is
//! `embeddings::retrieve`, so the benchmark measures what the app does.

use std::path::Path;

use embeddings::{retrieve, SearchMode, CONTEXT_NODES, MIN_SCORE};
use inference::{Ai, AiError, Priority};
use world_engine::{stale_embeddings, store_embedding};

use crate::world::{Question, SizeClass, WorldFolder};
use crate::BenchError;

/// Embeds every Node of the generated World with `model`, so that it can be searched by meaning. The app's
/// background worker does this over time; a run does it once, before the first question.
///
/// For each `world_engine::stale_embeddings` job: `Ai::embed` at `Priority::Background`, then
/// `world_engine::store_embedding`. A failed embedding stops the run (BenchError::Ai).
pub(crate) fn index(ai: &Ai, model: &str, world_file: &Path) -> Result<(), BenchError> {
    for job in stale_embeddings(world_file, model)? {
        let vector = ai
            .embed(&job.text, Priority::Background)
            .map_err(BenchError::Ai)?;
        store_embedding(
            world_file,
            job.node_id,
            job.index,
            model,
            &job.content_hash,
            &vector,
        )?;
    }
    Ok(())
}

/// The ids of the Nodes relevant to the question, best match first; empty is a weak match. Pinned World Rules are
/// still among them, and count towards the limit, as in the Lore Assistant.
///
/// `embeddings::retrieve` over the index of the question's secrets setting, then `LoreSearch::relevant` with
/// `embeddings::MIN_SCORE`. The most hits asked for is `embeddings::CONTEXT_NODES` when the World's `size_class` is
/// `SizeClass::Nodes300`, else the World's number of Nodes (so no limit). `Facts::control` changes nothing here: the
/// control has 1,500 Nodes.
///
/// A result in `SearchMode::Keyword` means the embedding model failed. That is not what is measured, so it fails
/// with BenchError::Ai(AiError::Unavailable(None)), and the question is recorded as failed.
pub(crate) fn relevant(
    ai: &Ai,
    model: &str,
    world: &WorldFolder,
    world_file: &Path,
    question: &Question,
) -> Result<Vec<i64>, BenchError> {
    let limit = match world.facts.size_class {
        Some(SizeClass::Nodes300) => CONTEXT_NODES,
        _ => world.facts.nodes.len(),
    };
    let found = retrieve(
        ai,
        model,
        world_file,
        &question.text,
        question.secrets,
        limit,
    )?;
    if found.mode == SearchMode::Keyword {
        return Err(BenchError::Ai(AiError::Unavailable(None)));
    }
    Ok(found.relevant(MIN_SCORE).iter().map(|hit| hit.id).collect())
}
