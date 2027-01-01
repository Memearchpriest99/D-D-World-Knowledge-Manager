//! Who knows a fact: an Edge, a Node or a secret (ADR 0034, amendment of 2026-12-30). One value says who knows it: a
//! scope (Everyone, Only these, or Nobody), whether the knowers are hiding it, and the knowers themselves. The scope is
//! stored, so an empty list never has a meaning of its own. The level (Public, Little known, Secret or Unknown) is
//! derived here, and the UI shows it as the engine gives it. A secret link has no Known by of its own: its knowers are
//! those of its secrets.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::audiences::predicate_and_secret_of;
use crate::secrets::AudienceNode;
use crate::undo::write_world;
use crate::{classify, connect, load_nodes, require_node, EngineError, Node, DEFAULT_LABEL};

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
    /// The secrets behind a secret link, named as the refusal names them. Empty for an ordinary Edge.
    pub secrets: Vec<String>,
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

/// What a stored scope and being-hidden flag mean. The one place that says it, for an Edge, a Node and a secret: Some with
/// no knowers is Nobody, and only Some keeps the flag.
fn meaning(scope: KnownByScope, being_hidden: bool, has_knowers: bool) -> (KnownByScope, bool) {
    match scope {
        KnownByScope::Some if has_knowers => (scope, being_hidden),
        KnownByScope::Everyone => (scope, false),
        _ => (KnownByScope::Nobody, false),
    }
}

/// The Known by a stored fact has once the engine reads it (see `meaning`).
pub(crate) fn effective_known_by(
    scope: KnownByScope,
    being_hidden: bool,
    knowers: Vec<AudienceNode>,
) -> KnownBy {
    let (scope, being_hidden) = meaning(scope, being_hidden, !knowers.is_empty());
    let knowers = if scope == KnownByScope::Some {
        knowers
    } else {
        Vec::new()
    };
    KnownBy {
        scope,
        being_hidden,
        knowers,
        level: level_of(scope, being_hidden),
    }
}

/// The level of an Edge. A secret link has no stored Known by: its level is computed from its secrets (see
/// `known_by_columns`), read here as the word the SQL gives.
pub(crate) fn edge_level(
    secret: bool,
    scope: KnownByScope,
    being_hidden: bool,
    link_level: &str,
    has_knowers: bool,
) -> KnownByLevel {
    if secret {
        return level_from_text(link_level);
    }
    let (scope, being_hidden) = meaning(scope, being_hidden, has_knowers);
    level_of(scope, being_hidden)
}

/// The level a word from `known_by_columns` names. Anything else is Unknown, which hides the link.
fn level_from_text(text: &str) -> KnownByLevel {
    match text {
        "public" => KnownByLevel::Public,
        "littleKnown" => KnownByLevel::LittleKnown,
        "secret" => KnownByLevel::Secret,
        _ => KnownByLevel::Unknown,
    }
}

/// The SQL that derives the level of a secret link from the secrets behind it (ADR 0034, known-by ticket 04): Everyone if
/// any is Everyone; otherwise Unknown when no secret has knowers; otherwise Secret when every secret that has knowers is
/// being hidden, and Little known when one is not. A secret with no knowers does not count.
const SECRET_LEVEL_SQL: &str = "(SELECT CASE
     WHEN SUM(s.known_by_scope = 'everyone') > 0 THEN 'public'
     WHEN COUNT(k.node_id) = 0 THEN 'unknown'
     WHEN MIN(CASE WHEN k.node_id IS NOT NULL THEN s.being_hidden END) = 1 THEN 'secret'
     ELSE 'littleKnown' END
 FROM secret_edges se
 JOIN secrets s ON s.id = se.secret_id
 LEFT JOIN secret_knowers k ON k.secret_id = s.id AND s.known_by_scope = 'some'
 WHERE se.edge_id = {alias}.id)";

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
/// and the level of its secrets as a word (`public`, `littleKnown`, `secret` or `unknown`, see `SECRET_LEVEL_SQL`). The
/// word only matters for a secret link, and the last is whether the Edge has any knower of its own. `alias` is the table
/// name or alias of the Edge row in the query.
pub(crate) fn known_by_columns(alias: &str) -> String {
    format!(
        ", {alias}.known_by_scope, {alias}.being_hidden,
         {},
         EXISTS (SELECT 1 FROM edge_audiences a WHERE a.edge_id = {alias}.id)",
        secret_level_sql(alias)
    )
}

