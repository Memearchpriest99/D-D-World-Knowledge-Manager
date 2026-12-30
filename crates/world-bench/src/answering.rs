//! Answering rules (ADR 0033): ways of asking a question's answer that a run may opt into, to see whether they cut the
//! invented replies. The default changes nothing. Each rule is generic: it names no World, question or entry.
//!
//! - `sentence`: one more sentence in the system message, which asks for only what was asked and the refusal when the
//!   entries do not state it. Like a wording, it is appended after the instructions and not scored as invented.
//! - `check`: a second call to the same model, which trims the answer against the entries it was written from: it
//!   removes what the entries do not state and what was not asked, and gives the refusal when nothing is left
//!   (`Answering::check_messages`). Only for an answer that is not already the refusal.
//! - `json`: the answer is constrained to a JSON object of three fields, in this order: the numbers of the entries
//!   used, whether the entries state the answer, and the answer. A false flag becomes the canonical refusal in code
//!   (`Answering::read`). serde_json keeps object keys sorted, so the keys carry a letter each to keep that order.

use embeddings::NOT_IN_WORLD;
use inference::Message;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Which answering rules a run uses. The default has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answering {
    /// The sentence about answering only what was asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sentence: bool,
    /// The JSON-constrained answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json: bool,
    /// The second call that trims the answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub check: bool,
    /// Three replies; the refusal unless they agree.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vote: bool,
    /// The Nodes that follow the hits (not named, not hits) show only their title, labels and Edges.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compact: bool,
    /// A full entry lists its Edges before its date, hook, traits and secrets.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edges_first: bool,
    /// Names in the answer that no Edge of a cited entry ties to it are dropped from the answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub names: bool,
    /// The answer is the reply at temperature 0; names it holds that fewer than two of three replies at 0.3 also
    /// name are omitted from it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub intersect: bool,
    /// For an answer naming two or more entries, one yes-or-no call per name; a name the reply says no to is omitted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub verify: bool,
}

/// The instructions of the checking call.
const CHECK_SYSTEM: &str = "You check a reply about a Dungeon Master's campaign world against the lore entries it \
was written from. Keep the reply's citations in square brackets. Remove every name, number, value, list item and claim \
that the entries do not state, and every part the question did not ask for. If the entries state none of the reply, \
reply exactly: I don't have that in your world. Otherwise reply with the checked reply only, in the same form.";

/// The key of the entries in the JSON answer.
const ENTRIES: &str = "a_entries";
/// The key of the flag in the JSON answer.
const STATED: &str = "b_stated";
/// The key of the answer in the JSON answer.
const ANSWER: &str = "c_answer";

impl Answering {
    /// The names the command line takes, joined by `+`: `sentence`, `json`, `check`. `current` is none of them.
    pub fn parse(text: &str) -> Result<Answering, String> {
        let mut answering = Answering::default();
        if text == "current" {
            return Ok(answering);
        }
        for part in text.split('+') {
            match part {
                "sentence" => answering.sentence = true,
                "json" => answering.json = true,
                "check" => answering.check = true,
                "vote" => answering.vote = true,
                "compact" => answering.compact = true,
                "edges-first" => answering.edges_first = true,
                "names" => answering.names = true,
                "intersect" => answering.intersect = true,
                "verify" => answering.verify = true,
                other => {
                    return Err(format!(
                        "unknown answering rule {other}: say sentence, json or check, joined by +"
                    ))
                }
            }
        }
        Ok(answering)
    }

    /// The name the report uses: `current` when no rule is on.
    pub fn name(self) -> String {
        let mut parts = Vec::new();
        if self.sentence {
            parts.push("sentence");
        }
        if self.json {
            parts.push("json");
        }
        if self.check {
            parts.push("check");
        }
        if self.vote {
            parts.push("vote");
        }
        if self.compact {
            parts.push("compact");
        }
        if self.edges_first {
            parts.push("edges-first");
        }
        if self.names {
            parts.push("names");
        }
        if self.intersect {
            parts.push("intersect");
        }
        if self.verify {
            parts.push("verify");
        }
        if parts.is_empty() {
            "current".to_string()
        } else {
            parts.join("+")
        }
    }

    /// True when no rule is on. A record without one has this value.
    pub fn is_current(&self) -> bool {
        *self == Answering::default()
    }

    /// The paragraph appended to the instructions of a question, empty when no rule adds one.
    pub(crate) fn paragraph(self) -> String {
        let mut parts = Vec::new();
        if self.sentence {
            parts.push(
                "Answer only what the question asks, naming nothing else, not even to rule it out or compare it; \
when the entries do not state the answer, give the refusal and nothing more.",
            );
        }
        if self.json {
            parts.push(
                "Reply in JSON with three fields, in this order: a_entries, the numbers of the entries your answer \
uses; b_stated, true when the entries state the answer and false when they do not; c_answer, your reply in one to \
three plain sentences, or the refusal when b_stated is false.",
            );
        }
        parts.join(" ")
    }

    /// The JSON schema the reply is constrained to, when the `json` rule is on.
    pub(crate) fn schema(self) -> Option<Value> {
        self.json.then(|| {
            json!({
                "type": "object",
                "properties": {
                    ENTRIES: { "type": "array", "items": { "type": "integer" } },
                    STATED: { "type": "boolean" },
                    ANSWER: { "type": "string" }
                },
                "required": [ENTRIES, STATED, ANSWER],
                "additionalProperties": false
            })
        })
    }

    /// The messages of the checking call: `checking` (the question's message, with the entries and the question), then
    /// the reply to check. Empty when the `check` rule is off.
    pub(crate) fn check_messages(self, checking: &str, reply: &str) -> Vec<Message> {
        if !self.check {
            return Vec::new();
        }
        vec![
            Message::system(CHECK_SYSTEM),
            Message::user(format!("{checking}\n\nReply to check: {reply}")),
        ]
    }

    /// The reply the scorer reads, from what the model wrote. Without the `json` rule it is `reply`. With it: the
    /// refusal when `b_stated` is false; otherwise `c_answer`, with a citation `[n]` added for each entry number that
    /// the answer does not already cite. A reply that is not the JSON is kept as it is, so that it scores as written.
    pub(crate) fn read(self, reply: &str) -> String {
        if !self.json {
            return reply.to_string();
        }
        let Ok(value) = serde_json::from_str::<Value>(reply.trim()) else {
            return reply.to_string();
        };
        let (Some(stated), Some(answer), Some(entries)) = (
            value[STATED].as_bool(),
            value[ANSWER].as_str(),
            value[ENTRIES].as_array(),
        ) else {
            return reply.to_string();
        };
        if !stated {
            return NOT_IN_WORLD.to_string();
        }
        let mut text = answer.trim().to_string();
        for id in entries.iter().filter_map(Value::as_i64) {
            let marker = format!("[{id}]");
            if !text.contains(&marker) {
                text.push(' ');
                text.push_str(&marker);
            }
        }
        text
    }
}
