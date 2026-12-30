//! The prompt of a question. The frame is the Lore Assistant's, without chat history. A building task has the same frame
//! with instructions, reply size and JSON schema of its own (`crate::build`).

use std::path::Path;

use diagnostics::hash_text;
use embeddings::{
    provisional_note, CONTEXT_NODES, MAX_TOKENS, SYSTEM_PROMPT, TIMELINE_BUDGET_TOKENS,
};
use inference::{GenerateRequest, Message};
use world_engine::{estimate_tokens, PinnedContext};

use crate::aids::Aid;
use crate::answering::Answering;
use crate::build;
use crate::conversation;
use crate::lore::lore_entries;
use crate::wording::Wording;
use crate::world::{NodeIds, Question, WorldFolder};
use crate::{BenchError, BENCH_KIND, BUILD_KIND};

/// The keys of the Nodes a Facts supplied prompt holds, in prompt order: every needed Node, plus distractors
/// (other Nodes of the World) up to `embeddings::CONTEXT_NODES` in all; none when that many or more are needed.
///
/// A Node in `pinned` (the keys of the World Rules already in the system message) is never in the list, needed or
/// not, as the Lore Assistant does not send a pinned rule twice.
///
/// Repeatable: rank each Node by `diagnostics::hash_text("<question id>/<node key>")`. The distractors are the
/// lowest ranked, and the whole list is then sorted by the same rank, so a needed Node's place gives nothing away.
pub(crate) fn facts_supplied(
    world: &WorldFolder,
    question: &Question,
    pinned: &[String],
) -> Vec<String> {
    let is_pinned = |key: &str| pinned.iter().any(|p| p.as_str() == key);
    let rank = |key: &str| hash_text(&format!("{}/{key}", question.id));
    let needed = needed_entries(question, pinned);
    let mut others: Vec<&str> = world
        .facts
        .nodes
        .iter()
        .map(|n| n.key.as_str())
        .filter(|k| !needed.contains(k) && !is_pinned(k))
        .collect();
    others.sort_by_key(|k| rank(k));
    let room = CONTEXT_NODES.saturating_sub(needed.len());
    let mut context = needed;
    context.extend(others.into_iter().take(room));
    context.sort_by_key(|k| rank(k));
    context.into_iter().map(str::to_string).collect()
}

/// The needed Nodes that are lore entries: each once, without those in `pinned`.
pub(crate) fn needed_entries<'a>(question: &'a Question, pinned: &[String]) -> Vec<&'a str> {
    let mut needed: Vec<&str> = Vec::new();
    for key in question.needed() {
        if !pinned.contains(key) && !needed.contains(&key.as_str()) {
            needed.push(key.as_str());
        }
    }
    needed
}

/// The opt-in changes to a building task's prompt (`Aid`), and the sentence of the Names aid (`build::named_hints`,
/// empty when none). `Variant::NONE` is the default prompt.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Variant<'a> {
    pub aids: &'a [Aid],
    pub hints: &'a str,
}

impl Variant<'_> {
    /// The default prompt: no aid.
    pub(crate) const NONE: Variant<'static> = Variant {
        aids: &[],
        hints: "",
    };

    fn has(&self, aid: Aid) -> bool {
        self.aids.contains(&aid)
    }
}

/// A question ready to send, and the Nodes its prompt names.
pub(crate) struct Prompt {
    pub request: GenerateRequest,
    /// The ids a reply may cite: the citable ones of the lore entries, and the pinned World Rules.
    pub citable: Vec<i64>,
    /// What the prompt tells about the World: the pinned World Rules, the timeline summary and the lore entries,
    /// without the instructions and the question.
    pub given: String,
    /// The paragraphs (wording, answering rules) at the end of the system message. Empty when there are none.
    appended: String,
}

impl Prompt {
    /// Every word the model is given: the text of all messages, a blank line between each.
    pub fn text(&self) -> String {
        let parts: Vec<&str> = self
            .request
            .messages
            .iter()
            .map(|m| m.content.as_str())
            .collect();
        parts.join("\n\n")
    }

    /// `text` without the wording's paragraph, which tells nothing about the World: what a reply is held to
    /// (`score::invented`), so that a word of an example is still invented.
    pub fn unworded_text(&self) -> String {
        let parts: Vec<&str> = self
            .request
            .messages
            .iter()
            .map(|m| match m.role.as_str() {
                "system" => m
                    .content
                    .strip_suffix(self.appended.as_str())
                    .unwrap_or(&m.content),
                _ => m.content.as_str(),
            })
            .collect();
        parts.join("\n\n")
    }

    /// The estimated tokens this request takes of a context: every message plus the longest reply.
    pub fn tokens(&self) -> usize {
        request_tokens(&self.request.messages, self.request.max_tokens)
    }
}

/// The estimated tokens a request with these messages takes of a context, the longest reply (`max_tokens`) included.
fn request_tokens(messages: &[Message], max_tokens: u32) -> usize {
    let messages = messages.iter();
    messages.map(|m| estimate_tokens(&m.content)).sum::<usize>() + max_tokens as usize
}

