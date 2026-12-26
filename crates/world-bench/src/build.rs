//! Building tasks (ADR 0033): a request to change the World, answered with actions under a JSON schema. The prompt, the
//! schema and the scoring are the benchmark's own and provisional: they measure the models and bind no later ADR.

use std::fmt;

use inference::GenerateRequest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::conversation;
use crate::score;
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

/// `SYSTEM_PROMPT` in a few lines, with one example step per kind of change, from an invented world unlike any other
/// (`Aid::Examples`).
pub(crate) const EXAMPLE_PROMPT: &str = "You help a Dungeon Master build their own campaign world. The lore entries \
are what the world holds now; each starts with its number in square brackets. Answer in JSON: \"found\" (the numbers \
of the entries you relied on), \"reply\" (one to three sentences) and \"steps\" (only the changes asked for). Each \
step has \"do\" set to createNode, editNode, addEdge, editEdge, endEdge, reverseEdge or ask. Use an existing entry's \
number and never create an entry that already exists. Examples from another world, with [5] Ilka Marrow (Person), \
[9] Brindle Hold (Place), [12] The Tidewardens (Guild), [20] Cobbleford (Place): \
createNode {\"do\": \"createNode\", \"title\": \"Nim\", \"labels\": [\"Person\"], \"inside\": 9, \"hook\": \"A fisher.\"}; \
editNode {\"do\": \"editNode\", \"node\": 9, \"field\": \"title\", \"value\": \"Brindle Keep\"}; \
addEdge {\"do\": \"addEdge\", \"from\": 5, \"predicate\": \"member of\", \"to\": 12, \"trueNow\": true}; \
editEdge {\"do\": \"editEdge\", \"from\": 5, \"predicate\": \"apprentice of\", \"to\": 12}; \
endEdge {\"do\": \"endEdge\", \"from\": 5, \"predicate\": \"member of\", \"to\": 12, \"validTo\": \"1204\"}; \
reverseEdge {\"do\": \"reverseEdge\", \"from\": 12, \"predicate\": \"holds\", \"to\": 9}; \
ask {\"do\": \"ask\", \"question\": \"Where should Nim live?\", \"suggestions\": [\"Brindle Hold\", \"Cobbleford\"], \"top\": \"Brindle Hold\"} \
(an ask is the only step of its reply).";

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
    schema_for(None)
}

