//! A World folder: `facts.json`, `questions.json`, and the World file generated from them through the engine.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::de::{DeserializeOwned, Deserializer};
use serde::{Deserialize, Serialize};
use world_engine::{
    create_edge, create_label, create_node, create_world, list_labels, save_calendar, save_card,
    save_eras, set_edge_certainty, set_edge_dates, set_edge_known_by, set_edge_time_state,
    set_node_dates, set_node_known_by, set_node_labels, CalendarInput, CardContent, Certainty,
    DateEntry, DatePrecision, EraInput, KnownByContent, KnownByScope, SecretEntry, TimeState,
};

use crate::build::{Expect, ExpectedAction};
use crate::conversation::{DmAnswer, MultiStep};
use crate::BenchError;

/// `facts.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facts {
    /// The World's name.
    pub name: String,
    /// The size class: 300, 700 or 1500. Without one (a fixture World) the rules that depend on it are skipped.
    #[serde(default, rename = "sizeClass")]
    pub size_class: Option<SizeClass>,
    /// Whether this is the control: the 300-Node World padded to 1,500 and asked the same questions (ADR 0033).
    #[serde(default)]
    pub control: bool,
    /// The Calendar, in the engine's own shape. Without one the World has no dates.
    #[serde(default)]
    pub calendar: Option<CalendarInput>,
    /// The Eras in order, in the engine's own shape. The first has no `start`.
    #[serde(default)]
    pub eras: Vec<FactEra>,
    pub nodes: Vec<FactNode>,
    #[serde(default)]
    pub edges: Vec<FactEdge>,
}

/// About how many Nodes a World has, written in `facts.json` as the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "u32")]
pub(crate) enum SizeClass {
    Nodes300,
    Nodes700,
    Nodes1500,
}

impl SizeClass {
    /// The number `facts.json` writes, as in `Record::size_class`.
    pub fn nodes(self) -> u32 {
        match self {
            SizeClass::Nodes300 => 300,
            SizeClass::Nodes700 => 700,
            SizeClass::Nodes1500 => 1500,
        }
    }
}

impl TryFrom<u32> for SizeClass {
    type Error = String;

    fn try_from(nodes: u32) -> Result<Self, String> {
        match nodes {
            300 => Ok(SizeClass::Nodes300),
            700 => Ok(SizeClass::Nodes700),
            1500 => Ok(SizeClass::Nodes1500),
            _ => Err(format!("sizeClass is {nodes}, not 300, 700 or 1500")),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FactNode {
    /// How questions and Edges name this Node. Unique in the file; never shown to the model.
    pub key: String,
    pub title: String,
    /// Label names. One the World does not have is created. Without any, the engine's default Label stays.
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub hook: String,
    #[serde(default)]
    pub traits: Vec<String>,
    /// The secret text that nobody knows. A Node has this or `secret_list`, not both.
    #[serde(default)]
    pub secrets: String,
    /// The secrets, each with who knows it, in order.
    #[serde(default, rename = "secretList")]
    pub secret_list: Vec<FactSecret>,
    /// The spellings that gave the DM Secrets away. Read no more (ADR 0034: every question is asked with secrets on), but
    /// still accepted, so that an older `facts.json` loads.
    #[serde(default)]
    #[allow(dead_code)]
    pub telltales: Vec<String>,
    /// The in-world date. Needs the Label `Event` or `Period`, and a Calendar.
    #[serde(default)]
    pub start: Option<FactDate>,
    /// When a Period ended. None means it is ongoing.
    #[serde(default)]
    pub end: Option<FactDate>,
    /// Who knows the Node, as `FactKnownBy`. Without it, see `FactNode::who_knows`.
    #[serde(default, rename = "knownBy")]
    pub known_by: Option<FactKnownBy>,
}

/// One entry of `secretList`: a secret text and who knows it, as `FactKnownBy` reads it, or (the older form) the keys of
/// the Nodes that know it and are hiding it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FactSecret {
    pub text: String,
    #[serde(
        default = "FactKnownBy::nobody",
        rename = "knownBy",
        deserialize_with = "secret_known_by"
    )]
    pub known_by: FactKnownBy,
}

