//! Audiences on Edges (ADR 0028, ticket 01). An Edge names zero or more Audience Nodes that know it; an Edge with
//! none is known to everyone. The relation is `edge_audiences` (schema 16). Writes go through the shared write path
//! (ADR 0020), so undo, redo and Checkpoints carry them.

use std::collections::BTreeSet;
use std::path::Path;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use crate::undo::write_world;
use crate::{classify, connect, load_nodes, require_node, EngineError, Node};

/// One Edge that has Audiences, and the Nodes that know it. Edges with no Audience are not listed: they are
/// known to everyone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeAudiences {
    pub edge_id: i64,
    /// The Audience Nodes, lowest id first.
    pub audiences: Vec<Node>,
}

/// Replaces the Audiences of an Edge with exactly these Nodes, so add, remove and clear are one call. An empty list
/// makes the Edge known to everyone again. Duplicate ids are stored once. Returns the Audience Nodes, lowest id
/// first. Nothing changes if the Edge or any Node is missing.
pub fn set_edge_audiences(
    path: &Path,
    edge_id: i64,
    audience_ids: &[i64],
) -> Result<Vec<Node>, EngineError> {
    write_world(path, None, |tx| {
        let predicate = predicate_of(tx, path, edge_id)?;
        let ids: Vec<i64> = audience_ids
            .iter()
            .copied()
            .collect::<BTreeSet<i64>>()
            .into_iter()
            .collect();
        for &id in &ids {
            require_node(tx, path, id)?;
        }
        tx.execute(
            "DELETE FROM edge_audiences WHERE edge_id = ?1",
            params![edge_id],
        )
        .map_err(|e| classify(path, e))?;
        for &id in &ids {
            tx.execute(
                "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
                params![edge_id, id],
            )
            .map_err(|e| classify(path, e))?;
        }
        let mut nodes = load_nodes(tx, path, &ids)?;
        nodes.sort_by_key(|n| n.id);
        Ok((nodes, format!("Set who knows {predicate}")))
    })
}

/// Every Edge touching a Node that has Audiences, with those Audience Nodes. One call serves the whole Edges list,
/// so the badges need no request per Edge. Lowest Edge id first.
pub fn edge_audiences_of_node(
    path: &Path,
    node_id: i64,
) -> Result<Vec<EdgeAudiences>, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let pairs: Vec<(i64, i64)> = {
        let mut stmt = conn
            .prepare(
                "SELECT a.edge_id, a.node_id
                 FROM edge_audiences a
                 JOIN edges e ON e.id = a.edge_id
                 WHERE e.source = ?1 OR e.target = ?1
                 ORDER BY a.edge_id, a.node_id",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![node_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<Vec<(i64, i64)>>>()
            .map_err(|e| classify(path, e))?
    };
    let node_ids: Vec<i64> = pairs
        .iter()
        .map(|&(_, n)| n)
        .collect::<BTreeSet<i64>>()
        .into_iter()
        .collect();
    let loaded: std::collections::HashMap<i64, Node> = load_nodes(&conn, path, &node_ids)?
        .into_iter()
        .map(|n| (n.id, n))
        .collect();
    let mut out: Vec<EdgeAudiences> = Vec::new();
    for (edge_id, audience_id) in pairs {
        let node = loaded
            .get(&audience_id)
            .cloned()
            .ok_or(EngineError::NodeNotFound(audience_id))?;
        match out.last_mut() {
            Some(last) if last.edge_id == edge_id => last.audiences.push(node),
            _ => out.push(EdgeAudiences {
                edge_id,
                audiences: vec![node],
            }),
        }
    }
    Ok(out)
}

/// Schema version 16 (ADR 0028, ticket 01): the Edge-to-Audience relation. Idempotent.
pub(crate) fn upgrade_15_to_16(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS edge_audiences (
             edge_id INTEGER NOT NULL REFERENCES edges(id) ON DELETE CASCADE,
             node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
             PRIMARY KEY (edge_id, node_id)
         );",
    )
    .map_err(|e| classify(path, e))
}

/// Refuses to delete a Node that is the only Audience of an Edge the deletion leaves in place. Such an Edge would
/// become known to everyone by accident. Edges that touch the Node are deleted with it, so they do not count.
pub(crate) fn refuse_sole_audience(
    conn: &Connection,
    path: &Path,
    node_id: i64,
    title: &str,
) -> Result<(), EngineError> {
    let edge_ids: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT e.id
                 FROM edges e
                 JOIN edge_audiences a ON a.edge_id = e.id AND a.node_id = ?1
                 WHERE e.source <> ?1 AND e.target <> ?1
                   AND NOT EXISTS (
                       SELECT 1 FROM edge_audiences o
                       WHERE o.edge_id = e.id AND o.node_id <> ?1
                   )
                 ORDER BY e.id",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![node_id], |row| row.get(0))
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<Vec<i64>>>()
            .map_err(|e| classify(path, e))?
    };
    if edge_ids.is_empty() {
        return Ok(());
    }
    Err(EngineError::SoleAudience {
        name: title.to_string(),
        count: edge_ids.len(),
        edge_ids,
    })
}

fn predicate_of(tx: &Connection, path: &Path, edge_id: i64) -> Result<String, EngineError> {
    tx.query_row(
        "SELECT predicate FROM edges WHERE id = ?1",
        params![edge_id],
        |row| row.get(0),
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => EngineError::EdgeNotFound(edge_id),
        other => classify(path, other),
    })
}
