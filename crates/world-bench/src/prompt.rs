//! The prompt of a question. The frame is the Lore Assistant's, without chat history.

use std::path::Path;

use diagnostics::hash_text;
use embeddings::{lore_context, CONTEXT_NODES};
use inference::{GenerateRequest, Message};

use crate::world::{NodeIds, Question, WorldFolder};
use crate::{BenchError, BENCH_KIND};

/// The Lore Assistant's system prompt (embeddings::assistant), copied verbatim: that constant is private.
const SYSTEM_PROMPT: &str = "You answer a Dungeon Master's questions about their own campaign world. \
Use only the World Rules and the lore entries given with the question; never add names, places or facts that \
are not in them. \
Each entry starts with its number in square brackets. Cite every entry you use with that number in square \
brackets, for example [12]. Lines under Edges are relationships; (past) means it is no longer true and \
(rumor) means it is unconfirmed. If the entries do not answer the question, reply exactly: \
I don't have that in your world. Otherwise answer in one to three plain sentences.";
/// The most tokens a reply may take, as the Lore Assistant's.
const MAX_TOKENS: u32 = 512;

/// The keys of the Nodes a Facts supplied prompt holds, in prompt order: every needed Node, plus distractors
/// (other Nodes of the World) up to `embeddings::CONTEXT_NODES` in all; none when that many or more are needed.
///
/// Repeatable: rank each Node by `diagnostics::hash_text("<question id>/<node key>")`. The distractors are the
/// lowest ranked, and the whole list is then sorted by the same rank, so a needed Node's place gives nothing away.
pub(crate) fn facts_supplied(world: &WorldFolder, question: &Question) -> Vec<String> {
    let rank = |key: &str| hash_text(&format!("{}/{key}", question.id));
    let mut needed: Vec<&str> = Vec::new();
    for key in question.needed() {
        if !needed.contains(&key.as_str()) {
            needed.push(key.as_str());
        }
    }
    let mut others: Vec<&str> = world
        .facts
        .nodes
        .iter()
        .map(|n| n.key.as_str())
        .filter(|k| !needed.contains(k))
        .collect();
    others.sort_by_key(|k| rank(k));
    let room = CONTEXT_NODES.saturating_sub(needed.len());
    let mut context = needed;
    context.extend(others.into_iter().take(room));
    context.sort_by_key(|k| rank(k));
    context.into_iter().map(str::to_string).collect()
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
    let context_ids = context
        .iter()
        .map(|key| {
            ids.id(key)
                .ok_or_else(|| BenchError::World(format!("no Node has the key {key}")))
        })
        .collect::<Result<Vec<i64>, BenchError>>()?;
    let lore = lore_context(world_file, &context_ids, question.secrets)?;
    let citable: Vec<i64> = lore.citable().iter().map(|c| c.id).collect();
    let user = format!(
        "Lore entries:\n{}\n\nQuestion: {}",
        lore.to_text(),
        question.text
    );
    let messages = vec![Message::system(SYSTEM_PROMPT), Message::user(user)];
    Ok(Prompt {
        request: GenerateRequest::chat(BENCH_KIND, messages, MAX_TOKENS),
        citable,
    })
}