/// An Era in the engine's own shape, plus `telltales`.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct FactEra {
    #[serde(flatten)]
    pub era: EraInput,
    /// The spellings that gave its `dmSecret` away, as `FactNode::telltales`. Accepted, and not read.
    #[serde(default)]
    #[allow(dead_code)]
    pub telltales: Vec<String>,
}

/// An in-world date. What is given sets its precision: a day, else a month, else a year.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FactDate {
    /// The Calendar's one continuous count, not an Era's. None means the year is unknown.
    #[serde(default)]
    pub year: Option<i64>,
    /// The month's name.
    #[serde(default)]
    pub month: Option<String>,
    #[serde(default)]
    pub day: Option<u32>,
    #[serde(default)]
    pub about: bool,
}

impl FactDate {
    /// The date as the engine takes it: `DateEntry::Named` with a month, `DateEntry::Exact` without one (a day
    /// without a month is passed on, so that the engine refuses it).
    fn entry(&self) -> DateEntry {
        let precision = if self.day.is_some() {
            DatePrecision::Day
        } else if self.month.is_some() {
            DatePrecision::Month
        } else {
            DatePrecision::Year
        };
        match &self.month {
            Some(month_name) => DateEntry::Named {
                year: self.year,
                month_name: month_name.clone(),
                day: self.day,
                precision,
                about: self.about,
            },
            None => DateEntry::Exact {
                year: self.year,
                month: None,
                day: self.day,
                precision,
                about: self.about,
            },
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FactEdge {
    pub source: String,
    pub target: String,
    pub predicate: String,
    /// A containment Edge reads "source located in target".
    #[serde(default)]
    pub containment: bool,
    #[serde(default = "current")]
    pub time: TimeState,
    #[serde(default = "canon")]
    pub certainty: Certainty,
    #[serde(default)]
    pub since: Option<FactDate>,
    #[serde(default)]
    pub until: Option<FactDate>,
    /// The older form of `knownBy`: the keys of the Nodes that know this Edge, which is Little known (not hidden). Without
    /// it, and without `knownBy`, everyone knows the Edge. Not both.
    #[serde(default)]
    pub audiences: Vec<String>,
    /// Who knows the Edge. Without it, see `FactEdge::who_knows`.
    #[serde(default, rename = "knownBy")]
    pub known_by: Option<FactKnownBy>,
}

fn current() -> TimeState {
    TimeState::Current
}

fn canon() -> Certainty {
    Certainty::Canon
}

/// One entry of `questions.json`, which is a list: a question, or a building task when it has `expect`. The shape is
/// ADR 0033's, plus `needs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: String,
    /// The question type of ADR 0033, by one of these names: `direct`, `relationship`, `chain`, `time`, `list`
    /// (lists and counts), `rumor`, `secret` (secrets and Audiences), `unanswerable` (or a false premise) and
    /// `membership` (mixed membership). A building task is `building`, and a multi-step one
    /// `building-asks` or `building-follow-ups`. `check` refuses any other.
    #[serde(rename = "type")]
    pub kind: String,
    /// `Some(false)`: the question was written for secrets off. Every question is asked with secrets on now (ADR 0034),
    /// and a `secret` question marked so is skipped (`Question::skipped`). None is the usual.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secrets: Option<bool>,
    #[serde(rename = "question")]
    pub text: String,
    /// The required facts, each as its accepted spellings.
    #[serde(default)]
    pub facts: Vec<Vec<String>>,
    /// The keys of the Nodes a correct reply cites.
    #[serde(default)]
    pub cite: Vec<String>,
    /// The keys of the Nodes needed to answer. None means `cite`; read it through `needed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Vec<String>>,
    /// Listed wrong values: one of them in a reply is invented content.
    #[serde(default)]
    pub forbidden: Vec<String>,
    #[serde(default = "yes")]
    pub answerable: bool,
    /// What a correct reply does. Only a building task has it, in place of `facts`, `forbidden` and `answerable`; `text`
    /// is then the DM's request, and `cite` only says which Nodes are needed. Building tasks are asked in Facts supplied
    /// and Full alone, and scored and judged apart (`Report::building`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
    /// Only in a `building-asks` task: what the DM answers when asked. `text` leaves it out, and `expect` is what is
    /// wanted once it is known.
    #[serde(default, rename = "dmKnows", skip_serializing_if = "Option::is_none")]
    pub dm_knows: Option<Vec<DmAnswer>>,
    /// Only in a `building-follow-ups` task: what the DM says after the first message (`text`), in order. `expect` is
    /// what is wanted after the last.
    #[serde(default, rename = "followUps", skip_serializing_if = "Option::is_none")]
    pub follow_ups: Option<Vec<String>>,
}

fn yes() -> bool {
    true
}

impl Question {
    /// Whether the question is skipped: a `secret` question marked as asked with secrets off, which no run does any
    /// more (ADR 0034). Any other question marked so is asked with secrets on.
    pub fn skipped(&self) -> bool {
        self.kind == "secret" && self.secrets == Some(false)
    }

    /// The keys of the Nodes needed to answer: `needs`, or `cite` without it.
    pub fn needed(&self) -> &[String] {
        self.needs.as_deref().unwrap_or(self.cite.as_slice())
    }

    /// Which kind of multi-step building task this is. None for a question and a single-message task.
    pub fn multi_step(&self) -> Option<MultiStep> {
        self.expect.as_ref()?;
        match (&self.dm_knows, &self.follow_ups) {
            (Some(_), _) => Some(MultiStep::Asks),
            (None, Some(_)) => Some(MultiStep::FollowUps),
            (None, None) => None,
        }
    }
}

/// Who knows a Node, a secret or an Edge, as `knownBy` gives it in `facts.json`: a scope, whether the knowers are hiding
/// it, and their keys. Knowers may come later in the file. `beingHidden` is false and `knowers` empty when left out.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FactKnownBy {
    pub scope: KnownByScope,
    #[serde(default, rename = "beingHidden")]
    pub being_hidden: bool,
    #[serde(default)]
    pub knowers: Vec<String>,
}

impl FactKnownBy {
    fn everyone() -> Self {
        Self {
            scope: KnownByScope::Everyone,
            being_hidden: false,
            knowers: Vec::new(),
        }
    }

