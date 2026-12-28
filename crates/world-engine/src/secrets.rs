//! Secrets (ADR 0034, secrets-and-knowers ticket 01). A Node's DM Secrets are rows of the `secrets` table, one row per
//! secret, in the DM's order (`position`, from 0). Each secret may have knowers in `secret_knowers` (schema 17).
//!
//! The Node's text field, `Node.secrets` and `NodeContent.secrets`, is the secret at position 0, or empty when there
//! is none. Writing the field changes that row in place. Blank text deletes that row alone: the other secrets keep
//! their positions and their knowers. The engine's own readers that need every secret use `texts_of` and
//! `texts_of_many`. Nothing else in this module reaches the wire.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::{classify, connect, EngineError, Node};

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

/// The secrets of each of these Nodes as (position, text), in the DM's order. One query per chunk of ids.
fn rows_of_many(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<(i64, String)>>, EngineError> {
    let mut by_node: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT node_id, position, text FROM secrets
             WHERE node_id IN ({marks}) ORDER BY node_id, position, id"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (node_id, position, text) = row.map_err(|e| classify(path, e))?;
            by_node.entry(node_id).or_default().push((position, text));
        }
    }
    Ok(by_node)
}

/// Every secret text of each of these Nodes, in the DM's order. A Node with none has no entry.
pub(crate) fn texts_of_many(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<String>>, EngineError> {
    Ok(rows_of_many(conn, path, ids)?
        .into_iter()
        .map(|(id, rows)| (id, rows.into_iter().map(|(_, text)| text).collect()))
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

/// Sets each Node's text field from its first secret, and its Stub flag. The hook and traits decide the rest of the
/// Stub rule: a Node is a Stub only while it holds no secret at all. Called by every loader that builds Nodes.
pub(crate) fn attach(
    conn: &Connection,
    path: &Path,
    nodes: &mut [Node],
) -> Result<(), EngineError> {
    let ids: Vec<i64> = nodes.iter().map(|n| n.id).collect();
    let mut rows = rows_of_many(conn, path, &ids)?;
    for node in nodes.iter_mut() {
        let secrets = rows.remove(&node.id).unwrap_or_default();
        node.secrets = secrets
            .iter()
            .find(|(position, _)| *position == 0)
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        node.stub = node.stub && secrets.is_empty();
    }
    Ok(())
}

/// Writes the Node's text field: changes the text of its position 0 secret in place, makes that secret when there is
/// none, or deletes that row alone when the text is blank. Other secrets and their knowers are never touched. The
/// rows are updated, never replaced, so a replaced row's knowers are not deleted by cascade.
pub(crate) fn write_first(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
    text: &str,
) -> Result<(), EngineError> {
    let current: Option<i64> = tx
        .query_row(
            "SELECT id FROM secrets WHERE node_id = ?1 AND position = 0 ORDER BY id LIMIT 1",
            params![node_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    let blank = text.trim().is_empty();
    let result = match (current, blank) {
        (Some(id), true) => tx.execute("DELETE FROM secrets WHERE id = ?1", params![id]),
        (Some(id), false) => tx.execute(
            "UPDATE secrets SET text = ?1 WHERE id = ?2",
            params![text, id],
        ),
        (None, true) => Ok(0),
        (None, false) => tx.execute(
            "INSERT INTO secrets (node_id, position, text) VALUES (?1, 0, ?2)",
            params![node_id, text],
        ),
    };
    result.map_err(|e| classify(path, e))?;
    Ok(())
}
