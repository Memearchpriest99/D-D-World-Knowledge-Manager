//! Multi-step building tasks (ADR 0033): the scripted DM, the turns of a conversation and what is scored of them beyond
//! `build::judge`. Everything but the turns is as for a single-message building task.

use inference::GenerateRequest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::build;
use crate::score;
use crate::world::{NodeIds, Question, WorldFolder};
use crate::Record;

/// The question type of a task in which the model asks for what the request leaves out.
pub(crate) const ASKS: &str = "building-asks";
/// The question type of a task in which the DM adds to the request and corrects it.
pub(crate) const FOLLOW_UPS: &str = "building-follow-ups";
/// The most questions the scripted DM answers. One more ends the task as a failure.
pub(crate) const MAX_QUESTIONS: usize = 3;
/// How many messages the DM sends in a `FOLLOW_UPS` task, the request included.
pub(crate) const MESSAGES: std::ops::RangeInclusive<usize> = 2..=4;
/// How many tasks of each kind a World has.
pub(crate) const TASKS_PER_KIND: usize = 10;
/// What the DM says to a question that no answer is about.
pub(crate) const NO_PREFERENCE: &str = "No preference.";

/// Added to the instructions of these tasks only.
pub(crate) const PROMPT: &str =
    "The request is a conversation: in every reply, \"steps\" is the whole list of changes \
the DM wants so far, not only the latest ones.";
/// `PROMPT` under `Aid::RunningList`, from the second message on (`list_request`).
pub(crate) const LIST_PROMPT: &str =
    "The request is a conversation: from the second message on, \"steps\" holds only \
the changes to add to the list shown, and \"remove\" the numbers of the changes to take out.";
/// As `PROMPT`, for the extraction call of `Aid::Resolve`.
pub(crate) const EXTRACT_PROMPT: &str =
    "The request is a conversation: \"changes\" is the whole list of changes the DM \
wants so far, not only the latest ones.";

/// The two kinds of multi-step building task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiStep {
    /// The model may ask, and the DM answers from `Question::dm_knows`.
    Asks,
    /// The DM sends `Question::follow_ups` one after another, whatever the model replies.
    FollowUps,
}

/// One thing the scripted DM knows and the request leaves out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DmAnswer {
    /// What the DM says, word for word.
    pub answer: String,
    /// The words that show a question is about this. One of them in the question, as a whole word and ignoring case,
    /// is enough, so list each form (`live`, `lives`).
    pub about: Vec<String>,
    /// The values the answer gives away, each as its accepted spellings. For an existing Node, its title. One of them
    /// in the last reply's steps is invented content when no message of the DM stated it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Vec<String>>,
}

/// One message of the DM and the model's reply to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    /// The DM's message: the request, a follow-up, or the answer to the question of the turn before.
    pub dm: String,
    /// The reply as it was scored or shown again. Empty when the AI failed.
    pub reply: String,
    /// The question of the reply's first Ask, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    /// As `Record::extraction`, for this turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction: Option<String>,
    /// Milliseconds to the complete reply, the search included.
    pub ms: u64,
}

impl Turn {
    /// The DM's message, with no reply yet.
    pub(crate) fn new(dm: String) -> Turn {
        Turn {
            dm,
            reply: String::new(),
            question: None,
            extraction: None,
            ms: 0,
        }
    }
}

/// The second message's request under `Aid::RunningList`: the changes held so far, numbered, with what to reply. A
/// "remove" field, with the numbers as its only choices, is added to the schema when there is a change to remove.
pub(crate) fn list_request(request: &mut GenerateRequest, held: &[Value]) {
    if !held.is_empty() {
        let numbers: Vec<u64> = (1..=held.len() as u64).collect();
        if let Some(schema) = request.json_schema.as_mut() {
            schema["properties"]["remove"] =
                json!({ "type": "array", "items": { "type": "integer", "enum": numbers } });
            if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
                required.push(json!("remove"));
            }
        }
    }
    let shown = if held.is_empty() {
        "Changes so far: none.".to_string()
    } else {
        let lines: Vec<String> = held
            .iter()
            .enumerate()
            .map(|(at, step)| format!("{}. {step}", at + 1))
            .collect();
        format!("Changes so far, numbered:\n{}", lines.join("\n"))
    };
    if let Some(last) = request.messages.last_mut() {
        last.content = format!(
            "{}\n\n{shown}\n\nIn \"steps\", give only the changes to add to this list, not those already in it. In \
\"remove\", give the numbers of the changes to take out; to change one, remove it and add its replacement.",
            last.content
        );
    }
}

