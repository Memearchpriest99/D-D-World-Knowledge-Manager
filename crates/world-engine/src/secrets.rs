//! Secrets (ADR 0034). A Node's DM Secrets are rows of the `secrets` table, one row per secret, in the DM's order
//! (`position`, from 0). Each secret may have knowers in `secret_knowers` (schema 17): Nodes that know it, by id.
//!
//! The card saves the whole list (`write_list`). The old text field, `NodeContent.secrets`, is the secret at position
//! 0 (`write_first`); blank text there deletes that row alone. Rows are updated in place, never replaced, because a
//! replaced row would take its knowers with it by cascade and break undo. The engine's readers that need only the
//! texts (vectors, mentions, the Lore Assistant) use `texts_of` and `texts_of_many`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::{classify, connect, require_node, EngineError, Node};

/// Ids per query, the same chunk size `load_nodes` uses.
const CHUNK: usize = 500;

/// Schema version 17: the secrets and who knows them. Copies each Node's `secrets` text that is not blank into a
/// secret of its own at position 0, exactly as stored, with no knowers, then drops the column. Each step is idempotent:
/// the tables are created only if missing, and the copy and the drop run only while `nodes.secrets` still exists.
/// The index is the one a new World gets. The frozen version 17 fixture in `tests/support` must match it.
pub(crate) fn upgrade_16_to_17(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS secrets (
             id INTEGER PRIMARY KEY,
             node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
             position INTEGER NOT NULL,
             text TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS secret_knowers (
             secret_id INTEGER NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
             node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
             PRIMARY KEY (secret_id, node_id)
         );
         CREATE INDEX IF NOT EXISTS secrets_node_id ON secrets(node_id);",
    )
    .map_err(|e| classify(path, e))?;
    let has_text_column: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('nodes') WHERE name = 'secrets'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    if has_text_column == 0 {
        return Ok(());
    }
    // Blank is what Rust's trim() calls blank. SQLite's trim() would miss tabs, line breaks and no-break spaces.
    let texts: Vec<(i64, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, secrets FROM nodes ORDER BY id")
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| classify(path, e))?
    };
    for (node_id, text) in texts.iter().filter(|(_, text)| !text.trim().is_empty()) {
        tx.execute(
            "INSERT INTO secrets (node_id, position, text) VALUES (?1, 0, ?2)",
            params![node_id, text],
        )
        .map_err(|e| classify(path, e))?;
    }
    tx.execute_batch("ALTER TABLE nodes DROP COLUMN secrets;")
        .map_err(|e| classify(path, e))
}

/// A Node that knows a secret, by id and title (ADR 0034). The wire form is camelCase like the rest of a Secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudienceNode {
    pub id: i64,
    pub title: String,
}

/// One of a Node's DM Secrets, in the DM's order, with the Nodes that know it (lowest id first).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Secret {
    pub id: i64,
    pub node_id: i64,
    pub position: i64,
    pub text: String,
    pub knowers: Vec<AudienceNode>,
}

/// One entry of a Node's secret list as the card sends it. An entry with no id is a new secret. Its knowers are the
/// ids of Nodes, and a Node may name itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretContent {
    pub id: Option<i64>,
    pub text: String,
    pub knower_ids: Vec<i64>,
}

/// The secrets of each of these Nodes, in the DM's order, without their knowers. One query per chunk of ids.
fn rows_of_many(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<Secret>>, EngineError> {
    let mut by_node: HashMap<i64, Vec<Secret>> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT id, node_id, position, text FROM secrets
             WHERE node_id IN ({marks}) ORDER BY node_id, position, id"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |row| {
                Ok(Secret {
                    id: row.get(0)?,
                    node_id: row.get(1)?,
                    position: row.get(2)?,
                    text: row.get(3)?,
                    knowers: Vec::new(),
                })
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let secret = row.map_err(|e| classify(path, e))?;
            by_node.entry(secret.node_id).or_default().push(secret);
        }
    }
    Ok(by_node)
}

