//! Onboarding Proposals (ADR 0009, 0014). The model proposes Nodes; the DM accepts, edits or sends them
//! back. Accepting one is an ordinary writing command on the shared write path, so it is one undo step
//! (ADR 0020). The compact graph summary is what the onboarding harness tells the model about content the
//! DM has already accepted; it takes a Node subset so a later re-run of onboarding can summarise part of
//! a World.

use std::collections::HashSet;
use std::io;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::undo::write_world;
use super::{
    classify, connect, load_edge, load_node, load_nodes, normalize, require_no_containment_loop,
    validate_label_name, validate_predicate, Certainty, Edge, EngineError, Node, NodeContent,
    TimeState,
};

/// One Node the model proposes, as the DM may also edit it before accepting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeProposal {
    pub title: String,
    /// A Label name. Matched to the catalogue ignoring case; a new name becomes a new Label on accept.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub hook: String,
    #[serde(default)]
    pub traits: Vec<String>,
    /// Edges from the proposed Node to Nodes already in the World, named by title.
    #[serde(default)]
    pub links: Vec<ProposedLink>,
}

/// An Edge from a proposed Node to another Node, named by its title.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedLink {
    pub predicate: String,
    pub target: String,
    /// True for a hierarchy link: the proposed Node is located in the target.
    #[serde(default)]
    pub containment: bool,
}

impl NodeProposal {
    /// The JSON schema of one proposal, for constrained decoding.
    pub fn json_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "label": { "type": "string" },
                "hook": { "type": "string" },
                "traits": { "type": "array", "items": { "type": "string" } },
                "links": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "predicate": { "type": "string" },
                            "target": { "type": "string" },
                            "containment": { "type": "boolean" }
                        },
                        "required": ["predicate", "target", "containment"]
                    }
                }
            },
            "required": ["title", "label", "hook", "traits", "links"]
        })
    }
}

/// What accepting a proposal wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedProposal {
    pub node: Node,
    pub edges: Vec<Edge>,
    /// Link targets that are not in the World, so no Edge was made for them.
    pub skipped_links: Vec<String>,
}

fn label_id(tx: &Transaction, path: &Path, name: &str) -> Result<i64, EngineError> {
    let found: Option<i64> = tx
        .query_row(
            "SELECT id FROM labels WHERE name = ?1 COLLATE NOCASE",
            params![name],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    if let Some(id) = found {
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO labels (name, builtin) VALUES (?1, 0)",
        params![name],
    )
    .map_err(|e| classify(path, e))?;
    Ok(tx.last_insert_rowid())
}

/// The oldest other Node with this title, ignoring case.
fn node_titled(
    tx: &Transaction,
    path: &Path,
    title: &str,
    except: i64,
) -> Result<Option<i64>, EngineError> {
    tx.query_row(
        "SELECT id FROM nodes WHERE title = ?1 COLLATE NOCASE AND id <> ?2 ORDER BY id LIMIT 1",
        params![title.trim(), except],
        |row| row.get(0),
    )
    .optional()
    .map_err(|e| classify(path, e))
}

/// Accepts a proposal: creates its Node with its Label, hook and traits, and an Edge for each link whose
/// target is in the World. One transaction and one undo step. Links to Nodes not in the World are
/// skipped and reported. Nothing is written when the proposal breaks a rule (title, hook length,
/// predicate, containment loop).
pub fn accept_node_proposal(
    path: &Path,
    proposal: &NodeProposal,
) -> Result<AcceptedProposal, EngineError> {
    let content = normalize(NodeContent {
        title: proposal.title.clone(),
        hook: proposal.hook.clone(),
        traits: proposal.traits.clone(),
        secrets: String::new(),
    })?;
    let label = match proposal.label.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => Some(validate_label_name(name)?),
        _ => None,
    };
    let links = proposal
        .links
        .iter()
        .map(|l| {
            Ok((
                validate_predicate(&l.predicate)?,
                l.target.trim(),
                l.containment,
            ))
        })
        .collect::<Result<Vec<_>, EngineError>>()?;
    let traits_json = serde_json::to_string(&content.traits).map_err(io::Error::other)?;
    write_world(path, None, |tx| {
        tx.execute(
            "INSERT INTO nodes (title, hook, traits, secrets) VALUES (?1, ?2, ?3, '')",
            params![content.title, content.hook, traits_json],
        )
        .map_err(|e| classify(path, e))?;
        let id = tx.last_insert_rowid();
        if let Some(name) = &label {
            let label = label_id(tx, path, name)?;
            tx.execute(
                "INSERT INTO node_labels (node_id, label_id) VALUES (?1, ?2)",
                params![id, label],
            )
            .map_err(|e| classify(path, e))?;
        }
        let mut edges = Vec::new();
        let mut skipped_links = Vec::new();
        for (predicate, target, containment) in &links {
            let Some(target_id) = node_titled(tx, path, target, id)? else {
                skipped_links.push(target.to_string());
                continue;
            };
            if *containment {
                require_no_containment_loop(tx, path, id, target_id)?;
            }
            tx.execute(
                "INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, ?3, ?4)",
                params![id, target_id, predicate, containment],
            )
            .map_err(|e| classify(path, e))?;
            edges.push(load_edge(tx, path, tx.last_insert_rowid())?);
        }
        let node = load_node(tx, path, id)?;
        let step = format!("Accept proposal {}", content.title);
        Ok((
            AcceptedProposal {
                node,
                edges,
                skipped_links,
            },
            step,
        ))
    })
}