/// The SQL that gives the level word of a secret link (see `SECRET_LEVEL_SQL`), for the Edge row named `alias`.
pub(crate) fn secret_level_sql(alias: &str) -> String {
    SECRET_LEVEL_SQL.replace("{alias}", alias)
}

/// Who a suggested Edge starts as known by (ADR 0034, amendment of 2026-12-30): what both ends share. An end that is
/// Everyone does not limit the Edge. Otherwise the Edge is known by the knowers both limiting ends name, or by Nobody when
/// they share none. It is being hidden if a limiting end is.
pub(crate) fn shared_known_by(ends: [&KnownBy; 2]) -> KnownBy {
    let limiting: Vec<&KnownBy> = ends
        .into_iter()
        .filter(|k| k.scope != KnownByScope::Everyone)
        .collect();
    let Some((first, rest)) = limiting.split_first() else {
        return effective_known_by(KnownByScope::Everyone, false, Vec::new());
    };
    let shared = first
        .knowers
        .iter()
        .filter(|k| {
            rest.iter()
                .all(|end| end.knowers.iter().any(|o| o.id == k.id))
        })
        .cloned()
        .collect();
    let being_hidden = limiting.iter().any(|k| k.being_hidden);
    effective_known_by(KnownByScope::Some, being_hidden, shared)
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

/// Checks a Known by before a write and returns what is stored, for an Edge, a Node or a secret: the scope, the flag, and
/// the knowers sorted and each once. `Some` needs a knower, and each knower must be a Node.
pub(crate) fn validated_known_by(
    tx: &Transaction,
    path: &Path,
    known_by: &KnownByContent,
) -> Result<(KnownByScope, bool, Vec<i64>), EngineError> {
    match known_by.scope {
        KnownByScope::Some => {
            let mut ids = known_by.knower_ids.clone();
            ids.sort_unstable();
            ids.dedup();
            if ids.is_empty() {
                return Err(EngineError::NoKnowers);
            }
            for &knower in &ids {
                require_node(tx, path, knower)?;
            }
            Ok((KnownByScope::Some, known_by.being_hidden, ids))
        }
        other => Ok((other, false, Vec::new())),
    }
}

/// Writes the Known by of an Edge inside an open write, and returns it with its Undo label. The one place an Edge's
/// Known by is written. An accepted session Proposal uses it too.
pub(crate) fn write_known_by(
    tx: &Transaction,
    path: &Path,
    edge_id: i64,
    content: &KnownByContent,
) -> Result<(KnownBy, String), EngineError> {
    let (predicate, secret) = predicate_and_secret_of(tx, path, edge_id)?;
    if secret {
        let secrets = secret_names(tx, path, SecretNames::OfEdge(edge_id))?
            .remove(&edge_id)
            .unwrap_or_default();
        return Err(EngineError::SecretEdge { edge_id, secrets });
    }
    let (scope, being_hidden, knowers) = validated_known_by(tx, path, content)?;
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
    let known = effective_known_by(scope, being_hidden, named(&load_nodes(tx, path, &knowers)?));
    Ok((known, format!("Set who knows {predicate}")))
}

/// The ids of the Edges that only Node `?1` knows, and that stay when it is deleted.
const SOLE_EDGES: &str =
    "SELECT e.id FROM edges e JOIN edge_audiences k ON k.edge_id = e.id AND k.node_id = ?1
     WHERE e.secret = 0 AND e.known_by_scope = 'some' AND e.source <> ?1 AND e.target <> ?1
       AND NOT EXISTS (SELECT 1 FROM edge_audiences o WHERE o.edge_id = e.id AND o.node_id <> ?1)";

/// The ids of the secrets that only Node `?1` knows, and that stay when it is deleted.
const SOLE_SECRETS: &str = "SELECT s.id FROM secrets s JOIN secret_knowers k ON k.secret_id = s.id AND k.node_id = ?1
     WHERE s.known_by_scope = 'some' AND s.node_id <> ?1
       AND NOT EXISTS (SELECT 1 FROM secret_knowers o WHERE o.secret_id = s.id AND o.node_id <> ?1)";

/// The ids of the Nodes that only Node `?1` knows, and that stay when it is deleted.
const SOLE_NODES: &str =
    "SELECT n.id FROM nodes n JOIN node_knowers k ON k.node_id = n.id AND k.knower_id = ?1
     WHERE n.known_by_scope = 'some' AND n.id <> ?1
       AND NOT EXISTS (SELECT 1 FROM node_knowers o WHERE o.node_id = n.id AND o.knower_id <> ?1)";

/// How many facts only this Node knows and would be known to nobody once it is deleted.
pub fn facts_left_to_nobody(path: &Path, node_id: i64) -> Result<usize, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let mut total = 0;
    for sql in [SOLE_EDGES, SOLE_SECRETS, SOLE_NODES] {
        let count: i64 = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM ({sql})"),
                params![node_id],
                |row| row.get(0),
            )
            .map_err(|e| classify(path, e))?;
        total += count as usize;
    }
    Ok(total)
}

