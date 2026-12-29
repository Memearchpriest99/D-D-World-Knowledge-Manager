//! The lore assistant (ticket 05, ADR 0006, 0009, 0012): answers the DM's questions about their World from
//! the top retrieved Nodes and each one's 1-hop Edges, cites the Nodes it used, and says "I don't have that
//! in your world" when retrieval is weak instead of guessing. Without AI it gives keyword results.
//!
//! A conversation is a small serialisable value the caller keeps and saves after each answer (history.rs). Its
//! include-secrets toggle is off by default and selects the full index for retrieval (DM Secrets in the
//! context) for the questions asked while it is on. Nothing here writes the World.

use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

use diagnostics::{log, Level, Origin};
use inference::{with_pinned_rules, Ai, AiError, Cancel, GenerateRequest, Message};
use serde::{Deserialize, Serialize};
use serde_json::json;
use world_engine::{
    edges_of_node, get_node, secret_node_ids, secret_node_titles, visible_text, Certainty,
    EngineError, NodeEdge, PinnedContext, TimeState, NEEDS_DETAIL_LABEL,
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
(rumor) means it is unconfirmed. If the entries do not answer the question, reply exactly: \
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
    /// Whether the answer read secrets: for a search by meaning, the full index was searched with the toggle on; for
    /// keyword results, which read no secret text, a secret Node is among the hits.
    pub include_secrets: bool,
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

/// One conversation with the assistant. Starts with secrets off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    /// Searches the full index (with DM Secrets) and gives secrets to the model while on.
    pub include_secrets: bool,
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
    /// True for a secret link. It is printed as a plain Edge: `to_text` never reads this field, so no knower or flag
    /// reaches the prompt (ADR 0034).
    pub secret: bool,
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
    /// The DM Secrets, one entry per secret in the DM's order. Only when the conversation includes them and the
    /// Node has any. Who knows a secret is never given.
    pub secrets: Option<Vec<String>>,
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

    /// Every Node the context names: the retrieved Nodes, then the Nodes at the other end of their Edges.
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
        citable
    }

    /// The context as the model reads it: per Node its number, title and Labels, hook, traits, secrets (when
    /// included) and Edges.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for node in &self.nodes {
            text.push_str(&format!("[{}] {}", node.id, node.title));
            if !node.labels.is_empty() {
                text.push_str(&format!(" ({})", node.labels.join(", ")));
            }
            text.push('\n');
            if !node.hook.is_empty() {
                text.push_str(&format!("Hook: {}\n", node.hook));
            }
            if !node.traits.is_empty() {
                text.push_str(&format!("Traits: {}\n", node.traits.join("; ")));
            }
            for secret in node.secrets.iter().flatten() {
                text.push_str(&format!("DM Secrets: {secret}\n"));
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
                    text.push_str(&format!("- {from} {} {to}{notes}\n", edge.predicate));
                }
            }
            text.push('\n');
        }
        text.trim_end().to_string()
    }
}

