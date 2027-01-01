//! The lore assistant (ticket 05, ADR 0006, 0009, 0012): answers the DM's questions about their World from
//! the top retrieved Nodes and each one's 1-hop Edges, cites the Nodes it used, and says "I don't have that
//! in your world" when retrieval is weak instead of guessing. Without AI it gives keyword results.
//!
//! A conversation is a small serialisable value the caller keeps and saves after each answer (history.rs). Every
//! answer reads every secret (ADR 0034, amendment of 2026-12-30). Nothing here writes the World.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use diagnostics::{log, Level, Origin};
use inference::{with_pinned_rules, Ai, AiError, Cancel, GenerateRequest, Message};
use serde::{Deserialize, Serialize};
use serde_json::json;
use world_engine::{
    edge_known_by_of_node, edges_of_node, get_node, knowers_named, known_by_words, visible_text,
    Certainty, EngineError, KnownBy, PinnedContext, TimeState, NEEDS_DETAIL_LABEL,
};

use crate::search::{retrieve, FallbackReason, LoreHit, SearchMode};

/// The request kind of an answer: logged, and the fake backend keys canned replies by it.
pub const ASSISTANT_KIND: &str = "assistant.answer";
/// The most Nodes retrieved as context for one question.
pub const CONTEXT_NODES: usize = 6;
/// The most Edges listed per context Node, oldest first, so one hub cannot flood the context.
pub const CONTEXT_EDGES_PER_NODE: usize = 12;
/// The lowest cosine similarity at which a Node counts as relevant. Below it for every Node, retrieval is
/// weak and the answer is NOT_IN_WORLD without asking the model. Measured with Qwen3-Embedding-0.6B on
/// Khazan (the local `khazan_assistant` test): the questions it answers scored 0.59 and 0.61, questions
/// about lore it does not have at most 0.45. Below that the small models answered anyway, inventing lore.
pub const MIN_SCORE: f32 = 0.5;
/// The answer when the World does not hold what was asked.
pub const NOT_IN_WORLD: &str = "I don't have that in your world.";
/// Earlier turns sent with each question, most recent last.
const HISTORY_TURNS: usize = 3;
/// The most tokens a Lore Assistant reply may take.
pub const MAX_TOKENS: u32 = 512;
/// The estimated tokens the timeline summary may take in the system message (ADR 0031, ticket 13): the present
/// date and as many Eras as fit. Small beside the pinned rules' budget.
pub const TIMELINE_BUDGET_TOKENS: usize = 192;

/// The Lore Assistant's system prompt. The benchmark sends the same one (`world-bench` `prompt`).
pub const SYSTEM_PROMPT: &str = "You answer a Dungeon Master's questions about their own campaign world. \
Use only the World Rules and the lore entries given with the question; never add names, places or facts that \
are not in them. \
Each entry starts with its number in square brackets. Cite every entry you use with that number in square \
brackets, for example [12]. Lines under Edges are relationships; (past) means it is no longer true and \
(rumor) means it is unconfirmed. \
Notes say who in the World knows an entry, a World Rule, a DM Secrets line or an Edge: (known only to ...), (secret, hidden by ...) or (known to nobody in the World). Without such a note, everyone knows it. If a Node is only named, who knows it is not given. Say who knows something, or that it is secret, only when the question asks. \
If the entries do not answer the question, reply exactly: \
I don't have that in your world. Otherwise answer in one to three plain sentences.";

/// What kind of answer this is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnswerKind {
    /// Generated from the retrieved context.
    #[default]
    Answer,
    /// Retrieval was weak, or the model found nothing in the context: NOT_IN_WORLD.
    NotInWorld,
    /// AI is off or the World is not indexed: keyword results, no generated text.
    Keyword,
}

/// A Node the answer was drawn from or cites.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Citation {
    pub id: i64,
    pub title: String,
}