    fn nobody() -> Self {
        Self {
            scope: KnownByScope::Nobody,
            being_hidden: false,
            knowers: Vec::new(),
        }
    }

    fn only(knowers: Vec<String>, being_hidden: bool) -> Self {
        Self {
            scope: KnownByScope::Some,
            being_hidden,
            knowers,
        }
    }

    /// What the engine is asked to store. A knower `known` does not give is left out, and with none left nobody knows.
    fn content(&self, known: impl Fn(&str) -> Option<i64>) -> KnownByContent {
        let knower_ids: Vec<i64> = self
            .knowers
            .iter()
            .filter_map(|key| known(key.as_str()))
            .collect();
        match self.scope {
            KnownByScope::Some if knower_ids.is_empty() => KnownByContent {
                scope: KnownByScope::Nobody,
                being_hidden: false,
                knower_ids,
            },
            KnownByScope::Some => KnownByContent {
                scope: KnownByScope::Some,
                being_hidden: self.being_hidden,
                knower_ids,
            },
            scope => KnownByContent {
                scope,
                being_hidden: false,
                knower_ids: Vec::new(),
            },
        }
    }

    /// The problems of this Known by, as `check` reports them. `place` names the Node, secret or Edge (`the Node corvin`,
    /// `the Node corvin's secret 2`, `the Edge employs from corvin to silas`). One reason per unknown key, in list order.
    fn problems(&self, place: &str, keys: &HashSet<&str>) -> Vec<String> {
        if self.scope == KnownByScope::Some && self.knowers.is_empty() {
            return vec![format!("{place} has the scope some and no knowers")];
        }
        let mut problems = Vec::new();
        if self.being_hidden && self.scope != KnownByScope::Some {
            problems.push(format!(
                "{place} is being hidden, and its scope is not some"
            ));
        }
        if self.scope != KnownByScope::Some && !self.knowers.is_empty() {
            problems.push(format!("{place} names knowers, and its scope is not some"));
        }
        let mut seen = HashSet::new();
        for knower in &self.knowers {
            if !keys.contains(knower.as_str()) && seen.insert(knower.as_str()) {
                problems.push(format!("{place} names {knower}, and no Node has that key"));
            }
        }
        problems
    }
}

/// Reads a secret's `knownBy`. A list of keys is the older form: its Nodes are hiding the secret, and an empty list is
/// nobody. Anything else is a `FactKnownBy`, and its error names the field that is wrong. Not an untagged enum, whose
/// error does not name the field.
fn secret_known_by<'de, D: Deserializer<'de>>(deserializer: D) -> Result<FactKnownBy, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.is_array() {
        let knowers: Vec<String> =
            serde_json::from_value(value).map_err(serde::de::Error::custom)?;
        return Ok(if knowers.is_empty() {
            FactKnownBy::nobody()
        } else {
            FactKnownBy::only(knowers, true)
        });
    }
    serde_json::from_value(value).map_err(serde::de::Error::custom)
}

