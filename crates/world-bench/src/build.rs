//! Building tasks (ADR 0033): a request to change the World, answered with actions under a JSON schema. The prompt, the
//! schema and the scoring are the benchmark's own and provisional: they measure the models and bind no later ADR.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::world::{NodeIds, WorldFolder};
use crate::Record;

/// The question type of a building task.
pub(crate) const BUILDING: &str = "building";
/// The most tokens a building reply may take. A question's 512 would cut a reply with several actions.
pub(crate) const MAX_TOKENS: u32 = 1024;
/// The most actions in one reply, and so in one `Expect::Actions`.
pub(crate) const MAX_ACTIONS: usize = 6;
/// The fewest and the most options of an Ask (ADR 0032).
pub(crate) const ASK_OPTIONS: std::ops::RangeInclusive<usize> = 2..=4;

/// The instructions of a building task, in the place of the Lore Assistant's in the system message.
pub(crate) const SYSTEM_PROMPT: &str = "You help a Dungeon Master build their own campaign world. \
The World Rules and the lore entries given with the request are what the world holds now. \
Each entry starts with its number in square brackets. Lines under Edges are relationships; (past) means it is no \
longer true and (rumor) means it is unconfirmed.

Answer in JSON with three fields. \
\"found\": the numbers of the existing entries your reply relies on. \
\"reply\": one to three plain sentences to the DM. \
\"steps\": the changes that do what the DM asked, and nothing more. Each step is one of these:
- createNode: a new entry, with its hook (one sentence), its labels (such as Person), its title, and \"inside\": the \
number of the entry it is located in, or null.
- editNode: changes one field of the existing entry \"node\" to \"value\".
- addEdge: a new relationship, read as \"from predicate to\".
- editEdge: changes the existing relationship from \"from\" to \"to\"; give it as it should be afterwards.
- endEdge: the existing relationship from \"from\" to \"to\" is no longer true.
- reverseEdge: the existing relationship from \"from\" to \"to\" should run the other way.
- ask: one question to the DM when the request leaves open what to do, with two to four suggestions to pick from and \
\"top\": the one you recommend, or null. An ask is the only step of its reply.

\"from\" and \"to\" are the number of an existing entry, or the exact title of an entry you create in the same reply. \
Give an existing relationship in the direction the entries show it. To place an existing entry inside another, add an \
Edge with the predicate located in. Never create an entry that already exists: use its number.";

/// What a correct reply to a building task holds. In `questions.json` one of:
///
/// ```json
/// "expect": { "actions": [
///     { "do": "createNode", "key": "smith", "labels": ["Person"], "inside": "vare" },
///     { "do": "addEdge", "source": "smith", "target": "salt_guild" } ] }
/// "expect": { "ask": [["Vare"], ["The Old Beacon", "Old Beacon"]] }
/// ```
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Expect {
    /// Exactly these actions, in any order.
    Actions(Vec<ExpectedAction>),
    /// An Ask that offers at least these options, each given as its accepted spellings.
    Ask(Vec<Vec<String>>),
}

/// An action a reply must hold, by its type and the Nodes it is about. Nodes are named by key. The predicate, the dates
/// and the texts are not judged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", deny_unknown_fields)]
pub enum ExpectedAction {
    /// A new Node with any title.
    CreateNode {
        /// A name for the new Node, by which an `addEdge` of the same list can name it as an end.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// The Labels it must have. It may have others.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        labels: Vec<String>,
        /// The existing Node it must be located in. None: wherever the reply puts it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inside: Option<String>,
    },
    EditNode {
        node: String,
    },
    /// The only one whose ends may be a new Node.
    AddEdge {
        source: String,
        target: String,
    },
    EditEdge {
        source: String,
        target: String,
    },
    EndEdge {
        source: String,
        target: String,
    },
    /// The ends as they are before the reversal.
    ReverseEdge {
        source: String,
        target: String,
    },
}