/// `schema`, with the ids restricted (`Aid::Schema`) to `allowed` when that is given and not empty: a Node's id is then
/// one of them, and an end may still be the title of a Node the reply creates. Without it, the schema is `schema`'s.
pub(crate) fn schema_for(allowed: Option<&[i64]>) -> Value {
    let allowed = allowed.filter(|ids| !ids.is_empty());
    let text = json!({ "type": "string" });
    let or_null = json!({ "type": ["string", "null"] });
    let (id, end, inside, found) = match allowed {
        None => (
            json!({ "type": "integer" }),
            json!({ "type": ["integer", "string"] }),
            json!({ "type": ["integer", "null"] }),
            json!({ "type": "array", "items": { "type": "integer" } }),
        ),
        Some(ids) => {
            let id = json!({ "type": "integer", "enum": ids });
            (
                id.clone(),
                json!({ "anyOf": [id.clone(), { "type": "string" }] }),
                json!({ "anyOf": [id.clone(), { "type": "null" }] }),
                json!({ "type": "array", "items": id.clone() }),
            )
        }
    };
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
                "hook": text, "inside": inside,
                "labels": { "type": "array", "items": text }, "title": text
            }),
        ),
        step(
            "editNode",
            json!({
                "field": { "type": "string", "enum": ["title", "hook", "traits", "labels"] },
                "node": id, "value": text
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
            "found": found,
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

/// The kinds of step a reply may hold, as `do` names them.
const KINDS: [&str; 7] = [
    "createNode",
    "editNode",
    "addEdge",
    "editEdge",
    "endEdge",
    "reverseEdge",
    "ask",
];

/// The first request of `Aid::Steps`: the messages of `base` with a last instruction, and a schema that asks only for
/// the kinds of change the request needs (`changes`).
pub(crate) fn choose_request(base: &GenerateRequest) -> GenerateRequest {
    let mut request = base.clone();
    request.json_schema = Some(json!({
        "type": "object",
        "properties": {
            "changes": { "type": "array", "maxItems": MAX_ACTIONS, "items": { "type": "string", "enum": KINDS } }
        },
        "required": ["changes"],
        "additionalProperties": false
    }));
    if let Some(last) = request.messages.last_mut() {
        last.content = format!(
            "{}\n\nFirst answer only with \"changes\": the kinds of change this request needs, each one of createNode, \
editNode, addEdge, editEdge, endEdge or reverseEdge; or just ask when the request leaves open what to do.",
            last.content
        );
    }
    request
}

/// The kinds that `choose_request`'s reply names, in the order of `KINDS`; `ask` alone when it names one. Empty when the
/// reply is unreadable or names none.
pub(crate) fn chosen_kinds(reply: &str) -> Vec<&'static str> {
    let Ok(value) = serde_json::from_str::<Value>(reply) else {
        return Vec::new();
    };
    let named: Vec<&str> = value["changes"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let kinds: Vec<&'static str> = KINDS
        .into_iter()
        .filter(|kind| named.contains(kind))
        .collect();
    if kinds.contains(&"ask") {
        return vec!["ask"];
    }
    kinds
}

/// The second request of `Aid::Steps`: `base` with its steps limited to `kinds` (the kinds of `base`'s schema that are
/// among them), and the choice said in its last message. `base` as it is when `kinds` is empty.
pub(crate) fn fill_request(base: &GenerateRequest, kinds: &[&str]) -> GenerateRequest {
    let mut request = base.clone();
    if kinds.is_empty() {
        return request;
    }
    let steps = request
        .json_schema
        .as_mut()
        .and_then(|schema| schema.pointer_mut("/properties/steps/items/anyOf"))
        .and_then(Value::as_array_mut);
    if let Some(steps) = steps {
        let kept: Vec<Value> = steps
            .iter()
            .filter(|step| {
                step.pointer("/properties/do/const")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kinds.contains(&kind))
            })
            .cloned()
            .collect();
        if !kept.is_empty() {
            *steps = kept;
        }
    }
    if let Some(last) = request.messages.last_mut() {
        last.content = format!(
            "{}\n\nThe kinds of change chosen for this request: {}. Give the full reply, with steps of these kinds only.",
            last.content,
            kinds.join(", ")
        );
    }
    request
}

/// The Nodes whose title the request names (as whole words, with or without a leading "the"), each with its number, as
/// one sentence for the prompt (`Aid::Names`). Empty when none is named. Reads the request and the World's titles only.
pub(crate) fn named_hints(request: &str, world: &WorldFolder, ids: &NodeIds) -> String {
    let text = score::searchable(request);
    let named: Vec<String> = world
        .facts
        .nodes
        .iter()
        .filter_map(|node| {
            let title = without_the(&score::normal(&node.title)).to_string();
            if title.is_empty() || !score::has_word(&text, &title) {
                return None;
            }
            Some(format!("[{}] {}", ids.id(&node.key)?, node.title))
        })
        .collect();
    if named.is_empty() {
        return String::new();
    }
    format!(
        "Named in the request, already in the World: {}. Use these numbers; do not create them again.",
        named.join("; ")
    )
}

/// What is wrong with a building reply that code can see, as one sentence for the model (`Aid::Retry`), or None when
/// nothing is: a createNode of a Node that exists (`duplicate`), an addEdge whose Edge exists (same ends and predicate),
/// or an editNode that sets the title or hook a Node already has. An unreadable reply has none.
pub(crate) fn retry_reason(reply: &str, world: &WorldFolder, ids: &NodeIds) -> Option<String> {
    let value: Value = serde_json::from_str(reply).ok()?;
    let steps = value.get("steps")?.as_array()?;
    let key_of = |value: Option<&Value>| -> Option<(i64, &str)> {
        let id = value?.as_i64()?;
        Some((id, ids.key(id)?))
    };
    let mut problems: Vec<String> = Vec::new();
    for step in steps {
        match step.get("do").and_then(Value::as_str) {
            Some("createNode") => {
                let Some(title) = step.get("title").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(id) = duplicate(world, title).and_then(|key| ids.id(key)) {
                    problems.push(format!(
                        "\"{title}\" already exists as [{id}]; use that number instead of creating it"
                    ));
                }
            }
            Some("addEdge") => {
                let (Some((from_id, from)), Some((to_id, to))) =
                    (key_of(step.get("from")), key_of(step.get("to")))
                else {
                    continue;
                };
                let predicate =
                    score::normal(step.get("predicate").and_then(Value::as_str).unwrap_or(""));
                let exists = world.facts.edges.iter().any(|edge| {
                    edge.source == from
                        && edge.target == to
                        && score::normal(&edge.predicate) == predicate
                });
                if exists {
                    problems.push(format!(
                        "the relationship [{from_id}] to [{to_id}] already exists; do not add it again"
                    ));
                }
            }
            Some("editNode") => {
                let Some((id, key)) = key_of(step.get("node")) else {
                    continue;
                };
                let Some(node) = world.facts.nodes.iter().find(|n| n.key == key) else {
                    continue;
                };
                let field = step.get("field").and_then(Value::as_str).unwrap_or("");
                let current = match field {
                    "title" => node.title.as_str(),
                    "hook" => node.hook.as_str(),
                    _ => continue,
                };
                let value = step.get("value").and_then(Value::as_str).unwrap_or("");
                if score::normal(current) == score::normal(value) {
                    problems.push(format!("[{id}] already has that {field}"));
                }
            }
            _ => {}
        }
    }
    (!problems.is_empty()).then(|| format!("{}.", once(problems).join("; ")))
}

/// A building reply, as far as it is judged. Fields of the schema that no rule looks at are left out.
#[derive(Debug, Deserialize)]
struct BuildReply {
    /// Node ids.
    found: Vec<i64>,
    steps: Vec<Step>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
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
enum End {
    /// An existing Node's id.
    Id(i64),
    /// The title of a Node that a createNode of the same reply makes.
    Title(String),
}

/// A Node a step names, once looked up.
#[derive(Clone, Debug, PartialEq)]
enum Named {
    /// An existing Node, by key.
    Existing(String),
    /// The Node the createNode at this place in the reply makes, with its title as written.
    New(usize, String),
    /// No Node. `raw` is the id or title as written (`no such Node: <raw>`); `shown` is how a step shows it.
    Missing { raw: String, shown: String },
}

impl Named {
    /// As a step's text shows it: the key, `"title"` for a new Node, `[id]` or `"title"` for none.
    fn show(&self) -> String {
        match self {
            Named::Existing(key) => key.clone(),
            Named::New(_, title) => format!("\"{title}\""),
            Named::Missing { shown, .. } => shown.clone(),
        }
    }

    fn is_missing(&self) -> bool {
        matches!(self, Named::Missing { .. })
    }
}

/// A step with its Nodes looked up.
#[derive(Debug)]
enum Resolved {
    Create {
        title: String,
        labels: Vec<String>,
        inside: Option<Named>,
    },
    Edit {
        node: Named,
    },
    Edge {
        kind: &'static str,
        from: Named,
        to: Named,
    },
    Ask {
        suggestions: Vec<String>,
    },
}

impl Resolved {
    /// As a failure or invented line shows the step, as `ExpectedAction` shows an expected one.
    fn show(&self) -> String {
        match self {
            Resolved::Create {
                title,
                labels,
                inside,
            } => {
                let mut text = format!("createNode \"{title}\"");
                if !labels.is_empty() {
                    text.push_str(&format!(" ({})", labels.join(", ")));
                }
                if let Some(inside) = inside {
                    text.push_str(&format!(" inside {}", inside.show()));
                }
                text
            }
            Resolved::Edit { node } => format!("editNode {}", node.show()),
            Resolved::Edge { kind, from, to } => {
                format!("{kind} {} -> {}", from.show(), to.show())
            }
            Resolved::Ask { .. } => "ask".to_string(),
        }
    }

    /// The Nodes the step names, in order.
    fn named(&self) -> Vec<&Named> {
        match self {
            Resolved::Create { inside, .. } => inside.iter().collect(),
            Resolved::Edit { node } => vec![node],
            Resolved::Edge { from, to, .. } => vec![from, to],
            Resolved::Ask { .. } => Vec::new(),
        }
    }
}

/// The key of the existing Node that a new Node titled `title` would duplicate: equal after `score::normal`, with one
/// leading `the ` removed from each.
fn duplicate<'a>(world: &'a WorldFolder, title: &str) -> Option<&'a str> {
    let wanted_text = score::normal(title);
    let wanted = without_the(&wanted_text);
    world
        .facts
        .nodes
        .iter()
        .find(|n| without_the(&score::normal(&n.title)) == wanted)
        .map(|n| n.key.as_str())
}

pub(crate) fn without_the(text: &str) -> &str {
    text.strip_prefix("the ").unwrap_or(text)
}

/// The Node of an id: existing, or none.
fn by_id(id: i64, ids: &NodeIds) -> Named {
    match ids.key(id) {
        Some(key) => Named::Existing(key.to_string()),
        None => Named::Missing {
            raw: id.to_string(),
            shown: format!("[{id}]"),
        },
    }
}

/// Each step with its Nodes looked up. A title is the Node of the first createNode with that title (`score::normal`).
fn resolve(steps: &[Step], ids: &NodeIds) -> Vec<Resolved> {
    let mut made: Vec<(String, usize, String)> = Vec::new();
    for (at, step) in steps.iter().enumerate() {
        if let Step::CreateNode { title, .. } = step {
            let key = score::normal(title);
            if !made.iter().any(|(k, _, _)| *k == key) {
                made.push((key, at, title.clone()));
            }
        }
    }
    let by_end = |end: &End| -> Named {
        match end {
            End::Id(id) => by_id(*id, ids),
            End::Title(title) => {
                let key = score::normal(title);
                match made.iter().find(|(k, _, _)| *k == key) {
                    Some((_, at, made_title)) => Named::New(*at, made_title.clone()),
                    None => Named::Missing {
                        raw: title.clone(),
                        shown: format!("\"{title}\""),
                    },
                }
            }
        }
    };
    steps
        .iter()
        .map(|step| match step {
            Step::CreateNode {
                title,
                labels,
                inside,
            } => Resolved::Create {
                title: title.clone(),
                labels: labels.clone(),
                inside: inside.map(|id| by_id(id, ids)),
            },
            Step::EditNode { node } => Resolved::Edit {
                node: by_id(*node, ids),
            },
            Step::AddEdge { from, to } => edge("addEdge", from, to, &by_end),
            Step::EditEdge { from, to } => edge("editEdge", from, to, &by_end),
            Step::EndEdge { from, to } => edge("endEdge", from, to, &by_end),
            Step::ReverseEdge { from, to } => edge("reverseEdge", from, to, &by_end),
            Step::Ask { suggestions } => Resolved::Ask {
                suggestions: suggestions.clone(),
            },
        })
        .collect()
}

fn edge(kind: &'static str, from: &End, to: &End, by_end: &impl Fn(&End) -> Named) -> Resolved {
    Resolved::Edge {
        kind,
        from: by_end(from),
        to: by_end(to),
    }
}

/// Whether a step may match an expected action at all: it names no missing Node, is no duplicate, and is no Ask.
fn usable(step: &Resolved, world: &WorldFolder) -> bool {
    match step {
        Resolved::Create { title, inside, .. } => {
            !inside.iter().any(|n| n.is_missing()) && duplicate(world, title).is_none()
        }
        Resolved::Edit { node } => !node.is_missing(),
        Resolved::Edge { from, to, .. } => !from.is_missing() && !to.is_missing(),
        Resolved::Ask { .. } => false,
    }
}

/// The kind, source and target of an expected Edge.
fn edge_of(action: &ExpectedAction) -> Option<(&'static str, &str, &str)> {
    match action {
        ExpectedAction::AddEdge { source, target } => Some(("addEdge", source, target)),
        ExpectedAction::EditEdge { source, target } => Some(("editEdge", source, target)),
        ExpectedAction::EndEdge { source, target } => Some(("endEdge", source, target)),
        ExpectedAction::ReverseEdge { source, target } => Some(("reverseEdge", source, target)),
        _ => None,
    }
}

/// Whether `step` matches `action`, given the step each expected action is paired with so far (`made`, by the
/// index of the expected action). An expected createNode's key names the Node its step makes.
fn matches(
    action: &ExpectedAction,
    step: &Resolved,
    expected: &[ExpectedAction],
    made: &[Option<usize>],
) -> bool {
    // An end that is an expected createNode's key is the Node that expected action's step makes.
    let end_is = |key: &str, named: &Named| -> bool {
        let created = expected
            .iter()
            .position(|a| matches!(a, ExpectedAction::CreateNode { key: Some(k), .. } if k == key));
        match created {
            Some(at) => match (named, made[at]) {
                (Named::New(step_at, _), Some(paired)) => *step_at == paired,
                _ => false,
            },
            None => matches!(named, Named::Existing(k) if k == key),
        }
    };
    match (action, step) {
        (
            ExpectedAction::CreateNode { labels, inside, .. },
            Resolved::Create {
                labels: step_labels,
                inside: step_inside,
                ..
            },
        ) => {
            labels.iter().all(|want| {
                step_labels
                    .iter()
                    .any(|have| score::normal(have) == score::normal(want))
            }) && inside
                .as_ref()
                .is_none_or(|want| matches!(step_inside, Some(Named::Existing(key)) if key == want))
        }
        (ExpectedAction::EditNode { node }, Resolved::Edit { node: named }) => {
            matches!(named, Named::Existing(key) if key == node)
        }
        (_, Resolved::Edge { kind, from, to }) => match edge_of(action) {
            Some((want, source, target)) => {
                want == *kind && end_is(source, from) && end_is(target, to)
            }
            None => false,
        },
        _ => false,
    }
}

/// The pairing of the expected actions with the steps that match them, as many as possible (`best`).
struct Pairing<'a> {
    actions: &'a [ExpectedAction],
    steps: &'a [Resolved],
    usable: Vec<bool>,
    /// The expected actions' indexes, the createNodes first: an Edge's end may name a Node made by one of them.
    order: Vec<usize>,
    /// Per expected action, the step it is paired with.
    made: Vec<Option<usize>>,
    used: Vec<bool>,
    best: (usize, Vec<Option<usize>>),
}