/// The most tokens the reply to `question` may take.
fn reply_tokens(question: &Question) -> u32 {
    if question.expect.is_some() {
        build::MAX_TOKENS
    } else {
        MAX_TOKENS
    }
}

/// The request with these messages: for a building task of kind BUILD_KIND and with `build::schema`, else of kind
/// BENCH_KIND.
fn request(question: &Question, messages: Vec<Message>, answering: Answering) -> GenerateRequest {
    let tokens = reply_tokens(question);
    if question.expect.is_none() {
        return GenerateRequest {
            json_schema: answering.schema(),
            ..GenerateRequest::chat(BENCH_KIND, messages, tokens)
        };
    }
    GenerateRequest {
        json_schema: Some(build::schema()),
        ..GenerateRequest::chat(BUILD_KIND, messages, tokens)
    }
}

/// The system message, exactly as the Lore Assistant's: the pinned World Rules, the timeline summary
/// (`timeline`, already within TIMELINE_BUDGET_TOKENS) and SYSTEM_PROMPT (`build::SYSTEM_PROMPT` for a building task),
/// with a blank line between each and an empty one left out. `timeline` and `pinned` were read with the
/// question's secrets setting. A multi-step task adds `conversation::PROMPT` after the instructions (its list sentence
/// under `Aid::RunningList`), and then a `wording` other than `Current` its paragraph.
fn system_message(
    pinned: &PinnedContext,
    timeline: &str,
    question: &Question,
    wording: Wording,
    variant: Variant,
    answering: Answering,
) -> String {
    let instructions = match (question.expect.is_some(), variant.has(Aid::Examples)) {
        (false, _) => SYSTEM_PROMPT,
        (true, false) => build::SYSTEM_PROMPT,
        (true, true) => build::EXAMPLE_PROMPT,
    };
    let several = match question.multi_step() {
        None => "",
        Some(_) if variant.has(Aid::RunningList) => conversation::LIST_PROMPT,
        Some(_) => conversation::PROMPT,
    };
    let extra = appended(question, wording, answering);
    join_parts(&[
        pinned.text.as_str(),
        timeline,
        instructions,
        several,
        &extra,
    ])
}

/// What `wording` and `answering` append to the instructions for `question`: none for a building task, which has its
/// own wording paragraph and no answering rules.
fn appended(question: &Question, wording: Wording, answering: Answering) -> String {
    if question.expect.is_some() {
        wording.building_paragraph().to_string()
    } else {
        join_parts(&[wording.question_paragraph(), &answering.paragraph()])
    }
}

/// The parts with a blank line between each, an empty one left out.
fn join_parts(parts: &[&str]) -> String {
    let filled: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    filled.join("\n\n")
}

/// The timeline summary with the question's secrets setting, within TIMELINE_BUDGET_TOKENS.
fn timeline(world_file: &Path, question: &Question) -> Result<String, BenchError> {
    let summary =
        world_engine::timeline_summary(world_file, question.secrets, TIMELINE_BUDGET_TOKENS)?;
    Ok(summary.text)
}

/// The two messages of a request: `system_message`, then the lore entries (`entries`, as text) and the question. A
/// building task is introduced as `Request: `, and has `(none)` in place of no entries.
fn messages(
    pinned: &PinnedContext,
    timeline: &str,
    entries: &str,
    question: &Question,
    wording: Wording,
    variant: Variant,
    answering: Answering,
) -> Vec<Message> {
    let hints = if variant.hints.is_empty() {
        String::new()
    } else {
        format!("{}\n\n", variant.hints)
    };
    let user = match (&question.expect, entries) {
        (None, _) => format!("Lore entries:\n{entries}\n\nQuestion: {}", question.text),
        (Some(_), "") => format!("Lore entries:\n(none)\n\n{hints}Request: {}", question.text),
        (Some(_), _) => format!(
            "Lore entries:\n{entries}\n\n{hints}Request: {}",
            question.text
        ),
    };
    vec![
        Message::system(system_message(
            pinned, timeline, question, wording, variant, answering,
        )),
        Message::user(user),
    ]
}