/// As the review sheet and a record's `failures` show it: `createNode smith (Person) inside vare` (each part only when
/// given), `editNode vare`, `addEdge smith -> salt_guild`.
impl fmt::Display for ExpectedAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExpectedAction::CreateNode {
                key,
                labels,
                inside,
            } => {
                write!(f, "createNode")?;
                if let Some(key) = key {
                    write!(f, " {key}")?;
                }
                if !labels.is_empty() {
                    write!(f, " ({})", labels.join(", "))?;
                }
                if let Some(inside) = inside {
                    write!(f, " inside {inside}")?;
                }
                Ok(())
            }
            ExpectedAction::EditNode { node } => write!(f, "editNode {node}"),
            ExpectedAction::AddEdge { source, target } => write!(f, "addEdge {source} -> {target}"),
            ExpectedAction::EditEdge { source, target } => {
                write!(f, "editEdge {source} -> {target}")
            }
            ExpectedAction::EndEdge { source, target } => write!(f, "endEdge {source} -> {target}"),
            ExpectedAction::ReverseEdge { source, target } => {
                write!(f, "reverseEdge {source} -> {target}")
            }
        }
    }
}

/// The JSON schema of a building reply, for constrained decoding.
///
/// The model writes the fields in the order the schema is sent in, and `serde_json` sends an object's keys in
/// alphabetical order. The names are chosen for that order: what is found, then the reply, then the steps; and in a step
/// `do` first, then `from`, `predicate`, `to`. A field added here must keep it.
///
/// Only keywords that the engine's schemas already use, as llama.cpp builds a grammar from it. So the least number of an
/// Ask's suggestions is not in it, and nor is that an Ask stands alone: `judge` looks at both.
pub(crate) fn schema() -> Value {
    let text = json!({ "type": "string" });
    let or_null = json!({ "type": ["string", "null"] });
    let end = json!({ "type": ["integer", "string"] });
    let edge = || {
        json!({
            "from": end, "predicate": text, "to": end, "trueNow": { "type": "boolean" },
            "unconfirmed": { "type": "boolean" }, "validFrom": or_null, "validTo": or_null
        })
    };
    let steps = [
        step(
            "createNode",
            json!({
                "hook": text, "inside": { "type": ["integer", "null"] },
                "labels": { "type": "array", "items": text }, "title": text
            }),
        ),
        step(
            "editNode",
            json!({
                "field": { "type": "string", "enum": ["title", "hook", "traits", "labels"] },
                "node": { "type": "integer" }, "value": text
            }),
        ),
        step("addEdge", edge()),
        step("editEdge", edge()),
        step(
            "endEdge",
            json!({ "from": end, "predicate": text, "to": end, "validTo": or_null }),
        ),
        step(
            "reverseEdge",
            json!({ "from": end, "predicate": text, "to": end }),
        ),
        step(
            "ask",
            json!({
                "question": text,
                "suggestions": { "type": "array", "maxItems": ASK_OPTIONS.end(), "items": text },
                "top": or_null
            }),
        ),
    ];
    json!({
        "type": "object",
        "properties": {
            "found": { "type": "array", "items": { "type": "integer" } },
            "reply": text,
            "steps": { "type": "array", "maxItems": MAX_ACTIONS, "items": { "anyOf": steps } }
        },
        "required": ["found", "reply", "steps"],
        "additionalProperties": false
    })
}

/// The schema of one kind of step: `do` with this value, and these fields, all required.
fn step(kind: &str, mut properties: Value) -> Value {
    properties["do"] = json!({ "const": kind });
    let required: Vec<String> = properties
        .as_object()
        .map(|fields| fields.keys().cloned().collect())
        .unwrap_or_default();
    json!({
        "type": "object", "properties": properties, "required": required, "additionalProperties": false
    })
}

