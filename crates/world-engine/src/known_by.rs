//! Known by on an Edge (ADR 0034, amendment of 2026-12-30). One value says who knows a fact: a scope (Everyone, Only
//! these, or Nobody), whether the knowers are hiding it, and the knowers themselves. The scope is stored, so an empty
//! list never has a meaning of its own. The level (Public, Little known, Secret or Unknown) is derived here, and the UI
//! shows it as the engine gives it. A secret link has no Known by of its own: its knowers are those of its secrets.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use crate::audiences::predicate_and_secret_of;
use crate::secrets::AudienceNode;
use crate::undo::write_world;
use crate::{classify, connect, load_nodes, require_node, EngineError, Node};

/// Who knows a fact. `Some` means only the knowers named (lowest id first); the wire word is `some`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KnownByScope {
    Everyone,
    Some,
    Nobody,
}

/// How widely a fact is known, as the engine derives it from the scope and the being-hidden flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KnownByLevel {
    Public,
    LittleKnown,
    Secret,
    Unknown,
}

/// Who knows an Edge, with its level. `knowers` is empty unless the scope is `Some`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownBy {
    pub scope: KnownByScope,
    pub being_hidden: bool,
    pub knowers: Vec<AudienceNode>,
    pub level: KnownByLevel,
}

/// The choice the DM sends: the scope, the being-hidden flag and the knowers by id. The engine drops the flag and the
/// knowers unless the scope is `Some`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownByContent {
    pub scope: KnownByScope,
    pub being_hidden: bool,
    pub knower_ids: Vec<i64>,
}

/// The Known by of one Edge that touches a Node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeKnownBy {
    pub edge_id: i64,
    pub known_by: KnownBy,
}

/// The level a stored (not secret) Known by has.
pub(crate) fn level_of(scope: KnownByScope, being_hidden: bool) -> KnownByLevel {
    match scope {
        KnownByScope::Everyone => KnownByLevel::Public,
        KnownByScope::Nobody => KnownByLevel::Unknown,
        KnownByScope::Some if being_hidden => KnownByLevel::Secret,
        KnownByScope::Some => KnownByLevel::LittleKnown,
    }
}

/// The level of an Edge. A secret link has no stored Known by: it is Secret while any Node knows its secrets, and
/// Unknown otherwise.
pub(crate) fn edge_level(
    secret: bool,
    scope: KnownByScope,
    being_hidden: bool,
    secret_knowers: i64,
) -> KnownByLevel {
    if secret {
        if secret_knowers > 0 {
            KnownByLevel::Secret
        } else {
            KnownByLevel::Unknown
        }
    } else {
        level_of(scope, being_hidden)
    }
}

/// The stored word of a scope (the CHECK constraint on `edges.known_by_scope` allows exactly these).
pub(crate) fn scope_text(scope: KnownByScope) -> &'static str {
    match scope {
        KnownByScope::Everyone => "everyone",
        KnownByScope::Some => "some",
        KnownByScope::Nobody => "nobody",
    }
}

/// Reads the stored word of a scope, or None for any other text.
pub(crate) fn scope_from_text(text: &str) -> Option<KnownByScope> {
    match text {
        "everyone" => Some(KnownByScope::Everyone),
        "some" => Some(KnownByScope::Some),
        "nobody" => Some(KnownByScope::Nobody),
        _ => None,
    }
}

/// The SQL columns, after the eight an Edge reads first, that its level needs: the stored scope, the being-hidden flag,
/// and how many knowers its secrets have (zero for an Edge that is no secret link). `alias` is the table name or alias
/// of the Edge row in the query.
pub(crate) fn known_by_columns(alias: &str) -> String {
    format!(
        ", {alias}.known_by_scope, {alias}.being_hidden,
         (SELECT COUNT(*) FROM secret_edges se
          JOIN secret_knowers k ON k.secret_id = se.secret_id
          WHERE se.edge_id = {alias}.id)"
    )
}

/// Sets who knows an Edge (ADR 0034). One Undo step. `Some` needs at least one knower, and each knower must be a Node.
/// `Everyone` and `Nobody` drop any knowers and the being-hidden flag. Refused for a secret link, which follows its
/// secrets, and for a missing Edge or Node. Nothing changes when refused.
pub fn set_edge_known_by(
    path: &Path,
    edge_id: i64,
    content: KnownByContent,
) -> Result<KnownBy, EngineError> {
    write_world(path, None, |tx| write_known_by(tx, path, edge_id, &content))
}

