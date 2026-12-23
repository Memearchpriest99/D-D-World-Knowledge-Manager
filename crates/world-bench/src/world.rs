//! A World folder: `facts.json`, `questions.json`, and the World file generated from them through the engine.

use std::path::Path;

use serde::{Deserialize, Serialize};
use world_engine::{Certainty, TimeState};

use crate::BenchError;

/// `facts.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facts {
    /// The World's name.
    pub name: String,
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
        todo!()
    }
}

/// A World folder, read and checked.
pub(crate) struct WorldFolder {
    /// The folder's name.
    pub name: String,
    pub facts: Facts,
    pub questions: Vec<Question>,
}

/// Reads a World folder. Fails with BenchError::World on a duplicate Node key, and on a key in an Edge, `cite`
/// or `needs` that no Node has (naming the question id, or the Edge's Predicate, and the key).
pub(crate) fn load(folder: &Path) -> Result<WorldFolder, BenchError> {
    todo!()
}

/// Node keys and database ids, in file order.
pub(crate) struct NodeIds(pub Vec<(String, i64)>);

impl NodeIds {
    pub fn id(&self, key: &str) -> Option<i64> {
        todo!()
    }

    pub fn key(&self, id: i64) -> Option<&str> {
        todo!()
    }
}

/// Creates the World file at `path` from the facts, only through public engine commands. Nodes are created in
/// file order, then Edges in file order, so ids (and so prompts) are the same on every run.
pub(crate) fn generate(facts: &Facts, path: &Path) -> Result<NodeIds, BenchError> {
    todo!()
}