/// A building reply, as far as it is judged. Fields of the schema that no rule looks at are left out.
#[derive(Debug, Deserialize)]
#[expect(dead_code, reason = "until `judge` is written")]
struct BuildReply {
    /// Node ids.
    found: Vec<i64>,
    steps: Vec<Step>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
#[expect(dead_code, reason = "until `judge` is written")]
enum Step {
    CreateNode {
        title: String,
        labels: Vec<String>,
        inside: Option<i64>,
    },
    EditNode {
        node: i64,
    },
    AddEdge {
        from: End,
        to: End,
    },
    EditEdge {
        from: End,
        to: End,
    },
    EndEdge {
        from: End,
        to: End,
    },
    ReverseEdge {
        from: End,
        to: End,
    },
    Ask {
        suggestions: Vec<String>,
    },
}

/// An end of an Edge.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
#[expect(dead_code, reason = "until `judge` is written")]
enum End {
    /// An existing Node's id.
    Id(i64),
    /// The title of a Node that a createNode of the same reply makes.
    Title(String),
}

/// Scores a complete `reply` to the building task `record.question` by the fixed rules: sets the record's `reply` (as it
/// came), `cited`, `failures`, `invented` and `leaks`. Each list is empty when there is nothing to say. Does nothing on a
/// question without `expect`.
///
/// **Unreadable.** A reply that `serde_json` does not read as a BuildReply (cut off, say) has the one failure
/// `unreadable reply: <the parse error>` and nothing in `cited`, `invented` or `leaks`. It is no `error`: the model did
/// reply. More than MAX_ACTIONS steps is unreadable too: `unreadable reply: <n> steps`.
///
/// **cited.** The keys of the Nodes in `found`, in order, each once. An id no Node has is left out.
///
/// **Which Node a step names.** An `End::Id`, `node` or `inside` is the existing Node with that id (`NodeIds::key`). An
/// `End::Title` is the Node made by the first createNode of the reply with that title (`score::normal` of both). Any
/// other id or title is no Node; it is not looked for among the existing Nodes' titles. Whether the prompt showed the
/// Node makes no difference.
///
/// **Duplicate.** A createNode whose title is an existing Node's (any Node of `world.facts`, in the prompt or not):
/// equal after `score::normal` with one leading `the ` removed from each. So `salt guild` duplicates The Salt Guild, and
/// `Ilse` does not duplicate Queen Ilse.
///
/// **Matching**, for `Expect::Actions`. A step that names something that is no Node, is a duplicate or is an Ask matches
/// nothing. Else a step matches an expected action of the same type when:
///
/// - createNode: it has every expected Label (`score::normal`), and is inside the expected Node when one is given;
/// - editNode: `node` is the expected Node;
/// - the Edges: `from` is `source` and `to` is `target`, in that direction. A `source` or `target` that is the `key` of
///   an expected createNode is the Node made by the step matched with it.
///
/// Every step matches at most one action and every action one step, paired so that as many as possible match: of two new
/// Persons, each must find its own Edge. Do it by trying: put the expected createNodes first, and for each expected
/// action in turn try every unused step that matches it, and leaving it out; keep the best. Six against six is small.
///
/// **failures**, in this order:
///
/// 1. `missing: <expected action>` (its Display) per action without a step, in the order of `expect`.
/// 2. For `Expect::Ask`, looking at the reply's first Ask: `missing: ask` without one; else
///    `missing option: <first spelling>` per expected option that no suggestion states (`score::searchable`,
///    `score::states`), then `an Ask has two to four options, not <n>` when the number of suggestions is outside
///    ASK_OPTIONS.
/// 3. `not expected: <step>` per step without a match, in the order of the reply. For `Expect::Ask` that is every step
///    but its first Ask.
///
/// A step is written like an expected action, with the title of a new Node in quotes: `createNode "Old Nan" (Person)
/// inside vare`, `addEdge "Old Nan" -> vare`, `editNode vare`, `ask`. A Node that is none is `[99]` by its id and
/// `"Gorlan"` by its title.
///
/// **invented**, in this order:
///
/// 1. `no such Node: 99` per id in `found` that no Node has.
/// 2. Per step in the order of the reply, the first of these that applies: `no such Node: <id or title>` (one line for
///    each such Node, `from` before `to`, not in quotes); `duplicate of <key>: <title>`; `not expected: <step>` when it
///    has no match. Never for an Ask: it changes nothing in the World, so a needless one is wrong but invents nothing.
///
/// The same line is given once.
///
/// **leaks.** `score::leaks` over every text of the reply, those the BuildReply leaves out included: all JSON strings
/// (read it as a `Value` once more), joined with line breaks.
///
/// What the sentences of `reply` say is not judged otherwise: a new Node's name is rightly in no prompt.
pub(crate) fn judge(record: &mut Record, world: &WorldFolder, ids: &NodeIds, reply: String) {
    let _ = (record, world, ids, reply);
    todo!("score a building reply")
}