/// Whether a Label is the older `Secret`, which the rules of the upgrade to schema 19 take off (in any case).
fn is_secret_label(label: &str) -> bool {
    label.eq_ignore_ascii_case("Secret")
}

impl FactNode {
    /// Who knows the Node: its own `knownBy`; else Nobody when it has the older Label `Secret`; else Everyone.
    fn who_knows(&self) -> FactKnownBy {
        if let Some(known) = &self.known_by {
            return known.clone();
        }
        if self.labels.iter().any(|label| is_secret_label(label)) {
            FactKnownBy::nobody()
        } else {
            FactKnownBy::everyone()
        }
    }

    /// The Labels to give the Node. The older Label `Secret` is taken off, unless the Node has a `knownBy` of its own,
    /// where it is an ordinary Label.
    fn kept_labels(&self) -> Vec<&str> {
        let keeps_secret = self.known_by.is_some();
        self.labels
            .iter()
            .map(String::as_str)
            .filter(|label| keeps_secret || !is_secret_label(label))
            .collect()
    }
}

impl FactEdge {
    /// Who knows the Edge: its own `knownBy`; else the older `audiences`, which are Little known (not hidden); else
    /// Everyone.
    fn who_knows(&self) -> FactKnownBy {
        if let Some(known) = &self.known_by {
            return known.clone();
        }
        if self.audiences.is_empty() {
            FactKnownBy::everyone()
        } else {
            FactKnownBy::only(self.audiences.clone(), false)
        }
    }
}

/// A World folder, read and checked.
pub(crate) struct WorldFolder {
    /// The folder's name.
    pub name: String,
    /// As `Record::facts_hash`.
    pub facts_hash: String,
    pub facts: Facts,
    pub questions: Vec<Question>,
    /// Each problem of a Known by, as `FactKnownBy::problems` gives it, in the order `check` reports them. A World with
    /// one is not loaded, and `check` reports it.
    pub known_by_problems: Vec<String>,
    /// How many questions were skipped (`Question::skipped`), and so are not in `questions`.
    pub skipped: usize,
}

impl WorldFolder {
    /// The places in `questions` of each one whose id an earlier question has.
    pub fn repeated_ids(&self) -> Vec<usize> {
        let mut seen = HashSet::new();
        self.questions
            .iter()
            .enumerate()
            .filter(|(_, q)| !seen.insert(q.id.as_str()))
            .map(|(place, _)| place)
            .collect()
    }