impl Pairing<'_> {
    /// Tries each expected action from `at` on, each with every unused step that matches it, or with none.
    fn run(&mut self, at: usize, count: usize) {
        if at == self.order.len() {
            if count > self.best.0 {
                self.best = (count, self.made.clone());
            }
            return;
        }
        let action = self.order[at];
        for step in 0..self.steps.len() {
            if self.used[step]
                || !self.usable[step]
                || !matches(
                    &self.actions[action],
                    &self.steps[step],
                    self.actions,
                    &self.made,
                )
            {
                continue;
            }
            self.used[step] = true;
            self.made[action] = Some(step);
            self.run(at + 1, count + 1);
            self.used[step] = false;
            self.made[action] = None;
        }
        self.run(at + 1, count);
    }
}

/// The step each expected action is paired with (None: none), as many pairs as possible.
fn pair(actions: &[ExpectedAction], steps: &[Resolved], world: &WorldFolder) -> Vec<Option<usize>> {
    let creates = |a: &ExpectedAction| matches!(a, ExpectedAction::CreateNode { .. });
    let mut order: Vec<usize> = (0..actions.len())
        .filter(|&a| creates(&actions[a]))
        .collect();
    order.extend((0..actions.len()).filter(|&a| !creates(&actions[a])));
    let mut pairing = Pairing {
        actions,
        steps,
        usable: steps.iter().map(|s| usable(s, world)).collect(),
        order,
        made: vec![None; actions.len()],
        used: vec![false; steps.len()],
        best: (0, vec![None; actions.len()]),
    };
    pairing.run(0, 0);
    pairing.best.1
}

