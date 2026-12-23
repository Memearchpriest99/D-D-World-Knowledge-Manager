//! The prompt of a question. The frame is the Lore Assistant's, without chat history.

use std::path::Path;

use inference::GenerateRequest;

use crate::world::{NodeIds, Question, WorldFolder};
use crate::BenchError;

/// The keys of the Nodes a Facts supplied prompt holds, in prompt order: every needed Node, plus distractors
/// (other Nodes of the World) up to `embeddings::CONTEXT_NODES` in all; none when that many or more are needed.
///
/// Repeatable: rank each Node by `diagnostics::hash_text("<question id>/<node key>")`. The distractors are the
/// lowest ranked, and the whole list is then sorted by the same rank, so a needed Node's place gives nothing away.
pub(crate) fn facts_supplied(world: &WorldFolder, question: &Question) -> Vec<String> {
    todo!()
}

/// A question ready to send, and the Nodes its prompt names.
pub(crate) struct Prompt {
    pub request: GenerateRequest,
    /// The ids a reply may cite: the context Nodes and the other ends of their Edges.
    pub citable: Vec<i64>,
}

/// The request for `question` with these context Nodes: kind BENCH_KIND, the Lore Assistant's system prompt,
/// then one user message `Lore entries:\n<context>\n\nQuestion: <question>`. The context is
/// `embeddings::lore_context`, with DM Secrets only when the question has `secrets`.
pub(crate) fn build(
    world_file: &Path,
    ids: &NodeIds,
    context: &[String],
    question: &Question,
) -> Result<Prompt, BenchError> {
    todo!()
}