/// Sets every fact that only this Node knows to Nobody and clears its being-hidden flag, inside the write that
/// deletes the Node. Nothing is widened to Everyone. The knower rows go with the Node by cascade.
pub(crate) fn leave_to_nobody(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
) -> Result<(), EngineError> {
    for (table, sql) in [
        ("edges", SOLE_EDGES),
        ("secrets", SOLE_SECRETS),
        ("nodes", SOLE_NODES),
    ] {
        tx.execute(
            &format!(
                "UPDATE {table} SET known_by_scope = 'nobody', being_hidden = 0 WHERE id IN ({sql})"
            ),
            params![node_id],
        )
        .map_err(|e| classify(path, e))?;
    }
    Ok(())
}

/// The Known by of every Edge that touches a Node, whatever its level, lowest Edge id first. One call serves the whole
/// Edges list. A secret link has no Known by of its own: it takes the one its secrets give (see `secret_link_known_by`).
pub fn edge_known_by_of_node(path: &Path, node_id: i64) -> Result<Vec<EdgeKnownBy>, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let edges = edges_touching(&conn, path, node_id)?;
    let stored = knowers_of_edges(&conn, path, node_id)?;
    let secret = secret_knowers_of_edges(&conn, path, node_id)?;
    let names = secret_names(&conn, path, SecretNames::OfNode(node_id))?;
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
    for edge in edges {
        let (known_by, secrets) = if edge.secret {
            let knowers = secret.get(&edge.id).cloned().unwrap_or_default();
            let known_by = secret_link_known_by(edge.link_level.as_str(), &knowers, &named_ids);
            (known_by, names.get(&edge.id).cloned().unwrap_or_default())
        } else {
            let scope = scope_from_text(&edge.scope_word).unwrap_or(KnownByScope::Everyone);
            let knowers = stored.get(&edge.id).cloned().unwrap_or_default();
            let known_by = effective_known_by(scope, edge.being_hidden, named_ids(&knowers));
            (known_by, Vec::new())
        };
        listed.push(EdgeKnownBy {
            edge_id: edge.id,
            known_by,
            secrets,
        });
    }
    Ok(listed)
}

/// The Known by a secret link shows, from the level its secrets give and the knowers they name. Everyone and Nobody
/// list no knowers; a link that is not Public lists them all.
fn secret_link_known_by(
    link_level: &str,
    knowers: &[i64],
    named_ids: &dyn Fn(&[i64]) -> Vec<AudienceNode>,
) -> KnownBy {
    let level = level_from_text(link_level);
    match level {
        KnownByLevel::Public => KnownBy {
            scope: KnownByScope::Everyone,
            being_hidden: false,
            knowers: Vec::new(),
            level,
        },
        KnownByLevel::Unknown => KnownBy {
            scope: KnownByScope::Nobody,
            being_hidden: false,
            knowers: Vec::new(),
            level,
        },
        KnownByLevel::LittleKnown | KnownByLevel::Secret => KnownBy {
            scope: KnownByScope::Some,
            being_hidden: level == KnownByLevel::Secret,
            knowers: named_ids(knowers),
            level,
        },
    }
}

/// Which secret names to read: those behind one Edge, or behind every secret link that touches a Node.
#[derive(Clone, Copy)]
pub(crate) enum SecretNames {
    OfEdge(i64),
    OfNode(i64),
}