/// Applies one reply of `Aid::RunningList` to `held`, the changes so far, and returns the reply as it is scored: its
/// `steps` are the whole list afterwards. The reply's "remove" numbers (as shown to the model) are taken out first,
/// then each added step not already held is appended. A reply with an Ask keeps `held` as it was and is returned with
/// its Ask alone, as the question of the turn. A reply that is not an object is returned as it is.
pub(crate) fn merge(held: &mut Vec<Value>, reply: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<Value>(reply) else {
        return reply.to_string();
    };
    if !value.is_object() {
        return reply.to_string();
    }
    let added: Vec<Value> = value["steps"].as_array().cloned().unwrap_or_default();
    let mut removed: Vec<usize> = value["remove"]
        .as_array()
        .map(|numbers| {
            numbers
                .iter()
                .filter_map(Value::as_u64)
                .filter(|n| (1..=held.len() as u64).contains(n))
                .map(|n| n as usize - 1)
                .collect()
        })
        .unwrap_or_default();
    removed.sort_unstable();
    removed.dedup();
    if let Some(object) = value.as_object_mut() {
        object.remove("remove");
    }
    if added.iter().any(|step| step["do"] == "ask") {
        value["steps"] = json!(added);
        return value.to_string();
    }
    for at in removed.into_iter().rev() {
        held.remove(at);
    }
    for step in added {
        if !held.contains(&step) {
            held.push(step);
        }
    }
    value["steps"] = json!(held);
    value.to_string()
}

/// The question of the first Ask among the reply's steps. None without an Ask, or when the reply is not JSON.
pub(crate) fn question_in(reply: &str) -> Option<String> {
    let value: Value = serde_json::from_str(reply).ok()?;
    let ask = value["steps"]
        .as_array()?
        .iter()
        .find(|step| step["do"] == "ask")?;
    Some(ask["question"].as_str().unwrap_or_default().to_string())
}

/// What the DM says after `turns`, the last of which has its reply. None when the task is over.
pub(crate) fn next_message(task: &Question, turns: &[Turn]) -> Option<String> {
    match task.multi_step()? {
        MultiStep::FollowUps => task.follow_ups.as_ref()?.get(turns.len() - 1).cloned(),
        MultiStep::Asks => {
            let question = turns.last()?.question.as_ref()?;
            (turns.len() <= MAX_QUESTIONS).then(|| answer(task, question))
        }
    }
}

/// Every answer the question is about, in the order of the task, or NO_PREFERENCE.
fn answer(task: &Question, question: &str) -> String {
    let text = score::searchable(question);
    let matching: Vec<&str> = task
        .dm_knows
        .iter()
        .flatten()
        .filter(|known| score::states(&text, &known.about))
        .map(|known| known.answer.as_str())
        .collect();
    if matching.is_empty() {
        NO_PREFERENCE.to_string()
    } else {
        matching.join(" ")
    }
}

/// Everything the DM said, a line per message: what is searched for, and what the aids take for the request.
pub(crate) fn said(turns: &[Turn]) -> String {
    let messages: Vec<&str> = turns.iter().map(|turn| turn.dm.as_str()).collect();
    messages.join("\n")
}

/// The conversation as the request shows it to the model: every message, and each earlier reply as the model gave it.
pub(crate) fn transcript(turns: &[Turn]) -> String {
    joined(turns, |turn| Some(format!("You: {}", turn.reply)))
}

/// `transcript` with only the questions of the replies, for the aids that ask about the DM's words.
pub(crate) fn outline(turns: &[Turn]) -> String {
    joined(turns, |turn| {
        turn.question.as_ref().map(|q| format!("You asked: {q}"))
    })
}