/// Writes the Known by of an Edge inside an open write, and returns it with its Undo label. The one place a stored
/// Known by is written; the older Audiences operation calls it too.
pub(crate) fn write_known_by(
    tx: &Transaction,
    path: &Path,
    edge_id: i64,
    content: &KnownByContent,
) -> Result<(KnownBy, String), EngineError> {
    let (predicate, secret) = predicate_and_secret_of(tx, path, edge_id)?;
    if secret {
        return Err(EngineError::SecretEdge(edge_id));
    }
    let unique: Vec<i64> = content
        .knower_ids
        .iter()
        .copied()
        .collect::<BTreeSet<i64>>()
        .into_iter()
        .collect();
    let (scope, being_hidden, knowers) = match content.scope {
        KnownByScope::Some => {
            if unique.is_empty() {
                return Err(EngineError::NoKnowers);
            }
            for &id in &unique {
                require_node(tx, path, id)?;
            }
            (KnownByScope::Some, content.being_hidden, unique)
        }
        other => (other, false, Vec::new()),
    };
    let stored_scope: String = tx
        .query_row(
            "SELECT known_by_scope FROM edges WHERE id = ?1",
            params![edge_id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    let stored_hidden: bool = tx
        .query_row(
            "SELECT being_hidden FROM edges WHERE id = ?1",
            params![edge_id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    let stored_knowers: Vec<i64> = {
        let mut stmt = tx
            .prepare("SELECT node_id FROM edge_audiences WHERE edge_id = ?1 ORDER BY node_id")
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![edge_id], |row| row.get(0))
            .map_err(|e| classify(path, e))?;
        rows.collect::<Result<Vec<i64>, _>>()
            .map_err(|e| classify(path, e))?
    };
    // A save that changes nothing is no write: the stored values are read back and compared first.
    let unchanged = scope_from_text(&stored_scope) == Some(scope)
        && stored_hidden == being_hidden
        && stored_knowers == knowers;
    if !unchanged {
        tx.execute(
            "UPDATE edges SET known_by_scope = ?2, being_hidden = ?3 WHERE id = ?1",
            params![edge_id, scope_text(scope), being_hidden],
        )
        .map_err(|e| classify(path, e))?;
        tx.execute(
            "DELETE FROM edge_audiences WHERE edge_id = ?1",
            params![edge_id],
        )
        .map_err(|e| classify(path, e))?;
        for &id in &knowers {
            tx.execute(
                "INSERT INTO edge_audiences (edge_id, node_id) VALUES (?1, ?2)",
                params![edge_id, id],
            )
            .map_err(|e| classify(path, e))?;
        }
    }
    let known = KnownBy {
        scope,
        being_hidden,
        knowers: named(&load_nodes(tx, path, &knowers)?),
        level: level_of(scope, being_hidden),
    };
    Ok((known, format!("Set who knows {predicate}")))
}

/// The Known by of every Edge that touches a Node, whatever its level, lowest Edge id first. One call serves the whole
/// Edges list. A secret link's knowers are those of its secrets.
pub fn edge_known_by_of_node(path: &Path, node_id: i64) -> Result<Vec<EdgeKnownBy>, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let edges = edges_touching(&conn, path, node_id)?;
    let stored = knowers_of_edges(&conn, path, node_id)?;
    let secret = secret_knowers_of_edges(&conn, path, node_id)?;
    let ids: Vec<i64> = secret
        .values()
        .chain(stored.values())
        .flatten()
        .copied()
        .collect::<BTreeSet<i64>>()
        .into_iter()
        .collect();
    let loaded: HashMap<i64, Node> = load_nodes(&conn, path, &ids)?
        .into_iter()
        .map(|n| (n.id, n))
        .collect();
    let named_ids = |ids: &[i64]| -> Vec<AudienceNode> {
        ids.iter()
            .filter_map(|id| loaded.get(id))
            .map(|n| AudienceNode {
                id: n.id,
                title: n.title.clone(),
            })
            .collect()
    };
    let mut listed = Vec::with_capacity(edges.len());
    for (edge_id, is_secret, scope_word, being_hidden) in edges {
        let (scope, being_hidden, knowers) = if is_secret {
            let knowers = secret.get(&edge_id).cloned().unwrap_or_default();
            if knowers.is_empty() {
                (KnownByScope::Nobody, false, Vec::new())
            } else {
                (KnownByScope::Some, true, knowers)
            }
        } else {
            let scope = scope_from_text(&scope_word).unwrap_or(KnownByScope::Everyone);
            let knowers = if scope == KnownByScope::Some {
                stored.get(&edge_id).cloned().unwrap_or_default()
            } else {
                Vec::new()
            };
            (scope, being_hidden, knowers)
        };
        listed.push(EdgeKnownBy {
            edge_id,
            known_by: KnownBy {
                scope,
                being_hidden,
                knowers: named_ids(&knowers),
                level: level_of(scope, being_hidden),
            },
        });
    }
    Ok(listed)
}

/// The Nodes as named Known by entries, in the order given.
fn named(nodes: &[Node]) -> Vec<AudienceNode> {
    let mut found: Vec<AudienceNode> = nodes
        .iter()
        .map(|n| AudienceNode {
            id: n.id,
            title: n.title.clone(),
        })
        .collect();
    found.sort_by_key(|n| n.id);
    found
}

/// The Edges touching a Node: id, whether it is a secret link, its stored scope word and its being-hidden flag.
fn edges_touching(
    conn: &Connection,
    path: &Path,
    node_id: i64,
) -> Result<Vec<(i64, bool, String, bool)>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, secret, known_by_scope, being_hidden FROM edges
             WHERE source = ?1 OR target = ?1 ORDER BY id",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))
}

/// The Nodes stored as knowers of each Edge that touches the Node.
fn knowers_of_edges(
    conn: &Connection,
    path: &Path,
    node_id: i64,
) -> Result<BTreeMap<i64, Vec<i64>>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT a.edge_id, a.node_id FROM edge_audiences a
             JOIN edges e ON e.id = a.edge_id
             WHERE e.source = ?1 OR e.target = ?1
             ORDER BY a.edge_id, a.node_id",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|e| classify(path, e))?;
    let mut by_edge: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for row in rows {
        let (edge_id, knower): (i64, i64) = row.map_err(|e| classify(path, e))?;
        by_edge.entry(edge_id).or_default().push(knower);
    }
    Ok(by_edge)
}