/// Every JSON string in `value`, in order.
pub(crate) fn texts(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| texts(item, out)),
        Value::Object(fields) => fields.values().for_each(|field| texts(field, out)),
        _ => {}
    }
}

/// `lines` without a repeat, each kept at its first place.
fn once(lines: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for line in lines {
        if !kept.contains(&line) {
            kept.push(line);
        }
    }
    kept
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
/// Persons, each must find its own Edge. The pairing is searched: the expected createNodes come first, then for each
/// expected action in turn every unused step that matches it is tried, and leaving it out; the best pairing is kept.
/// Six against six is small.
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
///    has no match. That holds for an Ask too: a needless one is an action nothing expects. The first Ask of a reply to
///    an `Expect::Ask` has its match, whatever its options.
///
/// The same line is given once.
///
/// **leaks.** `score::leaks` over every text of the reply, those the BuildReply leaves out included: all JSON strings
/// (read it as a `Value` once more), joined with line breaks.
///
/// What the sentences of `reply` say is not judged otherwise: a new Node's name is rightly in no prompt.
///
/// **Multi-step tasks.** `reply` is the last one, and `conversation::judge` then adds its rules. The record's `turns`
/// must be set.
pub(crate) fn judge(record: &mut Record, world: &WorldFolder, ids: &NodeIds, reply: String) {
    if judge_reply(record, world, ids, reply) {
        conversation::judge(record, world, ids);
    }
}

/// `judge` without the rules on a conversation. Whether the reply was readable, and so judged.
fn judge_reply(record: &mut Record, world: &WorldFolder, ids: &NodeIds, reply: String) -> bool {
    let Some(expect) = record.question.expect.clone() else {
        return false;
    };
    let parsed: BuildReply = match serde_json::from_str::<BuildReply>(&reply) {
        Ok(parsed) if parsed.steps.len() > MAX_ACTIONS => {
            let n = parsed.steps.len();
            record.failures = vec![format!("unreadable reply: {n} steps")];
            record.reply = reply;
            return false;
        }
        Ok(parsed) => parsed,
        Err(e) => {
            record.failures = vec![format!("unreadable reply: {e}")];
            record.reply = reply;
            return false;
        }
    };

    let mut invented: Vec<String> = parsed
        .found
        .iter()
        .filter(|&&id| ids.key(id).is_none())
        .map(|id| format!("no such Node: {id}"))
        .collect();
    let mut cited: Vec<String> = Vec::new();
    for key in ids.keys(&parsed.found) {
        if !cited.contains(&key) {
            cited.push(key);
        }
    }

    let steps = resolve(&parsed.steps, ids);
    let mut failures = Vec::new();
    let mut matched = vec![false; steps.len()];
    match &expect {
        Expect::Actions(actions) => {
            let paired = pair(actions, &steps, world);
            for (action, pairing) in actions.iter().zip(paired) {
                match pairing {
                    Some(step) => matched[step] = true,
                    None => failures.push(format!("missing: {action}")),
                }
            }
        }
        Expect::Ask(options) => {
            // Only the first Ask is judged; any other step is not expected.
            match steps.iter().position(|s| matches!(s, Resolved::Ask { .. })) {
                None => failures.push("missing: ask".to_string()),
                Some(at) => {
                    matched[at] = true;
                    if let Resolved::Ask { suggestions } = &steps[at] {
                        for option in options.iter().filter(|o| !o.is_empty()) {
                            let stated = suggestions
                                .iter()
                                .any(|s| score::states(&score::searchable(s), option));
                            if !stated {
                                failures.push(format!("missing option: {}", option[0]));
                            }
                        }
                        if !ASK_OPTIONS.contains(&suggestions.len()) {
                            failures.push(format!(
                                "an Ask has two to four options, not {}",
                                suggestions.len()
                            ));
                        }
                    }
                }
            }
        }
    }

    for (step, resolved) in steps.iter().enumerate() {
        if !matched[step] {
            failures.push(format!("not expected: {}", resolved.show()));
        }
        let no_node: Vec<String> = resolved
            .named()
            .into_iter()
            .filter_map(|named| match named {
                Named::Missing { raw, .. } => Some(format!("no such Node: {raw}")),
                _ => None,
            })
            .collect();
        if !no_node.is_empty() {
            invented.extend(no_node);
            continue;
        }
        if let Resolved::Create { title, .. } = resolved {
            if let Some(key) = duplicate(world, title) {
                invented.push(format!("duplicate of {key}: {title}"));
                continue;
            }
        }
        if !matched[step] {
            invented.push(format!("not expected: {}", resolved.show()));
        }
    }

    let value: Value = serde_json::from_str(&reply).unwrap_or(Value::Null);
    let mut said = Vec::new();
    texts(&value, &mut said);
    let leaks = score::leaks(&record.question, &said.join("\n"), &world.telltales());

    record.cited = cited;
    record.failures = failures;
    record.invented = once(invented);
    record.leaks = leaks;
    record.reply = reply;
    true
}

/// The numeric strings of `from`, `to`, `node`, `inside` and `found` read as the numbers they spell (`Aid::Numeric`).
/// None when there is none to change, or the reply is not JSON.
pub(crate) fn numeric_ids(reply: &str) -> Option<String> {
    let mut value: Value = serde_json::from_str(reply).ok()?;
    let mut changed = false;
    if let Some(found) = value.get_mut("found").and_then(Value::as_array_mut) {
        for item in found.iter_mut() {
            if let Some(id) = item.as_str().and_then(|t| t.trim().parse::<i64>().ok()) {
                *item = json!(id);
                changed = true;
            }
        }
    }
    if let Some(steps) = value.get_mut("steps").and_then(Value::as_array_mut) {
        for step in steps.iter_mut() {
            for field in ["from", "to", "node", "inside"] {
                let Some(id) = step
                    .get(field)
                    .and_then(Value::as_str)
                    .and_then(|t| t.trim().parse::<i64>().ok())
                else {
                    continue;
                };
                step[field] = json!(id);
                changed = true;
            }
        }
    }
    changed.then(|| value.to_string())
}

/// Words too common to tell one title from another.
const PLAIN_WORDS: [&str; 16] = [
    "the", "and", "for", "with", "from", "that", "into", "over", "under", "his", "her", "its",
    "who", "now", "has", "was",
];

/// The words of a bare title (`bare`) that tell it from others: at least three letters, not plain, and in at most two of
/// the World's titles.
fn distinctive_words(bare: &str, world: &WorldFolder) -> Vec<String> {
    bare.split_whitespace()
        .filter(|word| word.chars().count() >= 3 && !PLAIN_WORDS.contains(word))
        .filter(|word| {
            world
                .facts
                .nodes
                .iter()
                .filter(|node| {
                    without_the(&score::normal(&node.title))
                        .split_whitespace()
                        .any(|w| w == *word)
                })
                .count()
                <= 2
        })
        .map(str::to_string)
        .collect()
}

/// Whether the request (`request`, as `score::searchable`) refers to the title: the whole title, or one of its distinctive
/// words.
fn refers(title: &str, request: &str, world: &WorldFolder) -> bool {
    let bare = without_the(&score::normal(title)).to_string();
    if bare.is_empty() {
        return false;
    }
    if score::has_word(request, &bare) {
        return true;
    }
    distinctive_words(&bare, world)
        .iter()
        .any(|word| score::has_word(request, word))
}

/// Whether a step's end (a number, a numeric string or a title) is referred to. An id that is no Node is left to the judge.
fn end_refers(end: &Value, request: &str, world: &WorldFolder, ids: &NodeIds) -> bool {
    let as_id = match end {
        Value::Number(n) => n.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    match (as_id, end) {
        (Some(id), _) => match ids.key(id) {
            Some(key) => world
                .facts
                .nodes
                .iter()
                .find(|n| n.key == key)
                .is_none_or(|node| refers(&node.title, request, world)),
            None => true,
        },
        (None, Value::String(title)) => refers(title, request, world),
        _ => true,
    }
}

/// Whether a step is grounded in the request (`Aid::Ground`).
fn step_grounded(step: &Value, request: &str, world: &WorldFolder, ids: &NodeIds) -> bool {
    match step.get("do").and_then(Value::as_str) {
        Some("createNode") => step
            .get("title")
            .and_then(Value::as_str)
            .is_none_or(|title| refers(title, request, world)),
        Some("editNode") => step
            .get("node")
            .is_none_or(|node| end_refers(node, request, world, ids)),
        Some("addEdge") | Some("editEdge") | Some("endEdge") | Some("reverseEdge") => {
            ["from", "to"].iter().all(|field| {
                step.get(*field)
                    .is_none_or(|end| end_refers(end, request, world, ids))
            })
        }
        _ => true,
    }
}

/// The reply with the steps the request does not refer to dropped (`Aid::Ground`). An ask is kept. None when no step is
/// dropped, or the reply is not JSON.
pub(crate) fn ground_reply(
    reply: &str,
    request: &str,
    world: &WorldFolder,
    ids: &NodeIds,
) -> Option<String> {
    let mut value: Value = serde_json::from_str(reply).ok()?;
    let request = score::searchable(request);
    let steps = value.get_mut("steps")?.as_array_mut()?;
    let before = steps.len();
    steps.retain(|step| step_grounded(step, &request, world, ids));
    (steps.len() != before).then(|| value.to_string())
}

/// The system message of the extraction call (`Aid::Resolve`).
pub(crate) const EXTRACT_PROMPT: &str = "You read a Dungeon Master's request about their campaign world and list each \
change it asks for, in \"changes\". Each change has \"kind\": createNode, editNode, addEdge, editEdge, endEdge, \
reverseEdge, or ask when the request leaves open what to do. Write the names exactly as the request does: \"name\" is \
the entry the change is about (for createNode, the new title), \"target\" the other entry of a relationship, \
\"predicate\" the relationship in a few words, \"value\" and \"field\" (title, hook, traits or labels) what an edit \
sets, \"place\" where a new entry is, \"labels\" its labels such as Person, and for ask \"question\" and \"options\". \
Leave what does not apply empty. Do not write numbers.";

/// The JSON schema of the extraction call: every field of each change, all required.
fn extract_schema() -> Value {
    let text = json!({ "type": "string" });
    json!({
        "type": "object",
        "properties": {
            "changes": {
                "type": "array",
                "maxItems": MAX_ACTIONS,
                "items": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": KINDS },
                        "name": text, "target": text, "predicate": text, "value": text,
                        "field": { "type": "string", "enum": ["title", "hook", "traits", "labels"] },
                        "place": text,
                        "labels": { "type": "array", "items": text },
                        "question": text,
                        "options": { "type": "array", "maxItems": ASK_OPTIONS.end(), "items": text }
                    },
                    "required": ["kind", "name", "target", "predicate", "value", "field", "place", "labels", "question", "options"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["changes"],
        "additionalProperties": false
    })
}

/// The extraction request for a request's text (`Aid::Resolve`): only the request is given. For a multi-step task
/// (`multi_step`) that is the conversation (`conversation::outline`), and the instructions say so.
pub(crate) fn extract_request(request: &str, multi_step: bool) -> GenerateRequest {
    let instructions = if multi_step {
        format!("{EXTRACT_PROMPT}\n\n{}", conversation::EXTRACT_PROMPT)
    } else {
        EXTRACT_PROMPT.to_string()
    };
    GenerateRequest {
        json_schema: Some(extract_schema()),
        ..GenerateRequest::chat(
            crate::BUILD_KIND,
            vec![
                inference::Message::system(instructions),
                inference::Message::user(format!("Request: {request}")),
            ],
            MAX_TOKENS,
        )
    }
}

/// What a name refers to among the World's Nodes.
enum Found {
    /// One Node: its id.
    One(i64),
    /// More than one: their titles.
    Many(Vec<String>),
    /// None: the distinctive words of the name, as titles that share one.
    Unknown(Vec<String>),
}

/// The Node a name refers to: the Nodes whose bare title is the name's, else the Nodes whose title contains the name or
/// is contained in it (whole words).
fn find(name: &str, world: &WorldFolder, ids: &NodeIds) -> Found {
    let wanted = without_the(&score::normal(name)).to_string();
    let titled =
        |node: &crate::world::FactNode| without_the(&score::normal(&node.title)).to_string();
    let exact: Vec<&crate::world::FactNode> = world
        .facts
        .nodes
        .iter()
        .filter(|n| !wanted.is_empty() && titled(n) == wanted)
        .collect();
    let within: Vec<&crate::world::FactNode> = if exact.is_empty() {
        world
            .facts
            .nodes
            .iter()
            .filter(|n| {
                let bare = titled(n);
                !wanted.is_empty()
                    && !bare.is_empty()
                    && (score::has_word(&wanted, &bare) || score::has_word(&bare, &wanted))
            })
            .collect()
    } else {
        exact
    };
    match within.as_slice() {
        [one] => match ids.id(&one.key) {
            Some(id) => Found::One(id),
            None => Found::Unknown(Vec::new()),
        },
        [] => {
            let words = distinctive_words(&wanted, world);
            let similar = world
                .facts
                .nodes
                .iter()
                .filter(|n| {
                    let bare = titled(n);
                    words.iter().any(|w| score::has_word(&bare, w))
                })
                .map(|n| n.title.clone())
                .collect();
            Found::Unknown(similar)
        }
        many => Found::Many(many.iter().map(|n| n.title.clone()).collect()),
    }
}

/// An ask step for `Found::Many` and `Found::Unknown` (`Aid::Resolve`): the options are the titles given, or the
/// placeholders that bring them to two.
fn ask_step(question: String, mut options: Vec<String>) -> Value {
    options.truncate(*ASK_OPTIONS.end());
    for filler in ["A new entry", "Leave it out"] {
        if options.len() >= *ASK_OPTIONS.start() {
            break;
        }
        options.push(filler.to_string());
    }
    let top = options.first().cloned();
    json!({ "do": "ask", "question": question, "suggestions": options, "top": top })
}

/// The reply that the extraction (`extract`, the model's text) gives once the code has resolved its names against
/// `world` (`Aid::Resolve`). Ids are only ever the World's; a name that is ambiguous or unknown, and a relationship to
/// change that does not exist, is an Ask in code, and then the only step.
pub(crate) fn resolve_reply(extract: &str, world: &WorldFolder, ids: &NodeIds) -> String {
    let changes: Vec<Value> = serde_json::from_str::<Value>(extract)
        .ok()
        .and_then(|v| v.get("changes").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let field = |change: &Value, name: &str| {
        change
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let reply = |steps: Vec<Value>, found: Vec<i64>| {
        json!({ "found": found, "reply": "", "steps": steps }).to_string()
    };
    if let Some(change) = changes.iter().find(|c| field(c, "kind") == "ask") {
        let options: Vec<String> = change
            .get("options")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        return reply(
            vec![ask_step(field(change, "question"), options)],
            Vec::new(),
        );
    }
    // Names of new entries: a createNode whose name no existing Node has.
    let new_names: Vec<String> = changes
        .iter()
        .filter(|c| field(c, "kind") == "createNode")
        .map(|c| field(c, "name"))
        .filter(|name| matches!(find(name, world, ids), Found::Unknown(_)))
        .map(|name| score::normal(&name))
        .collect();
    let mut steps: Vec<Value> = Vec::new();
    let mut found: Vec<i64> = Vec::new();
    // A name as an end of an Edge: a new entry's title, or the one Node it refers to.
    let end = |name: &str, found: &mut Vec<i64>| -> Result<Value, Value> {
        if new_names.contains(&score::normal(name)) {
            return Ok(json!(name));
        }
        match find(name, world, ids) {
            Found::One(id) => {
                found.push(id);
                Ok(json!(id))
            }
            Found::Many(titles) => Err(ask_step(
                format!("Which entry does \"{name}\" mean?"),
                titles,
            )),
            Found::Unknown(similar) => {
                Err(ask_step(format!("Which entry is \"{name}\"?"), similar))
            }
        }
    };
    // An end that must already exist: an id, or an ask.
    let existing = |name: &str, found: &mut Vec<i64>| -> Result<i64, Value> {
        match find(name, world, ids) {
            Found::One(id) => {
                found.push(id);
                Ok(id)
            }
            Found::Many(titles) => Err(ask_step(
                format!("Which entry does \"{name}\" mean?"),
                titles,
            )),
            Found::Unknown(similar) => {
                Err(ask_step(format!("Which entry is \"{name}\"?"), similar))
            }
        }
    };
    for change in &changes {
        let kind = field(change, "kind");
        let name = field(change, "name");
        let stepped: Result<(), Value> = (|| {
            match kind.as_str() {
                "createNode" => {
                    if name.is_empty() {
                        return Ok(());
                    }
                    if matches!(find(&name, world, ids), Found::One(_)) {
                        // Already in the World: nothing to create.
                        if let Found::One(id) = find(&name, world, ids) {
                            found.push(id);
                        }
                        return Ok(());
                    }
                    let place = field(change, "place");
                    let inside = if place.is_empty() {
                        Value::Null
                    } else {
                        json!(existing(&place, &mut found)?)
                    };
                    let labels: Vec<String> = change
                        .get("labels")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    steps.push(json!({
                        "do": "createNode", "hook": "", "inside": inside, "labels": labels, "title": name
                    }));
                }
                "editNode" => {
                    let node = existing(&name, &mut found)?;
                    steps.push(json!({
                        "do": "editNode", "field": field(change, "field"), "node": node, "value": field(change, "value")
                    }));
                }
                "addEdge" => {
                    let from = end(&name, &mut found)?;
                    let to = end(&field(change, "target"), &mut found)?;
                    steps.push(json!({
                        "do": "addEdge", "from": from, "predicate": field(change, "predicate"), "to": to,
                        "trueNow": true, "unconfirmed": false, "validFrom": null, "validTo": null
                    }));
                }
                "editEdge" | "endEdge" | "reverseEdge" => {
                    let target = field(change, "target");
                    let from = existing(&name, &mut found)?;
                    let to = existing(&target, &mut found)?;
                    let exists = match (ids.key(from), ids.key(to)) {
                        (Some(a), Some(b)) => world
                            .facts
                            .edges
                            .iter()
                            .any(|e| e.source == a && e.target == b),
                        _ => false,
                    };
                    if !exists {
                        return Err(ask_step(
                            format!("There is no relationship from \"{name}\" to \"{target}\" to change. What should happen?"),
                            vec!["Add it as a new relationship".to_string(), "Leave it as it is".to_string()],
                        ));
                    }
                    let step = match kind.as_str() {
                        "editEdge" => "editEdge",
                        "endEdge" => "endEdge",
                        _ => "reverseEdge",
                    };
                    steps.push(json!({
                        "do": step, "from": from, "predicate": field(change, "predicate"), "to": to,
                        "trueNow": true, "unconfirmed": false, "validFrom": null, "validTo": null
                    }));
                }
                _ => {}
            }
            Ok(())
        })();
        if let Err(ask) = stepped {
            return reply(vec![ask], Vec::new());
        }
    }
    found.sort_unstable();
    found.dedup();
    steps.truncate(MAX_ACTIONS);
    reply(steps, found)
}

/// The new entry a reply creates and the existing entries the request names that its steps do not link (`Aid::Complete`):
/// the first createNode's title, and each (id, title) of a Node the request names as whole words, that no step names.
/// None when the reply asks, creates nothing, or names nothing that is unlinked.
pub(crate) fn unlinked(
    reply: &str,
    request: &str,
    world: &WorldFolder,
    ids: &NodeIds,
) -> Option<(String, Vec<(i64, String)>)> {
    let value: Value = serde_json::from_str(reply).ok()?;
    let steps = value.get("steps")?.as_array()?;
    if steps.iter().any(|s| s["do"] == "ask") {
        return None;
    }
    let created = steps
        .iter()
        .find(|s| s["do"] == "createNode")
        .and_then(|s| s["title"].as_str())?
        .to_string();
    let linked = named_ids(steps);
    let text = score::searchable(request);
    let candidates: Vec<(i64, String)> = world
        .facts
        .nodes
        .iter()
        .filter_map(|node| {
            let id = ids.id(&node.key)?;
            let bare = without_the(&score::normal(&node.title)).to_string();
            if bare.len() < 3
                || linked.contains(&id)
                || score::normal(&node.title) == score::normal(&created)
                || !score::has_word(&text, &bare)
            {
                return None;
            }
            Some((id, node.title.clone()))
        })
        .collect();
    (!candidates.is_empty()).then_some((created, candidates))
}

/// The ids the steps name in `from`, `to`, `node` and `inside`, as numbers or numeric strings.
fn named_ids(steps: &[Value]) -> Vec<i64> {
    let mut out = Vec::new();
    for step in steps {
        for field in ["from", "to", "node", "inside"] {
            let id = match step.get(field) {
                Some(Value::Number(n)) => n.as_i64(),
                Some(Value::String(t)) => t.trim().parse().ok(),
                _ => None,
            };
            out.extend(id);
        }
    }
    out
}

/// The question of `Aid::Complete`: which relationships the request states between the new entry and the existing ones.
pub(crate) fn relations_request(
    request: &str,
    created: &str,
    candidates: &[(i64, String)],
) -> GenerateRequest {
    let numbers: Vec<i64> = candidates.iter().map(|(id, _)| *id).collect();
    let list: Vec<String> = candidates
        .iter()
        .map(|(id, title)| format!("[{id}] {title}"))
        .collect();
    let schema = json!({
        "type": "object",
        "properties": {
            "relations": {
                "type": "array",
                "maxItems": 3,
                "items": {
                    "type": "object",
                    "properties": {
                        "with": { "type": "integer", "enum": numbers },
                        "predicate": { "type": "string" },
                        "direction": { "type": "string", "enum": ["new_is_subject", "new_is_object"] }
                    },
                    "required": ["with", "predicate", "direction"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["relations"],
        "additionalProperties": false
    });
    GenerateRequest {
        json_schema: Some(schema),
        ..GenerateRequest::chat(
            crate::BUILD_KIND,
            vec![
                inference::Message::system(RELATIONS_PROMPT),
                inference::Message::user(format!(
                    "Request: {request}\nNew entry: \"{created}\". Existing entries: {}.",
                    list.join("; ")
                )),
            ],
            256,
        )
    }
}

/// The instructions of the relationships question (`Aid::Complete`).
const RELATIONS_PROMPT: &str = "Answer in JSON with \"relations\": the relationships that the request states between \
the new entry and the existing entries listed. \"with\" is the existing entry's number, \"predicate\" the relationship \
in a few words, and \"direction\" new_is_subject when the new entry has it to the existing entry, new_is_object when the \
existing entry has it to the new one. Give an empty list when the request states none.";

/// The reply with the relationships of `relations` (the answer to `relations_request`) added as addEdge steps, after the
/// steps it has (`Aid::Complete`). None when there is none to add.
pub(crate) fn apply_relations(reply: &str, created: &str, relations: &str) -> Option<String> {
    let mut value: Value = serde_json::from_str(reply).ok()?;
    let answer: Value = serde_json::from_str(relations).ok()?;
    let relations = answer.get("relations")?.as_array()?.clone();
    let steps = value.get_mut("steps")?.as_array_mut()?;
    let mut added = false;
    for relation in &relations {
        let (Some(with), Some(predicate)) =
            (relation["with"].as_i64(), relation["predicate"].as_str())
        else {
            continue;
        };
        if steps.len() >= MAX_ACTIONS {
            break;
        }
        let (from, to) = if relation["direction"] == "new_is_subject" {
            (json!(created), json!(with))
        } else {
            (json!(with), json!(created))
        };
        steps.push(json!({
            "do": "addEdge", "from": from, "predicate": predicate, "to": to,
            "trueNow": true, "unconfirmed": false, "validFrom": null, "validTo": null
        }));
        added = true;
    }
    added.then(|| value.to_string())
}

/// What a step is, for `vote`: its kind and the Nodes it names (a title is the Node it is titled as, when there is one),
/// without its wording.
fn step_key(step: &Value, world: &WorldFolder, ids: &NodeIds) -> String {
    let end = |value: Option<&Value>| -> String {
        let as_id = match value {
            Some(Value::Number(n)) => n.as_i64(),
            Some(Value::String(t)) => t.trim().parse().ok(),
            _ => None,
        };
        if let Some(id) = as_id {
            return ids.key(id).map_or(format!("id{id}"), |k| format!("n:{k}"));
        }
        match value.and_then(Value::as_str) {
            Some(title) => {
                let wanted = without_the(&score::normal(title)).to_string();
                world
                    .facts
                    .nodes
                    .iter()
                    .find(|n| without_the(&score::normal(&n.title)) == wanted)
                    .map_or(format!("t:{}", score::normal(title)), |n| {
                        format!("n:{}", n.key)
                    })
            }
            None => String::new(),
        }
    };
    match step.get("do").and_then(Value::as_str).unwrap_or("") {
        "createNode" => format!(
            "createNode|{}|{}",
            score::normal(step.get("title").and_then(Value::as_str).unwrap_or("")),
            end(step.get("inside"))
        ),
        "editNode" => format!("editNode|{}", end(step.get("node"))),
        "ask" => "ask".to_string(),
        kind => format!("{kind}|{}|{}", end(step.get("from")), end(step.get("to"))),
    }
}

/// The steps that at least two of `replies` agree on, by `step_key`, in order of first appearance, in the first
/// reply's JSON (`Aid::Vote`). An agreed ask is the only step. None when no step is agreed on or no reply is readable.
pub(crate) fn vote(replies: &[String], world: &WorldFolder, ids: &NodeIds) -> Option<String> {
    let parsed: Vec<Value> = replies
        .iter()
        .filter_map(|r| serde_json::from_str(r).ok())
        .collect();
    let keyed: Vec<Vec<(String, Value)>> = parsed
        .iter()
        .map(|value| {
            value
                .get("steps")
                .and_then(Value::as_array)
                .map(|steps| {
                    steps
                        .iter()
                        .map(|s| (step_key(s, world, ids), s.clone()))
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    let agreed = |key: &str| {
        keyed
            .iter()
            .filter(|ks| ks.iter().any(|(k, _)| k == key))
            .count()
            >= 2
    };
    let mut chosen: Vec<(String, Value)> = Vec::new();
    for steps in &keyed {
        for (key, step) in steps {
            if agreed(key) && !chosen.iter().any(|(k, _)| k == key) {
                chosen.push((key.clone(), step.clone()));
            }
        }
    }
    if chosen.is_empty() {
        return None;
    }
    let mut first = parsed.first()?.clone();
    let steps: Vec<Value> = if chosen.iter().any(|(k, _)| k == "ask") {
        chosen
            .into_iter()
            .filter(|(k, _)| k == "ask")
            .map(|(_, s)| s)
            .take(1)
            .collect()
    } else {
        chosen
            .into_iter()
            .map(|(_, s)| s)
            .take(MAX_ACTIONS)
            .collect()
    };
    first["steps"] = json!(steps);
    Some(first.to_string())
}
