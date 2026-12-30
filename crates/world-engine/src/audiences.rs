//! Audiences on Edges (ADR 0028, ticket 01). An Edge names zero or more Audience Nodes that know it; an Edge with
//! none is known to everyone. The relation is `edge_audiences` (schema 16). Writes go through the shared write path
//! (ADR 0020), so undo, redo and Checkpoints carry them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use crate::known_by::{self, write_known_by, KnownByContent, KnownByScope};
use crate::undo::write_world;
use crate::{
    classify, connect, insert_edge, insert_stub, load_edge, load_nodes, require_node,
    validate_predicate, validate_title, Edge, EngineError, Node,
};

/// One Edge that has Audiences, and the Nodes that know it. Edges with no Audience are not listed: they are
/// known to everyone. A secret link is always listed, with an empty list when nobody knows it (ADR 0034).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeAudiences {
    pub edge_id: i64,
    /// The Audience Nodes, lowest id first.
    pub audiences: Vec<Node>,
}

/// Replaces the Audiences of an Edge with exactly these Nodes, so add, remove and clear are one call (the older form of
/// Known by, ADR 0028). An empty list makes the Edge known to everyone; any other list makes it Only these, not hidden.
/// Duplicate ids are stored once. Returns the Audience Nodes, lowest id first. Nothing changes if the Edge or any Node is
/// missing, or if the Edge is a secret link, which follows its secret.
pub fn set_edge_audiences(
    path: &Path,
    edge_id: i64,
    audience_ids: &[i64],
) -> Result<Vec<Node>, EngineError> {
    let content = KnownByContent {
        scope: if audience_ids.is_empty() {
            KnownByScope::Everyone
        } else {
            KnownByScope::Some
        },
        being_hidden: false,
        knower_ids: audience_ids.to_vec(),
    };
    write_world(path, None, |tx| {
        let (known, label) = write_known_by(tx, path, edge_id, &content)?;
        let ids: Vec<i64> = known.knowers.iter().map(|k| k.id).collect();
        let mut nodes = load_nodes(tx, path, &ids)?;
        nodes.sort_by_key(|n| n.id);
        Ok((nodes, label))
    })
}

/// Who knows a suggested Edge, as the call names it.
enum Knowers<'a> {
    /// The Node titled this, or nobody when None (`accept_session_edge`).
    Titled(Option<String>),
    /// These Nodes. With none, `everyone` makes the Edge known to everyone (`accept_session_edge_known_by`).
    Chosen { ids: &'a [i64], everyone: bool },
}

/// Accepts a session Proposal's new Edge with an optional Audience (ticket 03, ADR 0028). The Edge is made as
/// `create_edge` makes it (current, canon, not containment). The Audience is the Node whose title matches
/// `audience` (case ignored); when no Node has that title, a Stub with that title is created to be it. When more
/// than one Node has the title, nothing is saved and the refusal names the candidates, so the DM picks by renaming
/// or merging them. A missing or blank Audience makes a plain Edge, unless one end is a Secret Node: then nothing is
/// saved and the refusal is `AudienceNeeded` (ADR 0034). All of it is one write, so one undo removes the Edge and
/// any Stub it created.
pub fn accept_session_edge(
    path: &Path,
    source: i64,
    target: i64,
    predicate: &str,
    audience: Option<&str>,
) -> Result<Edge, EngineError> {
    let audience = match audience.map(str::trim).filter(|a| !a.is_empty()) {
        Some(title) => Some(validate_title(title)?),
        None => None,
    };
    accept_suggested_edge(path, source, target, predicate, Knowers::Titled(audience))
}

/// Accepts a session Proposal's new Edge with the Nodes the DM chose as its Audience (ADR 0034). Duplicate ids are
/// stored once. Chosen Nodes win over `everyone`; with none chosen, `everyone` makes the Edge known to everyone, and
/// without it an end that is a Secret Node is refused with `AudienceNeeded`, naming that Node. One undo step.
pub fn accept_session_edge_known_by(
    path: &Path,
    source: i64,
    target: i64,
    predicate: &str,
    audience_ids: &[i64],
    everyone: bool,
) -> Result<Edge, EngineError> {
    accept_suggested_edge(
        path,
        source,
        target,
        predicate,
        Knowers::Chosen {
            ids: audience_ids,
            everyone,
        },
    )
}

