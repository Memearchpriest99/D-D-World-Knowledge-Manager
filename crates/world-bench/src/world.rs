//! A World folder: `facts.json`, `questions.json`, and the World file generated from them through the engine.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use world_engine::{
    create_edge, create_label, create_node, create_world, list_labels, save_calendar, save_eras,
    set_edge_audiences, set_edge_certainty, set_edge_dates, set_edge_time_state, set_node_dates,
    set_node_labels, update_node, CalendarInput, Certainty, DateEntry, DatePrecision, EraInput,
    NodeContent, TimeState,
};

use crate::BenchError;

/// `facts.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facts {
    /// The World's name.
    pub name: String,
    /// The Calendar, in the engine's own shape. Without one the World has no dates.
    #[serde(default)]
    pub calendar: Option<CalendarInput>,
    /// The Eras in order, in the engine's own shape. The first has no `start`.
    #[serde(default)]
    pub eras: Vec<EraInput>,
    pub nodes: Vec<FactNode>,
    #[serde(default)]
    pub edges: Vec<FactEdge>,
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
    /// The DM Secrets.
    #[serde(default)]
    pub secrets: String,
    /// The in-world date. Needs the Label `Event` or `Period`, and a Calendar.
    #[serde(default)]
    pub start: Option<FactDate>,
    /// When a Period ended. None means it is ongoing.
    #[serde(default)]
    pub end: Option<FactDate>,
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
    /// The keys of the Audiences: the only Nodes that know this Edge. None means everyone knows it.
    #[serde(default)]
    pub audiences: Vec<String>,
}

fn current() -> TimeState {
    TimeState::Current
}

fn canon() -> Certainty {
    Certainty::Canon
}

/// One entry of `questions.json`, which is a list. The shape is ADR 0033's, plus `needs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// Whether DM Secrets are given to the model.
    #[serde(default)]
    pub secrets: bool,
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
    /// Listed wrong values (scored in a later ticket).
    #[serde(default)]
    pub forbidden: Vec<String>,
    #[serde(default = "yes")]
    pub answerable: bool,
}

fn yes() -> bool {
    true
}

impl Question {
    /// The keys of the Nodes needed to answer: `needs`, or `cite` without it.
    pub fn needed(&self) -> &[String] {
        self.needs.as_deref().unwrap_or(self.cite.as_slice())
    }
}

/// A World folder, read and checked.
pub(crate) struct WorldFolder {
    /// The folder's name.
    pub name: String,
    pub facts: Facts,
    pub questions: Vec<Question>,
}

/// Reads a World folder. Fails with BenchError::World on a duplicate Node key, and on a key in an Edge (its
/// `audiences` included), `cite` or `needs` that no Node has (naming the question id, or the Edge's Predicate, and the key).
pub(crate) fn load(folder: &Path) -> Result<WorldFolder, BenchError> {
    let name = folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let facts: Facts = read_json(&folder.join("facts.json"))?;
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
    for edge in &facts.edges {
        for key in [&edge.source, &edge.target]
            .into_iter()
            .chain(&edge.audiences)
        {
            if !keys.contains(key.as_str()) {
                return Err(BenchError::World(format!(
                    "{name}: the Edge {} from {} to {} names {key}, and no Node has that key",
                    edge.predicate, edge.source, edge.target
                )));
            }
        }
    }
    for question in &questions {
        for key in question.cite.iter().chain(question.needed()) {
            if !keys.contains(key.as_str()) {
                return Err(BenchError::World(format!(
                    "{name}: question {} names {key}, and no Node has that key",
                    question.id
                )));
            }
        }
    }

    Ok(WorldFolder {
        name,
        facts,
        questions,
    })
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, BenchError> {
    let text = fs::read_to_string(path).map_err(|e| BenchError::Io(path.to_path_buf(), e))?;
    serde_json::from_str(&text).map_err(|e| BenchError::Json(path.to_path_buf(), e))
}

/// Node keys and database ids, in file order.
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
}

/// Creates the World file at `path` from the facts, only through public engine commands. The Calendar comes first
/// and then the Eras, as every date needs them. Nodes are created in file order, then Edges in file order, so ids
/// (and so prompts) are the same on every run.
///
/// A date the engine refuses fails with BenchError::World, which names the Node's key, or the Edge's Predicate and
/// both its keys, and gives the engine's reason.
pub(crate) fn generate(facts: &Facts, path: &Path) -> Result<NodeIds, BenchError> {
    create_world(path, &facts.name)?;
    if let Some(calendar) = &facts.calendar {
        save_calendar(path, calendar.clone())?;
    }
    if !facts.eras.is_empty() {
        save_eras(path, facts.eras.clone())?;
    }
    let mut labels = list_labels(path)?;
    let mut ids = Vec::new();
    for node in &facts.nodes {
        let created = create_node(path, &node.title)?;
        let content = NodeContent {
            title: node.title.clone(),
            hook: node.hook.clone(),
            traits: node.traits.clone(),
            secrets: node.secrets.clone(),
        };
        update_node(path, created.id, content, None)?;
        if !node.labels.is_empty() {
            let mut label_ids = Vec::new();
            for name in &node.labels {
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
        if !edge.audiences.is_empty() {
            let audience_ids: Vec<i64> = edge
                .audiences
                .iter()
                .map(|key| lookup(key))
                .collect::<Result<_, _>>()?;
            set_edge_audiences(path, made.id, &audience_ids)?;
        }
    }
    Ok(ids)
}