/// One answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub kind: AnswerKind,
    /// The generated text (cancelled: what streamed before Cancel), NOT_IN_WORLD, or empty for keyword results.
    pub text: String,
    /// The Nodes the text cites, in order of first citation; only Nodes the context named (a retrieved Node
    /// or the other end of one of its Edges).
    pub citations: Vec<Citation>,
    /// The Nodes given to the model as context, best match first.
    pub sources: Vec<Citation>,
    /// Keyword results, for a Keyword answer.
    pub hits: Vec<LoreHit>,
    /// Why the answer is keyword results.
    pub fallback: Option<FallbackReason>,
    /// The retrieved Nodes this answer rests on that carry the Needs detail Label (ADR 0030), so the DM can see
    /// that a guess may be behind it. The harness sets it, not the model.
    pub provisional: Vec<Citation>,
    pub cancelled: bool,
}

/// A question and its answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurn {
    pub question: String,
    pub answer: Answer,
}

/// One conversation with the assistant: the question and answer turns so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub turns: Vec<ChatTurn>,
}

/// One Edge of a context Node, read from that Node's side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextEdge {
    pub edge_id: i64,
    pub predicate: String,
    /// True when the context Node is the Edge's source.
    pub outgoing: bool,
    pub other_id: i64,
    pub other_title: String,
    pub past: bool,
    pub rumor: bool,
    /// Who knows the Edge, with its level (ADR 0034).
    pub known_by: Option<KnownBy>,
}

/// One of a context Node's DM Secrets, with who knows it (ADR 0034).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSecret {
    pub text: String,
    pub known_by: Option<KnownBy>,
}

/// One retrieved Node as the model reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextNode {
    pub id: i64,
    pub title: String,
    pub labels: Vec<String>,
    pub hook: String,
    pub traits: Vec<String>,
    /// Who knows the Node, with its level (ADR 0034).
    pub known_by: Option<KnownBy>,
    /// The DM Secrets, one entry per secret in the DM's order, each with who knows it.
    pub secrets: Vec<ContextSecret>,
    pub edges: Vec<ContextEdge>,
}

/// The compact context for one question.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoreContext {
    pub nodes: Vec<ContextNode>,
}

impl LoreContext {
    /// The retrieved Nodes that carry the Needs detail Label (ADR 0030), in context order.
    pub fn provisional(&self) -> Vec<Citation> {
        self.nodes
            .iter()
            .filter(|n| {
                n.labels
                    .iter()
                    .any(|l| l.eq_ignore_ascii_case(NEEDS_DETAIL_LABEL))
            })
            .map(|n| Citation {
                id: n.id,
                title: n.title.clone(),
            })
            .collect()
    }

    /// Every Node the context names: the retrieved Nodes, then the Nodes at the other end of their Edges, then the
    /// knowers that are named (`knowers_named`) of each Node, its secrets and its Edges, in that order.
    pub fn citable(&self) -> Vec<Citation> {
        let mut citable: Vec<Citation> = self
            .nodes
            .iter()
            .map(|n| Citation {
                id: n.id,
                title: n.title.clone(),
            })
            .collect();
        for edge in self.nodes.iter().flat_map(|n| &n.edges) {
            if !citable.iter().any(|c| c.id == edge.other_id) {
                citable.push(Citation {
                    id: edge.other_id,
                    title: edge.other_title.clone(),
                });
            }
        }
        let knowers = self.nodes.iter().flat_map(|n| {
            n.known_by
                .iter()
                .chain(n.secrets.iter().filter_map(|s| s.known_by.as_ref()))
                .chain(n.edges.iter().filter_map(|e| e.known_by.as_ref()))
                .flat_map(|k| knowers_named(k).iter())
        });
        for knower in knowers {
            if !citable.iter().any(|c| c.id == knower.id) {
                citable.push(Citation {
                    id: knower.id,
                    title: knower.title.clone(),
                });
            }
        }
        citable
    }