/// The first of the `ranked` keys (best match first, without a pinned rule) that fit a context of `context_length`
/// tokens, for Full and Search only. Keeps their order. It stops at the first Node that does not fit, even when a
/// later, shorter one would, so a worse match never replaces a better one. Empty when the first does not fit.
///
/// Fits means `request_tokens` of `messages` is at most `context_length`, which is what `Prompt::tokens` of the
/// built prompt gives. Grow the entries text by one `lore_entries` of a single Node at a time (joined by a blank
/// line, as `lore_entries` does), rather than building every prefix again: a large World has hundreds of candidates.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fitting(
    world_file: &Path,
    ids: &NodeIds,
    pinned: &PinnedContext,
    ranked: &[String],
    question: &Question,
    context_length: usize,
    wording: Wording,
    variant: Variant,
    answering: Answering,
    compact: &[String],
) -> Result<Fit, BenchError> {
    let timeline = timeline(world_file, question)?;
    let compact_ids: Vec<i64> = compact.iter().filter_map(|key| ids.id(key)).collect();
    let mut kept = Vec::new();
    let mut entries = String::new();
    for (at, key) in ranked.iter().enumerate() {
        let id = ids
            .id(key)
            .ok_or_else(|| BenchError::World(format!("no Node has the key {key}")))?;
        let entry = lore_entries(
            world_file,
            &[id],
            question.secrets,
            &compact_ids,
            answering.edges_first,
        )?
        .text;
        // A secret Node with secrets off has no entry, so it is not part of the context.
        if entry.is_empty() {
            continue;
        }
        let candidate = if entries.is_empty() {
            entry
        } else {
            format!("{entries}\n\n{entry}")
        };
        let request = messages(
            pinned, &timeline, &candidate, question, wording, variant, answering,
        );
        if request_tokens(&request, reply_tokens(question)) > context_length {
            return Ok(Fit {
                kept,
                dropped: ranked.len() - at,
                full: true,
            });
        }
        entries = candidate;
        kept.push(key.clone());
    }
    Ok(Fit {
        kept,
        dropped: 0,
        full: false,
    })
}

/// What `fitting` kept of the ranked Nodes.
pub(crate) struct Fit {
    /// The keys kept, in rank order.
    pub kept: Vec<String>,
    /// How many of the ranked Nodes did not fit: those from the first that did not, on. Zero when all fit.
    pub dropped: usize,
    /// Whether the context was full: a Node did not fit, so the rest were left out for lack of room.
    pub full: bool,
}

/// The prompt the Lore Assistant sent for `question` when its answer names these `sources` (`Answer::sources`, in
/// order), rebuilt to score the reply: `embeddings::ask` does not give it back. Never sent.
///
/// The system message is `system_message`. The entries are `embeddings::lore_context(..).to_text()`, without the dates
/// and Audiences that `lore_entries` adds: the Lore Assistant was not given those, so a reply that names one invents
/// it. When `LoreContext::provisional` is not empty, the entries are followed by a blank line and the Lore
/// Assistant's note (`embeddings::provisional_note`), without the note's final
/// blank line, which `messages` adds.
///
/// `citable` is `LoreContext::citable`, then the pinned World Rules. `given` is as for `build`.
pub(crate) fn assistant(
    world_file: &Path,
    pinned: &PinnedContext,
    sources: &[i64],
    question: &Question,
) -> Result<Prompt, BenchError> {
    let lore = embeddings::lore_context(world_file, sources, question.secrets)?;
    let mut citable: Vec<i64> = lore.citable().iter().map(|c| c.id).collect();
    citable.extend(pinned.ids());
    let timeline = timeline(world_file, question)?;
    let mut entries = lore.to_text();
    let note = provisional_note(&lore);
    if !note.is_empty() {
        entries = format!("{entries}\n\n{}", note.trim_end());
    }
    let given = join_parts(&[pinned.text.as_str(), &timeline, &entries]);
    let messages = messages(
        pinned,
        &timeline,
        &entries,
        question,
        Wording::Current,
        Variant::NONE,
        Answering::default(),
    );
    Ok(Prompt {
        request: GenerateRequest::chat(BENCH_KIND, messages, MAX_TOKENS),
        citable,
        given,
        appended: String::new(),
    })
}

/// The request for `question` with these context Nodes (`request`): `system_message`, then one user message
/// `Lore entries:\n<entries>\n\nQuestion: <question>` (`messages`). The entries are `lore_entries`, with DM Secrets only when
/// the question has `secrets`. `wording` is as for `system_message`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    world_file: &Path,
    ids: &NodeIds,
    pinned: &PinnedContext,
    context: &[String],
    question: &Question,
    wording: Wording,
    variant: Variant,
    answering: Answering,
    compact: &[String],
) -> Result<Prompt, BenchError> {
    let compact_ids: Vec<i64> = compact.iter().filter_map(|key| ids.id(key)).collect();
    let context_ids = context
        .iter()
        .map(|key| {
            ids.id(key)
                .ok_or_else(|| BenchError::World(format!("no Node has the key {key}")))
        })
        .collect::<Result<Vec<i64>, BenchError>>()?;
    let lore = lore_entries(
        world_file,
        &context_ids,
        question.secrets,
        &compact_ids,
        answering.edges_first,
    )?;
    let mut citable = lore.citable;
    citable.extend(pinned.ids());
    let timeline = timeline(world_file, question)?;
    let given = join_parts(&[pinned.text.as_str(), &timeline, &lore.text]);
    let messages = messages(
        pinned, &timeline, &lore.text, question, wording, variant, answering,
    );
    let mut built = request(question, messages, answering);
    if question.expect.is_some() && variant.has(Aid::Schema) {
        built.json_schema = Some(build::schema_for(Some(&citable)));
    }
    Ok(Prompt {
        request: built,
        citable,
        given,
        appended: appended(question, wording, answering),
    })
}