/// Fills in the knowers of these secrets, lowest Node id first. One query per chunk of secret ids.
fn attach_knowers(
    conn: &Connection,
    path: &Path,
    by_node: &mut HashMap<i64, Vec<Secret>>,
) -> Result<(), EngineError> {
    let secret_ids: Vec<i64> = by_node.values().flatten().map(|s| s.id).collect();
    let mut knowers: HashMap<i64, Vec<AudienceNode>> = HashMap::new();
    for chunk in secret_ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT k.secret_id, n.id, n.title FROM secret_knowers k
             JOIN nodes n ON n.id = k.node_id
             WHERE k.secret_id IN ({marks}) ORDER BY k.secret_id, n.id"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    AudienceNode {
                        id: row.get(1)?,
                        title: row.get(2)?,
                    },
                ))
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (secret_id, knower) = row.map_err(|e| classify(path, e))?;
            knowers.entry(secret_id).or_default().push(knower);
        }
    }
    for secret in by_node.values_mut().flatten() {
        secret.knowers = knowers.remove(&secret.id).unwrap_or_default();
    }
    Ok(())
}

/// Every secret text of each of these Nodes, in the DM's order. A Node with none has no entry.
pub(crate) fn texts_of_many(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<String>>, EngineError> {
    Ok(rows_of_many(conn, path, ids)?
        .into_iter()
        .map(|(id, rows)| (id, rows.into_iter().map(|s| s.text).collect()))
        .collect())
}

/// Every secret text of one Node, in the DM's order.
pub(crate) fn texts_of(
    conn: &Connection,
    path: &Path,
    node_id: i64,
) -> Result<Vec<String>, EngineError> {
    Ok(texts_of_many(conn, path, &[node_id])?
        .remove(&node_id)
        .unwrap_or_default())
}

/// Every secret text of a Node, in the DM's order, for a caller outside the engine (the Lore Assistant).
/// Nothing about who knows a secret is returned.
pub fn secret_texts(path: &Path, node_id: i64) -> Result<Vec<String>, EngineError> {
    let conn = connect(path)?;
    texts_of(&conn, path, node_id)
}

/// How many Known by entries a Node has: the secrets, of any Node, that it knows. A Node's own secrets count when it
/// knows them. Edge Audiences are not counted. Deleting the Node removes exactly these entries.
pub fn node_known_by_count(path: &Path, node_id: i64) -> Result<usize, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM secret_knowers WHERE node_id = ?1",
            params![node_id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(count as usize)
}

/// Sets each Node's secret list and its text field from its first secret, and its Stub flag. The hook and traits
/// decide the rest of the Stub rule: a Node is a Stub only while it holds no secret at all. Called by every loader
/// that builds Nodes.
pub(crate) fn attach(
    conn: &Connection,
    path: &Path,
    nodes: &mut [Node],
) -> Result<(), EngineError> {
    let ids: Vec<i64> = nodes.iter().map(|n| n.id).collect();
    let mut by_node = rows_of_many(conn, path, &ids)?;
    attach_knowers(conn, path, &mut by_node)?;
    for node in nodes.iter_mut() {
        let secrets = by_node.remove(&node.id).unwrap_or_default();
        node.secrets = secrets
            .iter()
            .find(|s| s.position == 0)
            .map(|s| s.text.clone())
            .unwrap_or_default();
        node.stub = node.stub && secrets.is_empty();
        node.secret_list = secrets;
    }
    Ok(())
}

/// Writes the Node's text field: changes the text of its position 0 secret in place, makes that secret when there is
/// none, or deletes that row alone when the text is blank. Text that equals the stored text once both are trimmed is
/// left as stored. Other secrets and their knowers are never touched. The rows are updated, never replaced, so a
/// replaced row's knowers are not deleted by cascade.
pub(crate) fn write_first(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
    text: &str,
) -> Result<(), EngineError> {
    let current: Option<(i64, String)> = tx
        .query_row(
            "SELECT id, text FROM secrets WHERE node_id = ?1 AND position = 0 ORDER BY id LIMIT 1",
            params![node_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    let blank = text.trim().is_empty();
    let result = match (current, blank) {
        (Some((id, _)), true) => tx.execute("DELETE FROM secrets WHERE id = ?1", params![id]),
        (Some((id, stored)), false) if stored.trim() != text.trim() => tx.execute(
            "UPDATE secrets SET text = ?1 WHERE id = ?2",
            params![text.trim(), id],
        ),
        (Some(_), false) => Ok(0),
        (None, true) => Ok(0),
        (None, false) => tx.execute(
            "INSERT INTO secrets (node_id, position, text) VALUES (?1, 0, ?2)",
            params![node_id, text.trim()],
        ),
    };
    result.map_err(|e| classify(path, e))?;
    Ok(())
}

/// Writes the Node's whole secret list. The list is the whole truth: an entry with an id changes that secret, an entry
/// without one is new, a stored secret missing from the list is deleted with its knowers, and the position follows the
/// list. Blank text drops the entry. An id that is not a secret of this Node, or that the list names twice, and a
/// knower that is not a Node, are refused before anything is written. Text equal to the stored text once both are
/// trimmed is left as stored. Only the knower rows that differ are changed, so no cascade deletes a kept row.
pub(crate) fn write_list(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
    list: &[SecretContent],
) -> Result<(), EngineError> {
    let stored = rows_of_many(tx, path, &[node_id])?
        .remove(&node_id)
        .unwrap_or_default();
    let mut named = HashSet::new();
    for entry in list {
        if let Some(id) = entry.id {
            let ours = stored.iter().any(|s| s.id == id);
            if !ours || !named.insert(id) {
                return Err(EngineError::SecretNotFound(id));
            }
        }
    }
    let kept: Vec<&SecretContent> = list.iter().filter(|e| !e.text.trim().is_empty()).collect();
    let mut knower_sets = Vec::with_capacity(kept.len());
    for entry in &kept {
        let mut ids = entry.knower_ids.clone();
        ids.sort_unstable();
        ids.dedup();
        for &knower in &ids {
            require_node(tx, path, knower)?;
        }
        knower_sets.push(ids);
    }

    let keep: HashSet<i64> = kept.iter().filter_map(|e| e.id).collect();
    for secret in stored.iter().filter(|s| !keep.contains(&s.id)) {
        tx.execute("DELETE FROM secrets WHERE id = ?1", params![secret.id])
            .map_err(|e| classify(path, e))?;
    }
    for (position, (entry, knowers)) in kept.iter().zip(&knower_sets).enumerate() {
        let position = position as i64;
        let text = entry.text.trim();
        let id = match entry.id {
            Some(id) => {
                let Some(current) = stored.iter().find(|s| s.id == id) else {
                    return Err(EngineError::SecretNotFound(id));
                };
                let text = if current.text.trim() == text {
                    current.text.as_str()
                } else {
                    text
                };
                if current.position != position || current.text != text {
                    tx.execute(
                        "UPDATE secrets SET text = ?1, position = ?2 WHERE id = ?3",
                        params![text, position, id],
                    )
                    .map_err(|e| classify(path, e))?;
                }
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO secrets (node_id, position, text) VALUES (?1, ?2, ?3)",
                    params![node_id, position, text],
                )
                .map_err(|e| classify(path, e))?;
                tx.last_insert_rowid()
            }
        };
        write_knowers(tx, path, id, knowers)?;
    }
    Ok(())
}

/// Makes the knowers of one secret exactly these Nodes, changing only the rows that differ.
fn write_knowers(
    tx: &Transaction,
    path: &Path,
    secret_id: i64,
    knowers: &[i64],
) -> Result<(), EngineError> {
    let mut stmt = tx
        .prepare("SELECT node_id FROM secret_knowers WHERE secret_id = ?1")
        .map_err(|e| classify(path, e))?;
    let current: Vec<i64> = stmt
        .query_map(params![secret_id], |row| row.get(0))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| classify(path, e))?;
    drop(stmt);
    for node in current.iter().filter(|n| !knowers.contains(n)) {
        tx.execute(
            "DELETE FROM secret_knowers WHERE secret_id = ?1 AND node_id = ?2",
            params![secret_id, node],
        )
        .map_err(|e| classify(path, e))?;
    }
    for node in knowers.iter().filter(|n| !current.contains(n)) {
        tx.execute(
            "INSERT INTO secret_knowers (secret_id, node_id) VALUES (?1, ?2)",
            params![secret_id, node],
        )
        .map_err(|e| classify(path, e))?;
    }
    Ok(())
}