/// The most Nodes a summary lists; the newest are kept.
pub const SUMMARY_NODE_LIMIT: usize = 200;

/// One Node as the model is told about it: no traits and never DM Secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryNode {
    pub id: i64,
    pub title: String,
    pub labels: Vec<String>,
    pub hook: String,
}

/// One Edge between two summarised Nodes, by title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryEdge {
    pub source: String,
    pub predicate: String,
    pub target: String,
    pub past: bool,
    pub rumor: bool,
}

/// A compact summary of accepted World content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSummary {
    /// Oldest first.
    pub nodes: Vec<SummaryNode>,
    pub edges: Vec<SummaryEdge>,
    /// True when older Nodes were left out to stay within SUMMARY_NODE_LIMIT.
    pub truncated: bool,
}

impl GraphSummary {
    /// The summary as the model reads it: one line per Node, then one per Edge.
    pub fn to_text(&self) -> String {
        if self.nodes.is_empty() {
            return "Nothing has been accepted yet.".to_string();
        }
        let mut text = String::from("Nodes:\n");
        for node in &self.nodes {
            text.push_str("- ");
            text.push_str(&node.title);
            if !node.labels.is_empty() {
                text.push_str(&format!(" [{}]", node.labels.join(", ")));
            }
            if !node.hook.is_empty() {
                text.push_str(": ");
                text.push_str(&node.hook);
            }
            text.push('\n');
        }
        if !self.edges.is_empty() {
            text.push_str("Edges:\n");
            for edge in &self.edges {
                text.push_str(&format!(
                    "- {} {} {}",
                    edge.source, edge.predicate, edge.target
                ));
                match (edge.past, edge.rumor) {
                    (true, true) => text.push_str(" (past, rumor)"),
                    (true, false) => text.push_str(" (past)"),
                    (false, true) => text.push_str(" (rumor)"),
                    (false, false) => {}
                }
                text.push('\n');
            }
        }
        if self.truncated {
            text.push_str("(Older Nodes are left out.)\n");
        }
        text.trim_end().to_string()
    }
}

fn all_node_ids(conn: &Connection, path: &Path) -> Result<Vec<i64>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT id FROM nodes ORDER BY id")
        .map_err(|e| classify(path, e))?;
    let ids = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<i64>>>()
        .map_err(|e| classify(path, e))?;
    Ok(ids)
}

/// A compact summary of the World's Nodes and the Edges between them: titles, Labels and hooks, never
/// traits or DM Secrets. `subset` limits it to those Nodes (None: the whole World); an id that is not in
/// the World is refused. At most SUMMARY_NODE_LIMIT Nodes, the newest.
pub fn graph_summary(path: &Path, subset: Option<&[i64]>) -> Result<GraphSummary, EngineError> {
    let conn = connect(path)?;
    let mut ids = match subset {
        Some(ids) => {
            let mut ids: Vec<i64> = ids.to_vec();
            ids.sort_unstable();
            ids.dedup();
            ids
        }
        None => all_node_ids(&conn, path)?,
    };
    let truncated = ids.len() > SUMMARY_NODE_LIMIT;
    if truncated {
        ids.drain(..ids.len() - SUMMARY_NODE_LIMIT);
    }
    let mut nodes = load_nodes(&conn, path, &ids)?;
    if let Some(missing) = ids.iter().find(|id| !nodes.iter().any(|n| n.id == **id)) {
        return Err(EngineError::NodeNotFound(*missing));
    }
    nodes.sort_by_key(|n| n.id);
    let kept: HashSet<i64> = ids.iter().copied().collect();
    let title = |id: i64| {
        nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.title.clone())
            .unwrap_or_default()
    };
    let mut stmt = conn
        .prepare("SELECT id FROM edges ORDER BY id")
        .map_err(|e| classify(path, e))?;
    let edge_ids = stmt
        .query_map([], |row| row.get::<_, i64>(0))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<i64>>>()
        .map_err(|e| classify(path, e))?;
    let mut edges = Vec::new();
    for id in edge_ids {
        let edge = load_edge(&conn, path, id)?;
        if kept.contains(&edge.source) && kept.contains(&edge.target) {
            edges.push(SummaryEdge {
                source: title(edge.source),
                predicate: edge.predicate,
                target: title(edge.target),
                past: edge.time_state == TimeState::Past,
                rumor: edge.certainty == Certainty::Rumor,
            });
        }
    }
    let nodes = nodes
        .into_iter()
        .map(|n| SummaryNode {
            id: n.id,
            labels: n.labels.into_iter().map(|l| l.name).collect(),
            title: n.title,
            hook: n.hook,
        })
        .collect();
    Ok(GraphSummary {
        nodes,
        edges,
        truncated,
    })
}