/// The names of the secrets behind each secret link, in the order the refusal and the Edges list both give them:
/// `secret 2 on "Duke Perrin"`, by the Node that holds the secret, its position and its id. One query for all of a
/// Node's Edges. Never the text of a secret. An Edge with no secret left has no entry.
pub(crate) fn secret_names(
    conn: &Connection,
    path: &Path,
    which: SecretNames,
) -> Result<BTreeMap<i64, Vec<String>>, EngineError> {
    let (sql, param) = match which {
        SecretNames::OfEdge(edge) => (
            "SELECT se.edge_id, s.position, n.title FROM secret_edges se
             JOIN secrets s ON s.id = se.secret_id
             JOIN nodes n ON n.id = s.node_id
             JOIN edges e ON e.id = se.edge_id
             WHERE e.secret = 1 AND se.edge_id = ?1
             ORDER BY se.edge_id, s.node_id, s.position, s.id",
            edge,
        ),
        SecretNames::OfNode(node) => (
            "SELECT se.edge_id, s.position, n.title FROM secret_edges se
             JOIN secrets s ON s.id = se.secret_id
             JOIN nodes n ON n.id = s.node_id
             JOIN edges e ON e.id = se.edge_id
             WHERE e.secret = 1 AND (e.source = ?1 OR e.target = ?1)
             ORDER BY se.edge_id, s.node_id, s.position, s.id",
            node,
        ),
    };
    let mut stmt = conn.prepare(sql).map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![param], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| classify(path, e))?;
    let mut by_edge: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for row in rows {
        let (edge_id, position, title) = row.map_err(|e| classify(path, e))?;
        by_edge
            .entry(edge_id)
            .or_default()
            .push(format!("secret {} on \"{title}\"", position + 1));
    }
    Ok(by_edge)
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

/// An Edge that touches a Node, as the Known by read needs it.
struct TouchingEdge {
    id: i64,
    secret: bool,
    scope_word: String,
    being_hidden: bool,
    link_level: String,
}