    /// The context as the model reads it: per Node its number, title, Labels and who knows it in words, then its hook,
    /// traits, its secrets (each with who knows it in words) and its Edges (each with its notes, then who knows it).
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for node in &self.nodes {
            text.push_str(&format!("[{}] {}", node.id, node.title));
            if !node.labels.is_empty() {
                text.push_str(&format!(" ({})", node.labels.join(", ")));
            }
            text.push_str(&words(node.known_by.as_ref()));
            text.push('\n');
            if !node.hook.is_empty() {
                text.push_str(&format!("Hook: {}\n", node.hook));
            }
            if !node.traits.is_empty() {
                text.push_str(&format!("Traits: {}\n", node.traits.join("; ")));
            }
            for secret in &node.secrets {
                let secret_words = words(secret.known_by.as_ref());
                text.push_str(&format!("DM Secrets{secret_words}: {}\n", secret.text));
            }
            if !node.edges.is_empty() {
                text.push_str("Edges:\n");
                for edge in &node.edges {
                    let other = format!("{} [{}]", edge.other_title, edge.other_id);
                    let (from, to) = if edge.outgoing {
                        (node.title.clone(), other)
                    } else {
                        (other, node.title.clone())
                    };
                    let mut notes = Vec::new();
                    if edge.past {
                        notes.push("past");
                    }
                    if edge.rumor {
                        notes.push("rumor");
                    }
                    let notes = if notes.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", notes.join(", "))
                    };
                    let edge_words = words(edge.known_by.as_ref());
                    text.push_str(&format!(
                        "- {from} {} {to}{notes}{edge_words}\n",
                        edge.predicate
                    ));
                }
            }
            text.push('\n');
        }
        text.trim_end().to_string()
    }
}

/// The words of who knows a fact, or nothing when there is no Known by (`known_by_words`).
fn words(known_by: Option<&KnownBy>) -> String {
    known_by.map(known_by_words).unwrap_or_default()
}

/// The context for these Nodes, in the order given: title, Labels, who knows it, hook, traits, the DM Secrets, and up
/// to CONTEXT_EDGES_PER_NODE of each Node's 1-hop Edges, each with who knows it. Mentions read as the title they show.
/// The Known by of the Edges is read once per Node and paired by Edge id; it is the DM's read, never a View's.
pub fn lore_context(world: &Path, ids: &[i64]) -> Result<LoreContext, EngineError> {
    let mut nodes = Vec::new();
    for &id in ids {
        let node = get_node(world, id)?;
        let edge_known_by: HashMap<i64, KnownBy> = edge_known_by_of_node(world, id)?
            .into_iter()
            .map(|k| (k.edge_id, k.known_by))
            .collect();
        let edges = edges_of_node(world, id)?
            .into_iter()
            .take(CONTEXT_EDGES_PER_NODE)
            .map(|e| ContextEdge {
                edge_id: e.edge.id,
                outgoing: e.edge.source == id,
                predicate: e.edge.predicate,
                other_id: e.other_id,
                other_title: e.other_title,
                past: e.edge.time_state == TimeState::Past,
                rumor: e.edge.certainty == Certainty::Rumor,
                known_by: edge_known_by.get(&e.edge.id).cloned(),
            })
            .collect();
        let secrets: Vec<ContextSecret> = node
            .secrets
            .iter()
            .map(|s| ContextSecret {
                text: visible_text(&s.text),
                known_by: s.known_by.clone(),
            })
            .filter(|s| !s.text.trim().is_empty())
            .collect();
        nodes.push(ContextNode {
            id: node.id,
            labels: node.labels.into_iter().map(|l| l.name).collect(),
            hook: visible_text(&node.hook),
            traits: node.traits.iter().map(|t| visible_text(t)).collect(),
            known_by: node.known_by,
            secrets,
            edges,
            title: node.title,
        });
    }
    Ok(LoreContext { nodes })
}

/// Why no answer came back.
#[derive(Debug)]
pub enum AskError {
    /// The World could not be read.
    Engine(EngineError),
    /// The model failed while answering (for example the inference engine stopped).
    Ai(AiError),
}