    /// The keys in the question's `cite`, `needs` and `expect` (in that order) that no Node has, each once. In `expect`,
    /// a `source` or `target` of an addEdge may also be the `key` of a createNode of the same list, and such a `key`
    /// itself is no Node's.
    pub fn unknown_keys<'a>(&self, question: &'a Question) -> Vec<&'a str> {
        let mut keys: Vec<&'a str> = question
            .cite
            .iter()
            .chain(question.needed())
            .map(String::as_str)
            .collect();
        if let Some(Expect::Actions(actions)) = &question.expect {
            keys.extend(expect_keys(actions));
        }
        let mut unknown: Vec<&'a str> = Vec::new();
        for key in keys {
            let known = self.facts.nodes.iter().any(|n| n.key == key);
            if !known && !unknown.contains(&key) {
                unknown.push(key);
            }
        }
        unknown
    }
}

/// The keys a building task's actions name that must be Nodes, in the order of `actions`: `inside`, `node`, and the ends
/// of the Edges. An addEdge's end may instead be the `key` of a createNode of the same list, which is no Node's yet.
pub(crate) fn expect_keys(actions: &[ExpectedAction]) -> Vec<&str> {
    let created: Vec<&str> = actions
        .iter()
        .filter_map(|action| match action {
            ExpectedAction::CreateNode { key, .. } => key.as_deref(),
            _ => None,
        })
        .collect();
    let mut keys = Vec::new();
    for action in actions {
        match action {
            ExpectedAction::CreateNode { inside, .. } => keys.extend(inside.as_deref()),
            ExpectedAction::EditNode { node } => keys.push(node.as_str()),
            ExpectedAction::AddEdge { source, target } => {
                for end in [source, target] {
                    if !created.contains(&end.as_str()) {
                        keys.push(end.as_str());
                    }
                }
            }
            ExpectedAction::EditEdge { source, target }
            | ExpectedAction::EndEdge { source, target }
            | ExpectedAction::ReverseEdge { source, target } => {
                keys.push(source.as_str());
                keys.push(target.as_str());
            }
        }
    }
    keys
}

/// Loads every folder of a run, as `load` does. Fails with BenchError::World too when two folders have the same name
/// (naming it): a record names its World by that.
pub(crate) fn load_all(folders: &[PathBuf]) -> Result<Vec<WorldFolder>, BenchError> {
    let mut names = HashSet::new();
    for folder in folders {
        let name = folder_name(folder)?;
        if !names.insert(name.clone()) {
            return Err(BenchError::World(format!(
                "two folders are named {name}, and a record names its World by that"
            )));
        }
    }
    folders.iter().map(|folder| load(folder)).collect()
}

/// Reads a World folder, as `read` does. Fails with BenchError::World too on a key in `cite`, `needs` or `expect` that no
/// Node has (naming the question id and the key), and on two questions with one id (naming it): a record names its
/// question by that, so a run could not be continued.
pub(crate) fn load(folder: &Path) -> Result<WorldFolder, BenchError> {
    let mut world = read(folder)?;
    if let Some(reason) = world.known_by_problems.first() {
        return Err(BenchError::World(format!("{}: {reason}", world.name)));
    }
    if let Some(&place) = world.repeated_ids().first() {
        let question = &world.questions[place];
        return Err(BenchError::World(format!(
            "{}: two questions have the id {}",
            world.name, question.id
        )));
    }
    for question in &world.questions {
        if let Some(key) = world.unknown_keys(question).first() {
            return Err(BenchError::World(format!(
                "{}: question {} names {key}, and no Node has that key",
                world.name, question.id
            )));
        }
    }
    // Checked above, so that a skipped question is still validated. Not asked, and not counted in the run.
    let before = world.questions.len();
    world.questions.retain(|q| !q.skipped());
    world.skipped = before - world.questions.len();
    Ok(world)
}