/// The Edges touching a Node, lowest id first.
fn edges_touching(
    conn: &Connection,
    path: &Path,
    node_id: i64,
) -> Result<Vec<TouchingEdge>, EngineError> {
    let sql = format!(
        "SELECT e.id, e.secret{}
         FROM edges e
         WHERE e.source = ?1 OR e.target = ?1 ORDER BY e.id",
        known_by_columns("e")
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node_id], |row| {
            Ok(TouchingEdge {
                id: row.get(0)?,
                secret: row.get(1)?,
                scope_word: row.get(2)?,
                being_hidden: row.get(3)?,
                link_level: row.get(4)?,
            })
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
             JOIN secrets s ON s.id = se.secret_id AND s.known_by_scope = 'some'
             JOIN secret_knowers k ON k.secret_id = s.id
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

/// Schema version 19 (ADR 0034, amendment of 2026-12-30, known-by tickets 01 and 05): the stored scope and
/// being-hidden flag of an Edge. An Edge with Audiences becomes Only these, not hidden, because the file does not say
/// they hide it; one without becomes Everyone. Then one search vector per Node: the public vectors are dropped and the
/// full ones kept under their own Node, and the chats lose their read-secrets mark. Idempotent: each change is made only
/// when its column or table still has the old shape, so a Node whose text did not change is not indexed again.
///
/// Returns what the DM is told. `label_seen` is whether the DM ever saw the built-in Secret Label (the World was at
/// version 17 or 18, or it had a Label of that name before). The Label's line is given only then.
pub(crate) fn upgrade_18_to_19(
    tx: &Transaction,
    path: &Path,
    label_seen: bool,
) -> Result<Vec<String>, EngineError> {
    super::conversations::secure(tx, path)?;
    let has_column = |table: &str, name: &str| -> Result<bool, EngineError> {
        tx.query_row(
            "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
            params![table, name],
            |row| row.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .map_err(|e| classify(path, e))
    };
    if !has_column("edges", "known_by_scope")? {
        tx.execute_batch(
            "ALTER TABLE edges ADD COLUMN known_by_scope TEXT NOT NULL DEFAULT 'everyone'
                 CHECK (known_by_scope IN ('everyone', 'some', 'nobody'));",
        )
        .map_err(|e| classify(path, e))?;
    }
    if !has_column("edges", "being_hidden")? {
        tx.execute_batch(
            "ALTER TABLE edges ADD COLUMN being_hidden INTEGER NOT NULL DEFAULT 0
                 CHECK (being_hidden IN (0, 1));",
        )
        .map_err(|e| classify(path, e))?;
    }
    let edges = tx
        .execute(
            "UPDATE edges SET known_by_scope = 'some'
             WHERE secret = 0 AND known_by_scope = 'everyone'
               AND id IN (SELECT edge_id FROM edge_audiences)",
            [],
        )
        .map_err(|e| classify(path, e))?;
    // Read before the column is added: only a column this run adds makes the secrets that nobody knows count as new.
    let secrets_are_new = !has_column("secrets", "known_by_scope")?;
    if secrets_are_new {
        tx.execute_batch(
            "ALTER TABLE secrets ADD COLUMN known_by_scope TEXT NOT NULL DEFAULT 'nobody'
                 CHECK (known_by_scope IN ('everyone', 'some', 'nobody'));",
        )
        .map_err(|e| classify(path, e))?;
    }
    if !has_column("secrets", "being_hidden")? {
        tx.execute_batch(
            "ALTER TABLE secrets ADD COLUMN being_hidden INTEGER NOT NULL DEFAULT 0
                 CHECK (being_hidden IN (0, 1));",
        )
        .map_err(|e| classify(path, e))?;
    }
    let secret_secrets = tx
        .execute(
            "UPDATE secrets SET known_by_scope = 'some', being_hidden = 1
             WHERE known_by_scope = 'nobody' AND id IN (SELECT secret_id FROM secret_knowers)",
            [],
        )
        .map_err(|e| classify(path, e))?;
    let unknown_secrets = if secrets_are_new {
        let count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM secrets WHERE known_by_scope = 'nobody'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| classify(path, e))?;
        count as usize
    } else {
        0
    };
    if !has_column("nodes", "known_by_scope")? {
        tx.execute_batch(
            "ALTER TABLE nodes ADD COLUMN known_by_scope TEXT NOT NULL DEFAULT 'everyone'
                 CHECK (known_by_scope IN ('everyone', 'some', 'nobody'));",
        )
        .map_err(|e| classify(path, e))?;
    }
    if !has_column("nodes", "being_hidden")? {
        tx.execute_batch(
            "ALTER TABLE nodes ADD COLUMN being_hidden INTEGER NOT NULL DEFAULT 0
                 CHECK (being_hidden IN (0, 1));",
        )
        .map_err(|e| classify(path, e))?;
    }
    let retired = retire_secret_label(tx, path)?;
    if has_column("node_vectors", "kind")? {
        tx.execute_batch(
            "CREATE TABLE node_vectors_new (
                 node_id INTEGER PRIMARY KEY REFERENCES nodes (id) ON DELETE CASCADE,
                 model TEXT NOT NULL,
                 content_hash TEXT NOT NULL,
                 vector BLOB NOT NULL
             );
             INSERT INTO node_vectors_new (node_id, model, content_hash, vector)
                 SELECT node_id, model, content_hash, vector FROM node_vectors WHERE kind = 'full';
             DROP TABLE node_vectors;
             ALTER TABLE node_vectors_new RENAME TO node_vectors;",
        )
        .map_err(|e| classify(path, e))?;
    }
    if has_column("conversations", "read_secrets")? {
        tx.execute_batch("ALTER TABLE conversations DROP COLUMN read_secrets;")
            .map_err(|e| classify(path, e))?;
    }
    let (secret_nodes, unknown_nodes) = retired.as_ref().map_or((0, 0), |r| (r.hidden, r.unknown));
    let label = retired.filter(|_| label_seen).map(|r| r.kept);
    Ok(known_by_notice(
        &Tally {
            edges,
            secret_nodes,
            secret_secrets,
            unknown_nodes,
            unknown_secrets,
        },
        label,
    ))
}

/// What version 19 changed, counted for the DM's notice.
struct Tally {
    edges: usize,
    secret_nodes: usize,
    secret_secrets: usize,
    unknown_nodes: usize,
    unknown_secrets: usize,
}

/// The notice of version 19, in its order: Secret, Unknown, Little known, then the Label. A line that counts nothing is
/// left out. `label` is `Some(kept)` when the DM saw the Label: `kept` is whether a Tier still uses it.
fn known_by_notice(tally: &Tally, label: Option<bool>) -> Vec<String> {
    let mut lines = Vec::new();
    let secret = tally.secret_nodes + tally.secret_secrets;
    if secret > 0 {
        let (what, single) = items(tally.secret_nodes, tally.secret_secrets);
        let (is, it) = if single {
            ("is", "it")
        } else {
            ("are", "them")
        };
        lines.push(format!(
            "{what} {is} now Secret: those who know {it} are hiding {it}."
        ));
    }
    let unknown = tally.unknown_nodes + tally.unknown_secrets;
    if unknown > 0 {
        let (what, single) = items(tally.unknown_nodes, tally.unknown_secrets);
        let (is, it) = if single {
            ("is", "it")
        } else {
            ("are", "them")
        };
        lines.push(format!(
            "{what} {is} now Unknown: nobody in the World knows {it}, so View as leaves {it} out."
        ));
    }
    match tally.edges {
        0 => {}
        1 => lines.push(
            "1 Edge is now Little known: only some know it, and nothing says that they hide it."
                .to_string(),
        ),
        n => lines.push(format!(
            "{n} Edges are now Little known: only some know them, and nothing says that they hide them."
        )),
    }
    match label {
        None => {}
        Some(true) => lines.push(LABEL_KEPT.to_string()),
        Some(false) => lines.push(LABEL_GONE.to_string()),
    }
    lines
}

const LABEL_GONE: &str =
    "The Secret Label is gone. Who knows a Node is now set on its card, under Known by.";
const LABEL_KEPT: &str = "The Secret Label stays as an ordinary Label, because a Tier uses it. Who knows a Node is now set on its card, under Known by.";

/// The counted things in words, for example "1 Node and 2 secrets", and whether the total is exactly one (which picks
/// "is" and "it" over "are" and "them").
fn items(nodes: usize, secrets: usize) -> (String, bool) {
    let mut parts = Vec::new();
    if nodes > 0 {
        parts.push(format!(
            "{nodes} {}",
            if nodes == 1 { "Node" } else { "Nodes" }
        ));
    }
    if secrets > 0 {
        parts.push(format!(
            "{secrets} {}",
            if secrets == 1 { "secret" } else { "secrets" }
        ));
    }
    (parts.join(" and "), nodes + secrets == 1)
}

/// What retiring the built-in Secret Label changed: the Nodes it made Secret and Unknown, and whether a Tier kept it.
struct RetiredLabel {
    hidden: usize,
    unknown: usize,
    kept: bool,
}

/// Retires the built-in Secret Label (ADR 0034, amendment of 2026-12-30, known-by ticket 06). The Label's Nodes take the
/// Known by its marks meant: Only these and hidden where a secret-marked Node has knowers, Nobody where it has none. Then
/// a Label a height band uses stays on its Nodes as an ordinary one. Any other loses the Label, and a Node left with no
/// Label gets `Unsorted`. Only a built-in Label is read, so a Label the DM named later is left alone, and a second run
/// changes nothing. Returns `None` when there is no built-in Label.
fn retire_secret_label(tx: &Transaction, path: &Path) -> Result<Option<RetiredLabel>, EngineError> {
    let label: Option<i64> = tx
        .query_row(
            "SELECT id FROM labels WHERE name = 'Secret' AND builtin = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    let Some(label) = label else {
        return Ok(None);
    };
    let hidden = tx
        .execute(
            "UPDATE nodes SET known_by_scope = 'some', being_hidden = 1
             WHERE id IN (SELECT node_id FROM node_labels WHERE label_id = ?1)
               AND id IN (SELECT node_id FROM node_knowers)",
            params![label],
        )
        .map_err(|e| classify(path, e))?;
    let unknown = tx
        .execute(
            "UPDATE nodes SET known_by_scope = 'nobody'
             WHERE id IN (SELECT node_id FROM node_labels WHERE label_id = ?1)
               AND id NOT IN (SELECT node_id FROM node_knowers)",
            params![label],
        )
        .map_err(|e| classify(path, e))?;
    let in_a_tier: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM tier_labels WHERE label_id = ?1",
            params![label],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    let kept = in_a_tier > 0;
    if kept {
        tx.execute(
            "UPDATE labels SET builtin = 0 WHERE id = ?1",
            params![label],
        )
        .map_err(|e| classify(path, e))?;
    } else {
        tx.execute(
            "INSERT INTO node_labels (node_id, label_id)
             SELECT nl.node_id, d.id FROM node_labels nl
             JOIN labels d ON d.name = ?2 COLLATE NOCASE
             WHERE nl.label_id = ?1
               AND NOT EXISTS (SELECT 1 FROM node_labels o WHERE o.node_id = nl.node_id AND o.label_id <> ?1)",
            params![label, DEFAULT_LABEL],
        )
        .map_err(|e| classify(path, e))?;
        tx.execute(
            "DELETE FROM node_labels WHERE label_id = ?1",
            params![label],
        )
        .map_err(|e| classify(path, e))?;
        tx.execute("DELETE FROM labels WHERE id = ?1", params![label])
            .map_err(|e| classify(path, e))?;
    }
    Ok(Some(RetiredLabel {
        hidden,
        unknown,
        kept,
    }))
}