impl std::fmt::Display for AskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AskError::Engine(e) => write!(f, "{e}"),
            AskError::Ai(e) => write!(f, "{e}"),
        }
    }
}

impl From<EngineError> for AskError {
    fn from(e: EngineError) -> Self {
        AskError::Engine(e)
    }
}

/// Answers `question` in `conversation`. Retrieves the top CONTEXT_NODES Nodes by their vectors, keeping those
/// scoring at least `min_score`. None left
/// is weak retrieval: NOT_IN_WORLD, and the model is not asked. Otherwise the model answers from those Nodes
/// and their 1-hop Edges, streaming each piece to `on_token`; `cancel` stops it. Without AI, or before the
/// World is indexed, the answer is keyword results over titles and hooks. The log gets ids, lengths and
/// timings only.
#[allow(clippy::too_many_arguments)]
pub fn ask(
    ai: &Ai,
    model: &str,
    world: &Path,
    conversation: &Conversation,
    question: &str,
    min_score: f32,
    on_token: &mut dyn FnMut(&str),
    cancel: &Cancel,
) -> Result<Answer, AskError> {
    let started = Instant::now();
    let found = retrieve(ai, model, world, question, CONTEXT_NODES)?;
    let top_score = found.hits.first().and_then(|h| h.score);
    let answer = if found.mode == SearchMode::Keyword {
        Answer {
            kind: AnswerKind::Keyword,
            hits: found.hits,
            fallback: found.fallback,
            ..Answer::default()
        }
    } else {
        let relevant = found.relevant(min_score);
        if relevant.is_empty() {
            not_in_world()
        } else {
            // The World Rules are pinned at the start of the prompt (ADR 0027). A rule that retrieval also found
            // is not sent again in the lore entries, nor listed as a retrieved source.
            let pinned = inference::pinned_rules(ai, world)?;
            let pinned_ids = pinned.ids();
            let ids: Vec<i64> = relevant
                .iter()
                .map(|h| h.id)
                .filter(|id| !pinned_ids.contains(id))
                .collect();
            let context = lore_context(world, &ids)?;
            let timeline = world_engine::timeline_summary(world, TIMELINE_BUDGET_TOKENS)?;
            let request = GenerateRequest::chat(
                ASSISTANT_KIND,
                messages(
                    conversation,
                    &pinned_and_timeline(&pinned.text, &timeline.text),
                    &context,
                    question,
                ),
                MAX_TOKENS,
            );
            let reply = ai
                .generate(&request, on_token, cancel)
                .map_err(AskError::Ai)?;
            let sources: Vec<Citation> = relevant
                .iter()
                .filter(|h| !pinned_ids.contains(&h.id))
                .map(|h| Citation {
                    id: h.id,
                    title: h.title.clone(),
                })
                .collect();
            if refuses(&reply.text) && !reply.cancelled {
                not_in_world()
            } else {
                Answer {
                    kind: AnswerKind::Answer,
                    citations: citations(&reply.text, &citable(&context, &pinned)),
                    provisional: context.provisional(),
                    text: reply.text,
                    sources,
                    cancelled: reply.cancelled,
                    ..Answer::default()
                }
            }
        }
    };
    log(
        Level::Info,
        Origin::Engine,
        "assistant_answer",
        json!({
            "kind": answer.kind,
            "fallback": answer.fallback,
            "question_chars": question.chars().count(),
            "history_turns": conversation.turns.len(),
            "top_score": top_score,
            "sources": answer.sources.iter().map(|c| c.id).collect::<Vec<_>>(),
            "cited": answer.citations.iter().map(|c| c.id).collect::<Vec<_>>(),
            "hits": answer.hits.len(),
            "answer_chars": answer.text.chars().count(),
            "cancelled": answer.cancelled,
            "ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        }),
    );
    Ok(answer)
}

fn not_in_world() -> Answer {
    Answer {
        kind: AnswerKind::NotInWorld,
        text: NOT_IN_WORLD.to_string(),
        ..Answer::default()
    }
}

/// Every Node the answer may cite: the context's, then the pinned rules', then the knowers the pinned rules name.
fn citable(context: &LoreContext, pinned: &PinnedContext) -> Vec<Citation> {
    let mut citable = context.citable();
    for rule in &pinned.included {
        if !citable.iter().any(|c| c.id == rule.id) {
            citable.push(Citation {
                id: rule.id,
                title: rule.title.clone(),
            });
        }
    }
    for knower in &pinned.knowers {
        if !citable.iter().any(|c| c.id == knower.id) {
            citable.push(Citation {
                id: knower.id,
                title: knower.title.clone(),
            });
        }
    }
    citable
}

/// The pinned World Rules, then the timeline summary, as one block at the start of the system message (ADR 0027,
/// ADR 0031). Either may be empty; the block is empty when both are.
fn pinned_and_timeline(pinned: &str, timeline: &str) -> String {
    match (pinned.is_empty(), timeline.is_empty()) {
        (_, true) => pinned.to_string(),
        (true, false) => timeline.to_string(),
        (false, false) => format!("{pinned}\n\n{timeline}"),
    }
}

/// The system prompt, with the pinned World Rules in front, then the last few turns, then the context and the
/// question.
fn messages(
    conversation: &Conversation,
    rules: &str,
    context: &LoreContext,
    question: &str,
) -> Vec<Message> {
    let earlier: Vec<&ChatTurn> = conversation
        .turns
        .iter()
        .filter(|t| t.answer.kind != AnswerKind::Keyword && !t.answer.cancelled)
        .collect();
    let mut messages = vec![Message::system(with_pinned_rules(rules, SYSTEM_PROMPT))];
    for turn in &earlier[earlier.len().saturating_sub(HISTORY_TURNS)..] {
        messages.push(Message::user(turn.question.clone()));
        messages.push(Message {
            role: "assistant".into(),
            content: turn.answer.text.clone(),
        });
    }
    messages.push(Message::user(format!(
        "Lore entries:\n{}\n\n{}Question: {question}",
        context.to_text(),
        provisional_note(context)
    )));
    messages
}

/// The harness's note to the model about retrieved Nodes marked Needs detail (ADR 0030): a guess, not settled
/// lore. Empty when none is retrieved, so the prompt is unchanged.
pub fn provisional_note(context: &LoreContext) -> String {
    let provisional = context.provisional();
    if provisional.is_empty() {
        return String::new();
    }
    let entries: Vec<String> = provisional
        .iter()
        .map(|c| format!("[{}] {}", c.id, c.title))
        .collect();
    format!(
        "Provisional entries: {}. The DM has not settled these (marked {NEEDS_DETAIL_LABEL}). Say when an answer rests on one.\n\n",
        entries.join("; ")
    )
}

/// True when the reply is the refusal: it starts with NOT_IN_WORLD (ignoring case, curly apostrophes and the
/// full stop).
fn refuses(text: &str) -> bool {
    let normalise = |s: &str| s.trim().replace('\u{2019}', "'").to_lowercase();
    normalise(text).starts_with(normalise(NOT_IN_WORLD).trim_end_matches('.'))
}

/// The citable Nodes the text cites as [id] (or [id, id]), in order of first citation.
fn citations(text: &str, sources: &[Citation]) -> Vec<Citation> {
    citation_ids(text)
        .into_iter()
        .filter_map(|id| sources.iter().find(|s| s.id == id).cloned())
        .collect()
}

/// The ids the text cites as [id], [#id] or [id, id], in order of first citation, each once. Any number is read as an
/// id; the caller keeps those that are citable.
pub fn citation_ids(text: &str) -> Vec<i64> {
    let mut cited: Vec<i64> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else { break };
        for part in after[..close].split(',') {
            let part = part.trim().trim_start_matches('#');
            if let Ok(id) = part.parse::<i64>() {
                if !cited.contains(&id) {
                    cited.push(id);
                }
            }
        }
        rest = &after[close + 1..];
    }
    cited
}