/// The one write behind both accept calls. Nothing is saved when it is refused. An Edge with Audiences is Only these, not
/// hidden; one without is Everyone.
fn accept_suggested_edge(
    path: &Path,
    source: i64,
    target: i64,
    predicate: &str,
    knowers: Knowers,
) -> Result<Edge, EngineError> {
    let predicate = validate_predicate(predicate)?;
    if source == target {
        return Err(EngineError::SelfLoop);
    }
    let everyone = matches!(knowers, Knowers::Chosen { everyone: true, .. });
    let named = match &knowers {
        Knowers::Titled(title) => title.is_some(),
        Knowers::Chosen { ids, .. } => !ids.is_empty(),
    };
    write_world(path, None, |tx| {
        require_node(tx, path, source)?;
        require_node(tx, path, target)?;
        let mut ids: Vec<i64> = Vec::new();
        match &knowers {
            Knowers::Titled(Some(title)) => ids.push(audience_node(tx, path, title)?),
            Knowers::Titled(None) => {}
            Knowers::Chosen { ids: chosen, .. } => {
                let unique: BTreeSet<i64> = chosen.iter().copied().collect();
                for &id in &unique {
                    require_node(tx, path, id)?;
                }
                ids.extend(unique);
            }
        }
        if !named && !everyone {
            let secret = crate::secrets::secret_ids_of(tx, path, &[source, target])?;
            if let Some(&end) = [source, target].iter().find(|id| secret.contains(*id)) {
                return Err(EngineError::AudienceNeeded(end));
            }
        }
        let made = insert_edge(tx, path, source, target, &predicate, false)?;
        if !ids.is_empty() {
            tx.execute(
                "UPDATE edges SET known_by_scope = 'some' WHERE id = ?1",
                params![made.id],
            )
            .map_err(|e| classify(path, e))?;
        }
        for id in ids {
            tx.execute(
                "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
                params![made.id, id],
            )
            .map_err(|e| classify(path, e))?;
        }
        let edge = load_edge(tx, path, made.id)?;
        Ok((edge, format!("Create Edge {predicate}")))
    })
}

/// The Node that is the Audience titled `title` (ignoring case): the one Node with that title, or a new Stub when
/// none has it. More than one Node with the title is refused, naming each candidate.
fn audience_node(tx: &Transaction, path: &Path, title: &str) -> Result<i64, EngineError> {
    let candidates: Vec<i64> = {
        let mut stmt = tx
            .prepare("SELECT id FROM nodes WHERE title = ?1 COLLATE NOCASE ORDER BY id")
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![title], |row| row.get(0))
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<Vec<i64>>>()
            .map_err(|e| classify(path, e))?
    };
    match candidates.as_slice() {
        [] => insert_stub(tx, path, title),
        [only] => Ok(*only),
        _ => Err(EngineError::AmbiguousAudience {
            title: title.to_string(),
            node_ids: candidates,
        }),
    }
}