/// Reads a World folder without checking its questions. Fails with BenchError::World on a duplicate Node key, a blank or
/// repeated secret, an Edge with both `audiences` and `knownBy`, and an Edge end that no Node has (naming the Edge's
/// Predicate and the key). Problems of a Known by are kept for `check` and `load` to report.
pub(crate) fn read(folder: &Path) -> Result<WorldFolder, BenchError> {
    let name = folder_name(folder)?;
    let facts_path = folder.join("facts.json");
    let facts_text =
        fs::read_to_string(&facts_path).map_err(|e| BenchError::Io(facts_path.clone(), e))?;
    let facts: Facts =
        serde_json::from_str(&facts_text).map_err(|e| BenchError::Json(facts_path, e))?;
    let facts_hash = diagnostics::hash_text(&facts_text);
    let questions: Vec<Question> = read_json(&folder.join("questions.json"))?;

    let mut keys = HashSet::new();
    for node in &facts.nodes {
        if !keys.insert(node.key.as_str()) {
            return Err(BenchError::World(format!(
                "{name}: two Nodes have the key {}",
                node.key
            )));
        }
    }
    let mut known_by_problems = Vec::new();
    for node in &facts.nodes {
        if !node.secrets.trim().is_empty() && !node.secret_list.is_empty() {
            return Err(BenchError::World(format!(
                "{name}: the Node {} has both secrets and secretList; use one of them",
                node.key
            )));
        }
        known_by_problems.extend(
            node.who_knows()
                .problems(&format!("the Node {}", node.key), &keys),
        );
        for (place, secret) in node.secret_list.iter().enumerate() {
            let number = place + 1;
            if secret.text.trim().is_empty() {
                return Err(BenchError::World(format!(
                    "{name}: the Node {}'s secret {number} is blank",
                    node.key
                )));
            }
            let mut seen = HashSet::new();
            for knower in &secret.known_by.knowers {
                if !seen.insert(knower.as_str()) {
                    return Err(BenchError::World(format!(
                        "{name}: the Node {}'s secret {number} names {knower} twice",
                        node.key
                    )));
                }
            }
            known_by_problems.extend(
                secret
                    .known_by
                    .problems(&format!("the Node {}'s secret {number}", node.key), &keys),
            );
        }
    }
    for edge in &facts.edges {
        let place = format!(
            "the Edge {} from {} to {}",
            edge.predicate, edge.source, edge.target
        );
        for key in [&edge.source, &edge.target] {
            if !keys.contains(key.as_str()) {
                return Err(BenchError::World(format!(
                    "{name}: {place} names {key}, and no Node has that key"
                )));
            }
        }
        if edge.known_by.is_some() && !edge.audiences.is_empty() {
            return Err(BenchError::World(format!(
                "{name}: {place} has both audiences and knownBy; use one of them"
            )));
        }
        known_by_problems.extend(edge.who_knows().problems(&place, &keys));
    }

    Ok(WorldFolder {
        name,
        facts_hash,
        facts,
        questions,
        known_by_problems,
        skipped: 0,
    })
}

/// The name of a World folder: its final name once canonicalized, so `case/..` is named after the folder it leads to.
/// A folder with no final name (a root, say) is refused, since its World file would be named after the whole path.
fn folder_name(folder: &Path) -> Result<String, BenchError> {
    let canonical =
        fs::canonicalize(folder).map_err(|e| BenchError::Io(folder.to_path_buf(), e))?;
    canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| {
            BenchError::World(format!(
                "{} has no final folder name to name its World by; give the World's own folder",
                folder.display()
            ))
        })
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, BenchError> {
    let text = fs::read_to_string(path).map_err(|e| BenchError::Io(path.to_path_buf(), e))?;
    serde_json::from_str(&text).map_err(|e| BenchError::Json(path.to_path_buf(), e))
}

/// Node keys and database ids, in file order.
#[derive(Clone)]
pub(crate) struct NodeIds(pub Vec<(String, i64)>);

impl NodeIds {
    pub fn id(&self, key: &str) -> Option<i64> {
        self.0
            .iter()
            .find(|(k, _)| k.as_str() == key)
            .map(|(_, id)| *id)
    }