/// The context for these Nodes, in the order given: title, Labels, hook, traits, the DM Secrets only when
/// `include_secrets`, and up to CONTEXT_EDGES_PER_NODE of each Node's 1-hop Edges. Mentions read as the
/// title they show. With secrets off a secret Node is no entry, and no Edge that touches one or is a secret link is
/// listed; all are left out before the per-Node limit, and the Labels of every end are read in one query (ADR 0034).
/// With secrets on a secret link is listed as a plain Edge, with no knowers.
pub fn lore_context(
    world: &Path,
    ids: &[i64],
    include_secrets: bool,
) -> Result<LoreContext, EngineError> {
    let mut listed: Vec<(i64, Vec<NodeEdge>)> = Vec::with_capacity(ids.len());
    for &id in ids {
        listed.push((id, edges_of_node(world, id)?));
    }
    let hidden: HashSet<i64> = if include_secrets {
        HashSet::new()
    } else {
        let ends = listed
            .iter()
            .flat_map(|(_, edges)| edges.iter().map(|e| e.other_id));
        let all: Vec<i64> = ids.iter().copied().chain(ends).collect();
        secret_node_ids(world, &all)?
    };
    let mut nodes = Vec::new();
    for (id, edges) in listed {
        if hidden.contains(&id) {
            continue;
        }
        let node = get_node(world, id)?;
        let edges = edges
            .into_iter()
            .filter(|e| !hidden.contains(&e.other_id))
            .filter(|e| include_secrets || !e.edge.secret)
            .take(CONTEXT_EDGES_PER_NODE)
            .map(|e| ContextEdge {
                edge_id: e.edge.id,
                outgoing: e.edge.source == id,
                predicate: e.edge.predicate,
                other_id: e.other_id,
                other_title: e.other_title,
                past: e.edge.time_state == TimeState::Past,
                rumor: e.edge.certainty == Certainty::Rumor,
                secret: e.edge.secret,
            })
            .collect();
        let secrets: Vec<String> = if include_secrets {
            world_engine::secret_texts(world, id)?
                .iter()
                .map(|s| visible_text(s))
                .filter(|s| !s.trim().is_empty())
                .collect()
        } else {
            Vec::new()
        };
        nodes.push(ContextNode {
            id: node.id,
            labels: node.labels.into_iter().map(|l| l.name).collect(),
            hook: visible_text(&node.hook),
            traits: node.traits.iter().map(|t| visible_text(t)).collect(),
            secrets: (!secrets.is_empty()).then_some(secrets),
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

/// The Nodes that are secret now, as the earlier turns need them with secrets off: their ids and their titles in
/// lower case. Empty when secrets are on or there are no turns, so nothing is read then (ADR 0034).
struct SecretNames {
    ids: HashSet<i64>,
    titles: Vec<String>,
}

fn secret_names(world: &Path, conversation: &Conversation) -> Result<SecretNames, EngineError> {
    if conversation.include_secrets || conversation.turns.is_empty() {
        return Ok(SecretNames {
            ids: HashSet::new(),
            titles: Vec::new(),
        });
    }
    let secret = secret_node_titles(world)?;
    Ok(SecretNames {
        ids: secret.iter().map(|(id, _)| *id).collect(),
        titles: secret
            .into_iter()
            .map(|(_, title)| title.to_lowercase())
            .filter(|t| !t.trim().is_empty())
            .collect(),
    })
}

impl SecretNames {
    /// Whether an earlier turn is left out with secrets off: it used or cited a secret Node, or names one in its
    /// text. Its Edges do not count, so a turn about a public Node is kept.
    fn withholds(&self, turn: &ChatTurn) -> bool {
        let cited = turn
            .answer
            .sources
            .iter()
            .chain(&turn.answer.citations)
            .any(|c| self.ids.contains(&c.id));
        let text = turn.answer.text.to_lowercase();
        cited || self.titles.iter().any(|t| text.contains(t.as_str()))
    }
}

/// Answers `question` in `conversation`. Retrieves the top CONTEXT_NODES Nodes from the public index, or the
/// full index when the conversation includes secrets, keeping those scoring at least `min_score`. None left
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
    let include_secrets = conversation.include_secrets;
    let found = retrieve(ai, model, world, question, include_secrets, CONTEXT_NODES)?;
    let top_score = found.hits.first().and_then(|h| h.score);
    let names = secret_names(world, conversation)?;
    let answer = if found.mode == SearchMode::Keyword {
        Answer {
            kind: AnswerKind::Keyword,
            include_secrets: found.include_secrets,
            hits: found.hits,
            fallback: found.fallback,
            ..Answer::default()
        }
    } else {
        let relevant = found.relevant(min_score);
        if relevant.is_empty() {
            not_in_world(include_secrets)
        } else {
            // The World Rules are pinned at the start of the prompt (ADR 0027). A rule that retrieval also found
            // is not sent again in the lore entries, nor listed as a retrieved source.
            let pinned = inference::pinned_rules(ai, world, include_secrets)?;
            let pinned_ids = pinned.ids();
            let ids: Vec<i64> = relevant
                .iter()
                .map(|h| h.id)
                .filter(|id| !pinned_ids.contains(id))
                .collect();
            let context = lore_context(world, &ids, include_secrets)?;
            let timeline =
                world_engine::timeline_summary(world, include_secrets, TIMELINE_BUDGET_TOKENS)?;
            let request = GenerateRequest::chat(
                ASSISTANT_KIND,
                messages(
                    conversation,
                    &names,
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
                not_in_world(include_secrets)
            } else {
                Answer {
                    kind: AnswerKind::Answer,
                    citations: citations(&reply.text, &citable(&context, &pinned)),
                    provisional: context.provisional(),
                    text: reply.text,
                    sources,
                    include_secrets,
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
            "include_secrets": answer.include_secrets,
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

fn not_in_world(include_secrets: bool) -> Answer {
    Answer {
        kind: AnswerKind::NotInWorld,
        text: NOT_IN_WORLD.to_string(),
        include_secrets,
        ..Answer::default()
    }
}

/// Every Node the answer may cite: the context's, then the pinned rules' (which the prompt also names).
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

/// The system prompt, with the pinned World Rules in front, then the last few turns (a turn that read secrets
/// only while secrets are on, and with secrets off none that used or named a Node secret now), then the context
/// and the question.
fn messages(
    conversation: &Conversation,
    names: &SecretNames,
    rules: &str,
    context: &LoreContext,
    question: &str,
) -> Vec<Message> {
    let earlier: Vec<&ChatTurn> = conversation
        .turns
        .iter()
        .filter(|t| t.answer.kind != AnswerKind::Keyword && !t.answer.cancelled)
        .filter(|t| conversation.include_secrets || !t.answer.include_secrets)
        .filter(|t| !names.withholds(t))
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