/// Every Edge touching a Node that has Audiences, with those Audience Nodes. A secret link touching the Node is listed
/// too, with the Nodes that know its secrets, or an empty list when nobody does (ADR 0034). An Edge known to nobody is
/// listed with an empty list, and one known to everyone is not listed. Lowest Edge id first.
pub fn edge_audiences_of_node(
    path: &Path,
    node_id: i64,
) -> Result<Vec<EdgeAudiences>, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let mut by_edge: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT a.edge_id, a.node_id
                 FROM edge_audiences a
                 JOIN edges e ON e.id = a.edge_id
                 WHERE e.source = ?1 OR e.target = ?1",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![node_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (edge_id, audience): (i64, i64) = row.map_err(|e| classify(path, e))?;
            by_edge.entry(edge_id).or_default().insert(audience);
        }
    }
    {
        // Every secret link, with the knowers of its secrets. A link nobody knows gets a NULL knower and an empty list.
        // A link everyone knows is not listed: it has no entry, as an Edge known to everyone has none.
        let sql = format!(
            "SELECT e.id, k.node_id
             FROM edges e
             LEFT JOIN secret_edges se ON se.edge_id = e.id
             LEFT JOIN secrets s ON s.id = se.secret_id AND s.known_by_scope = 'some'
             LEFT JOIN secret_knowers k ON k.secret_id = s.id
             WHERE e.secret = 1 AND (e.source = ?1 OR e.target = ?1)
               AND {} <> 'public'",
            known_by::secret_level_sql("e")
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![node_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?))
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (edge_id, knower) = row.map_err(|e| classify(path, e))?;
            let entry = by_edge.entry(edge_id).or_default();
            entry.extend(knower);
        }
    }
    {
        // An Edge known to nobody is listed with no Audience. A secret link is handled above.
        let mut stmt = conn
            .prepare(
                "SELECT id FROM edges
                 WHERE secret = 0 AND known_by_scope <> 'everyone' AND (source = ?1 OR target = ?1)",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![node_id], |row| row.get::<_, i64>(0))
            .map_err(|e| classify(path, e))?;
        for row in rows {
            by_edge
                .entry(row.map_err(|e| classify(path, e))?)
                .or_default();
        }
    }
    let node_ids: Vec<i64> = by_edge
        .values()
        .flatten()
        .copied()
        .collect::<BTreeSet<i64>>()
        .into_iter()
        .collect();
    let loaded: std::collections::HashMap<i64, Node> = load_nodes(&conn, path, &node_ids)?
        .into_iter()
        .map(|n| (n.id, n))
        .collect();
    by_edge
        .into_iter()
        .map(|(edge_id, audience_ids)| {
            let audiences = audience_ids
                .into_iter()
                .map(|id| {
                    loaded
                        .get(&id)
                        .cloned()
                        .ok_or(EngineError::NodeNotFound(id))
                })
                .collect::<Result<Vec<Node>, EngineError>>()?;
            Ok(EdgeAudiences { edge_id, audiences })
        })
        .collect()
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
/// become known to everyone by accident. Edges that touch the Node are deleted with it, so they do not count. The
/// refusal names each blocking Edge as "Source —predicate→ Target", in the same order as its id.
pub(crate) fn refuse_sole_audience(
    conn: &Connection,
    path: &Path,
    node_id: i64,
    title: &str,
) -> Result<(), EngineError> {
    let blockers: Vec<(i64, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT e.id, s.title, e.predicate, t.title
                 FROM edges e
                 JOIN nodes s ON s.id = e.source
                 JOIN nodes t ON t.id = e.target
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
            .query_map(params![node_id], |row| {
                let name = format!(
                    "{} —{}→ {}",
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?
                );
                Ok((row.get::<_, i64>(0)?, name))
            })
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<Vec<(i64, String)>>>()
            .map_err(|e| classify(path, e))?
    };
    if blockers.is_empty() {
        return Ok(());
    }
    let (edge_ids, edge_names): (Vec<i64>, Vec<String>) = blockers.into_iter().unzip();
    Err(EngineError::SoleAudience {
        name: title.to_string(),
        count: edge_ids.len(),
        edge_ids,
        edge_names,
    })
}

/// The Predicate of an Edge, and whether it is a secret link.
pub(crate) fn predicate_and_secret_of(
    tx: &Connection,
    path: &Path,
    edge_id: i64,
) -> Result<(String, bool), EngineError> {
    tx.query_row(
        "SELECT predicate, secret FROM edges WHERE id = ?1",
        params![edge_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => EngineError::EdgeNotFound(edge_id),
        other => classify(path, other),
    })
}

/// What a refused delete_node call sends the UI (ADR 0028): the sole-Audience refusal with the Edges it would leave
/// unknown to anyone else, or a message. Both carry the message text, which names those Edges. Keys are snake_case,
/// like the other refusals (label_in_use, calendar_in_use).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeleteNodeRefusal {
    SoleAudience {
        message: String,
        name: String,
        count: usize,
        edge_ids: Vec<i64>,
        edge_names: Vec<String>,
    },
    Message {
        message: String,
    },
}

/// The wire form of an error from delete_node: the sole-Audience refusal keeps its Edges, any other error is its message.
pub fn delete_node_refusal(error: EngineError) -> DeleteNodeRefusal {
    let message = error.to_string();
    match error {
        EngineError::SoleAudience {
            name,
            count,
            edge_ids,
            edge_names,
        } => DeleteNodeRefusal::SoleAudience {
            message,
            name,
            count,
            edge_ids,
            edge_names,
        },
        _ => DeleteNodeRefusal::Message { message },
    }
}

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn the_sole_audience_refusal_names_each_blocking_edge_and_marks_it() {
        let refusal = delete_node_refusal(EngineError::SoleAudience {
            name: "Cult".to_string(),
            count: 1,
            edge_ids: vec![12],
            edge_names: vec!["Harasia —rules→ Kazan".to_string()],
        });
        let json = serde_json::to_value(&refusal).unwrap();
        assert_eq!(json["kind"], "sole_audience");
        assert_eq!(json["edge_ids"], serde_json::json!([12]));
        assert_eq!(
            json["edge_names"],
            serde_json::json!(["Harasia —rules→ Kazan"])
        );
        assert!(json["message"]
            .as_str()
            .unwrap()
            .contains("Harasia —rules→ Kazan"));
    }
}