    pub fn key(&self, id: i64) -> Option<&str> {
        self.0
            .iter()
            .find(|(_, i)| *i == id)
            .map(|(k, _)| k.as_str())
    }

    /// The keys of these ids, in order. An id that is not here is left out.
    pub fn keys(&self, ids: &[i64]) -> Vec<String> {
        ids.iter()
            .filter_map(|&id| self.key(id))
            .map(str::to_string)
            .collect()
    }
}

/// A World file already built by this process: its bytes and its Nodes' ids.
type Built = Option<(Arc<Vec<u8>>, NodeIds)>;

/// What this process has built, by the hash of the facts. Building one waits for the disk after every engine command,
/// and the same World is asked for again and again (by a sweep, and by most tests).
static BUILT: Mutex<BTreeMap<String, Arc<Mutex<Built>>>> = Mutex::new(BTreeMap::new());

/// Writes the World file of this folder's facts at `path`, which must not exist yet. It is built once per process and
/// copied after that. A build that fails is not kept.
pub(crate) fn generate(world: &WorldFolder, path: &Path) -> Result<NodeIds, BenchError> {
    let slot = BUILT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(world.facts_hash.clone())
        .or_default()
        .clone();
    // One lock for each World, so that two askers do not both build it.
    let mut built = slot.lock().unwrap_or_else(PoisonError::into_inner);
    let io_error = |e| BenchError::Io(path.to_path_buf(), e);
    if let Some((bytes, ids)) = built.as_ref() {
        File::create_new(path)
            .and_then(|mut file| file.write_all(bytes))
            .map_err(io_error)?;
        return Ok(ids.clone());
    }
    let cached = cache_folder().map(|folder| {
        let stem = &world.facts_hash;
        (
            folder.join(format!("{stem}.world")),
            folder.join(format!("{stem}.json")),
        )
    });
    if let Some((file, names)) = &cached {
        if let (Ok(bytes), Ok(text)) = (fs::read(file), fs::read_to_string(names)) {
            if let Ok(ids) = serde_json::from_str::<Vec<(String, i64)>>(&text) {
                let ids = NodeIds(ids);
                File::create_new(path)
                    .and_then(|mut file| file.write_all(&bytes))
                    .map_err(io_error)?;
                *built = Some((Arc::new(bytes), ids.clone()));
                return Ok(ids);
            }
        }
    }
    let ids = build(&world.facts, path)?;
    let bytes = fs::read(path).map_err(io_error)?;
    if let Some((file, names)) = &cached {
        // The names go last: a World without them is not read, so a stop in between leaves nothing half made.
        let text = serde_json::to_string(&ids.0).expect("ids are plain JSON");
        fs::write(file, &bytes).map_err(|e| BenchError::Io(file.clone(), e))?;
        fs::write(names, text).map_err(|e| BenchError::Io(names.clone(), e))?;
    }
    *built = Some((Arc::new(bytes), ids.clone()));
    Ok(ids)
}

/// A facts Node's card as the engine takes it: its title, hook, traits, and its secrets each with its Known by. The
/// knowers of a secret are the ids `known` gives, and a key it does not give is left out. A single `secrets` text is one
/// secret that nobody knows, and a blank one is none.
fn card_content(node: &FactNode, known: impl Fn(&str) -> Option<i64>) -> CardContent {
    let secrets = if !node.secrets.trim().is_empty() {
        vec![SecretEntry {
            id: None,
            text: node.secrets.clone(),
            known_by: FactKnownBy::nobody().content(&known),
        }]
    } else {
        node.secret_list
            .iter()
            .map(|secret| SecretEntry {
                id: None,
                text: secret.text.clone(),
                known_by: secret.known_by.content(&known),
            })
            .collect()
    };
    CardContent {
        title: node.title.clone(),
        hook: node.hook.clone(),
        traits: node.traits.clone(),
        secrets,
    }
}