/// The first message, then for each later one what `reply` shows of the reply before it, and the message.
fn joined(turns: &[Turn], reply: impl Fn(&Turn) -> Option<String>) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (at, turn) in turns.iter().enumerate() {
        if at == 0 {
            parts.push(turn.dm.clone());
            continue;
        }
        parts.extend(reply(&turns[at - 1]));
        parts.push(format!("DM: {}", turn.dm));
    }
    parts.join("\n\n")
}

/// The whole conversation as the report lists it.
pub(crate) fn listing(turns: &[Turn]) -> String {
    let lines: Vec<String> = turns
        .iter()
        .flat_map(|turn| {
            let reply = if turn.reply.trim().is_empty() {
                "(no reply)"
            } else {
                turn.reply.as_str()
            };
            [format!("DM: {}", turn.dm), format!("Model: {reply}")]
        })
        .collect();
    lines.join("\n")
}

/// How many questions the model asked in `turns`, and how many of them the script had no answer to.
pub(crate) fn asked(task: &Question, turns: &[Turn]) -> (usize, usize) {
    let questions = turns.iter().filter(|turn| turn.question.is_some()).count();
    let unanswered = match task.multi_step() {
        Some(MultiStep::Asks) => turns.iter().filter(|t| t.dm == NO_PREFERENCE).count(),
        _ => 0,
    };
    (questions, unanswered)
}

/// The rules on a multi-step task that `build::judge` adds to those of a single-message one, on a record whose `reply`
/// is the last one, readable and judged. Does nothing on any other record.
///
/// - `not told: <first spelling>` in `invented` per value of `Question::dm_knows` that the steps use (an Ask's do not
///   count) and no message of the DM states.
/// - In `MultiStep::Asks`, a last reply that still asks is the question too many: `asked more than 3 questions` is then
///   the only failure, and the Ask itself is not invented content.
pub(crate) fn judge(record: &mut Record, world: &WorldFolder, ids: &NodeIds) {
    let Some(kind) = record.question.multi_step() else {
        return;
    };
    let told = score::searchable(&said(&record.turns));
    let steps = serde_json::from_str::<Value>(&record.reply)
        .ok()
        .and_then(|value| value["steps"].as_array().cloned())
        .unwrap_or_default();
    let (texts, titles) = used(&steps, world, ids);
    for known in record.question.dm_knows.iter().flatten() {
        for value in &known.values {
            let is_used = texts.iter().any(|text| score::states(text, value))
                || value
                    .iter()
                    .any(|spelling| titles.contains(&bare(spelling)));
            if is_used && !score::states(&told, value) {
                let line = format!("not told: {}", value[0]);
                if !record.invented.contains(&line) {
                    record.invented.push(line);
                }
            }
        }
    }
    let still_asks = record.turns.last().is_some_and(|t| t.question.is_some());
    if kind == MultiStep::Asks && still_asks {
        record.failures = vec![format!("asked more than {MAX_QUESTIONS} questions")];
        record.invented.retain(|line| line != "not expected: ask");
    }
}

/// What the steps use: the texts they set, as `score::searchable`, and the titles of the existing Nodes they name by
/// number, as `bare`.
fn used(steps: &[Value], world: &WorldFolder, ids: &NodeIds) -> (Vec<String>, Vec<String>) {
    let (mut texts, mut titles) = (Vec::new(), Vec::new());
    for step in steps.iter().filter(|step| step["do"] != "ask") {
        for (field, value) in step.as_object().into_iter().flatten() {
            if field == "do" || field == "field" {
                continue;
            }
            build::texts(value, &mut texts);
            let key = value.as_i64().and_then(|id| ids.key(id));
            let node = key.and_then(|key| world.facts.nodes.iter().find(|n| n.key == key));
            titles.extend(node.map(|node| bare(&node.title)));
        }
    }
    let texts = texts.iter().map(|text| score::searchable(text)).collect();
    (texts, titles)
}

/// A title as it is compared: `score::normal`, without one leading "the".
fn bare(title: &str) -> String {
    build::without_the(&score::normal(title)).to_string()
}