/// The knowers of each secret link that touches the Node, from the secrets it follows.
fn secret_knowers_of_edges(
    conn: &Connection,
    path: &Path,
    node_id: i64,
) -> Result<BTreeMap<i64, Vec<i64>>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT se.edge_id, k.node_id FROM secret_edges se
             JOIN secret_knowers k ON k.secret_id = se.secret_id
             JOIN edges e ON e.id = se.edge_id
             WHERE e.source = ?1 OR e.target = ?1
             ORDER BY se.edge_id, k.node_id",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|e| classify(path, e))?;
    let mut by_edge: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for row in rows {
        let (edge_id, knower): (i64, i64) = row.map_err(|e| classify(path, e))?;
        by_edge.entry(edge_id).or_default().push(knower);
    }
    Ok(by_edge)
}

/// Schema version 19 (ADR 0034, amendment of 2026-12-30, known-by ticket 01): the stored scope and being-hidden flag
/// of an Edge. An Edge with Audiences becomes Only these, not hidden, because the file does not say they hide it; one
/// without becomes Everyone. Idempotent: the columns are added only when missing, and the scope is changed only where
/// it is still the default.
pub(crate) fn upgrade_18_to_19(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    let has_column = |name: &str| -> Result<bool, EngineError> {
        tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('edges') WHERE name = ?1",
            params![name],
            |row| row.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .map_err(|e| classify(path, e))
    };
    if !has_column("known_by_scope")? {
        tx.execute_batch(
            "ALTER TABLE edges ADD COLUMN known_by_scope TEXT NOT NULL DEFAULT 'everyone'
                 CHECK (known_by_scope IN ('everyone', 'some', 'nobody'));",
        )
        .map_err(|e| classify(path, e))?;
    }
    if !has_column("being_hidden")? {
        tx.execute_batch(
            "ALTER TABLE edges ADD COLUMN being_hidden INTEGER NOT NULL DEFAULT 0
                 CHECK (being_hidden IN (0, 1));",
        )
        .map_err(|e| classify(path, e))?;
    }
    tx.execute_batch(
        "UPDATE edges SET known_by_scope = 'some'
         WHERE secret = 0 AND known_by_scope = 'everyone'
           AND id IN (SELECT edge_id FROM edge_audiences);",
    )
    .map_err(|e| classify(path, e))
}