/// Where built Worlds are kept between processes: the existing folder that WORLD_BENCH_CACHE names, or nowhere. They
/// are found by the hash of their facts only, so empty the folder after a change to the engine or to how facts become a
/// World.
fn cache_folder() -> Option<PathBuf> {
    std::env::var_os("WORLD_BENCH_CACHE")
        .map(PathBuf::from)
        .filter(|folder| folder.is_dir())
}

/// Creates the World file at `path` from the facts, only through public engine commands. The Calendar comes first
/// and then the Eras, as every date needs them. Nodes are created in file order, then Edges in file order, so ids
/// (and so prompts) are the same on every run.
///
/// A date the engine refuses fails with BenchError::World, which names the Node's key, or the Edge's Predicate and
/// both its keys, and gives the engine's reason.
fn build(facts: &Facts, path: &Path) -> Result<NodeIds, BenchError> {
    create_world(path, &facts.name)?;
    if let Some(calendar) = &facts.calendar {
        save_calendar(path, calendar.clone())?;
    }
    if !facts.eras.is_empty() {
        save_eras(path, facts.eras.iter().map(|e| e.era.clone()).collect())?;
    }
    let mut labels = list_labels(path)?;
    let mut ids = Vec::new();
    for node in &facts.nodes {
        let created = create_node(path, &node.title)?;
        // Knowers may be Nodes that come later in the file, so the secrets are saved again once every Node exists.
        save_card(path, created.id, card_content(node, |_| None), None)?;
        let kept = node.kept_labels();
        if !kept.is_empty() {
            let mut label_ids = Vec::new();
            for name in kept {
                let found = labels
                    .iter()
                    .find(|l| l.name.eq_ignore_ascii_case(name))
                    .map(|l| l.id);
                let id = match found {
                    Some(id) => id,
                    None => {
                        let made = create_label(path, name)?;
                        let id = made.id;
                        labels.push(made);
                        id
                    }
                };
                label_ids.push(id);
            }
            set_node_labels(path, created.id, &label_ids)?;
        }
        if node.start.is_some() || node.end.is_some() {
            set_node_dates(
                path,
                created.id,
                node.start.as_ref().map(FactDate::entry),
                node.end.as_ref().map(FactDate::entry),
            )
            .map_err(|e| BenchError::World(format!("the Node {}: {e}", node.key)))?;
        }
        ids.push((node.key.clone(), created.id));
    }

    let ids = NodeIds(ids);
    for node in &facts.nodes {
        let id = ids
            .id(&node.key)
            .ok_or_else(|| BenchError::World(format!("no Node has the key {}", node.key)))?;
        if node
            .secret_list
            .iter()
            .any(|s| !s.known_by.knowers.is_empty())
        {
            save_card(path, id, card_content(node, |key| ids.id(key)), None)?;
        }
        let who = node.who_knows();
        if who.scope != KnownByScope::Everyone {
            set_node_known_by(path, id, who.content(|key| ids.id(key)))?;
        }
    }
    let lookup = |key: &str| {
        ids.id(key)
            .ok_or_else(|| BenchError::World(format!("no Node has the key {key}")))
    };
    for edge in &facts.edges {
        let made = create_edge(
            path,
            lookup(&edge.source)?,
            lookup(&edge.target)?,
            &edge.predicate,
            edge.containment,
        )?;
        if edge.time == TimeState::Past {
            set_edge_time_state(path, made.id, TimeState::Past)?;
        }
        if edge.certainty == Certainty::Rumor {
            set_edge_certainty(path, made.id, Certainty::Rumor)?;
        }
        if edge.since.is_some() || edge.until.is_some() {
            set_edge_dates(
                path,
                made.id,
                edge.since.as_ref().map(FactDate::entry),
                edge.until.as_ref().map(FactDate::entry),
            )
            .map_err(|e| {
                BenchError::World(format!(
                    "the Edge {} from {} to {}: {e}",
                    edge.predicate, edge.source, edge.target
                ))
            })?;
        }
        let who = edge.who_knows();
        if who.scope != KnownByScope::Everyone {
            set_edge_known_by(path, made.id, who.content(|key| ids.id(key)))?;
        }
    }
    Ok(ids)
}
