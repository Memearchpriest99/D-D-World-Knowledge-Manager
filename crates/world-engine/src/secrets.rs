//! Secrets (ADR 0034). A Node's DM Secrets are rows of the `secrets` table, one row per secret, in the DM's order
//! (`position`, from 0). Each secret may have knowers in `secret_knowers` (schema 17): Nodes that know it, by id.
//!
//! The card saves the whole list (`write_list`), and the list is the whole truth. Rows are updated in place, never
//! replaced, because a replaced row would take its knowers with it by cascade and break undo. The engine's readers that
//! need only the texts (vectors, mentions, the Lore Assistant) use `texts_of` and `texts_of_many`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use crate::known_by::{
    level_of, scope_from_text, scope_text, KnownBy, KnownByContent, KnownByScope,
};
use crate::mentions::{mentioned_ids, parse_traits};
use crate::{classify, connect, require_node, EngineError, Node};

/// Ids per query, the same chunk size `load_nodes` uses.
const CHUNK: usize = 500;

/// The name of the Label that used to mark a Node as secret (ADR 0034). Only the upgrades read it: version 17 takes it over
/// and version 19 retires it.
pub(crate) const OLD_SECRET_LABEL: &str = "Secret";

/// Schema version 17: the secrets, who knows them, and who knows a secret Node (ADR 0034). Takes over a custom Label
/// named Secret, adds the built-in one, copies each Node's `secrets` text that is not blank into a secret of its own at
/// position 0, exactly as stored, with no knowers, then drops the column. Each step is idempotent: the tables are
/// created only if missing, the Label is taken over only while a custom one exists, and the copy and the drop run only
/// while `nodes.secrets` still exists. The frozen version 17 fixture in `tests/support` must match the tables.
pub(crate) fn upgrade_16_to_17(tx: &Transaction, path: &Path) -> Result<Vec<String>, EngineError> {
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
         CREATE INDEX IF NOT EXISTS secrets_node_id ON secrets(node_id);
         CREATE TABLE IF NOT EXISTS node_knowers (
             node_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
             knower_id INTEGER NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
             PRIMARY KEY (node_id, knower_id)
         );",
    )
    .map_err(|e| classify(path, e))?;
    let notes = take_over_secret_label(tx, path)?;
    let has_text_column: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('nodes') WHERE name = 'secrets'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    if has_text_column == 0 {
        return Ok(notes);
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
        .map_err(|e| classify(path, e))?;
    Ok(notes)
}

/// Schema version 18 (ADR 0034, secrets-and-knowers ticket 06): the secret flag of an Edge, and the secrets that make a
/// link secret. A mention Edge the DM has not renamed (`from_mention`) whose target a secret of its source names, and
/// whose hook and traits do not, becomes a secret link: its Audiences are dropped and one `secret_edges` row is written
/// for each secret that names the target. Idempotent: the column and table are added only when missing, and the rows are
/// written with `INSERT OR IGNORE`, so a second run changes nothing the DM did since.
pub(crate) fn upgrade_17_to_18(tx: &Transaction, path: &Path) -> Result<Vec<String>, EngineError> {
    let has_flag: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('edges') WHERE name = 'secret'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    if has_flag == 0 {
        tx.execute_batch(
            "ALTER TABLE edges ADD COLUMN secret INTEGER NOT NULL DEFAULT 0 CHECK (secret IN (0, 1));",
        )
        .map_err(|e| classify(path, e))?;
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS secret_edges (
             secret_id INTEGER NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
             edge_id INTEGER NOT NULL REFERENCES edges(id) ON DELETE CASCADE,
             PRIMARY KEY (secret_id, edge_id)
         );
         CREATE INDEX IF NOT EXISTS secret_edges_edge_id ON secret_edges(edge_id);",
    )
    .map_err(|e| classify(path, e))?;
    let mentions: Vec<(i64, i64, i64, String, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT e.id, e.source, e.target, n.hook, n.traits
                 FROM edges e JOIN nodes n ON n.id = e.source
                 WHERE e.from_mention = 1 ORDER BY e.id",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| classify(path, e))?
    };
    let mut dropped = 0_usize;
    for (edge_id, source, target, hook, traits_json) in mentions {
        let traits = parse_traits(&traits_json, path)?;
        let public = mentioned_ids(&hook).contains(&target)
            || traits.iter().any(|t| mentioned_ids(t).contains(&target));
        if public {
            continue;
        }
        let naming: Vec<i64> = {
            let mut stmt = tx
                .prepare("SELECT id, text FROM secrets WHERE node_id = ?1 ORDER BY position, id")
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map(params![source], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| classify(path, e))?;
            let mut found = Vec::new();
            for row in rows {
                let (secret_id, text) = row.map_err(|e| classify(path, e))?;
                if mentioned_ids(&text).contains(&target) {
                    found.push(secret_id);
                }
            }
            found
        };
        if naming.is_empty() {
            continue;
        }
        tx.execute(
            "UPDATE edges SET secret = 1 WHERE id = ?1",
            params![edge_id],
        )
        .map_err(|e| classify(path, e))?;
        for secret_id in naming {
            tx.execute(
                "INSERT OR IGNORE INTO secret_edges (secret_id, edge_id) VALUES (?1, ?2)",
                params![secret_id, edge_id],
            )
            .map_err(|e| classify(path, e))?;
        }
        let had: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM edge_audiences WHERE edge_id = ?1",
                params![edge_id],
                |row| row.get(0),
            )
            .map_err(|e| classify(path, e))?;
        if had > 0 {
            dropped += 1;
        }
        tx.execute(
            "DELETE FROM edge_audiences WHERE edge_id = ?1",
            params![edge_id],
        )
        .map_err(|e| classify(path, e))?;
    }
    Ok(match dropped {
        0 => Vec::new(),
        1 => vec!["1 link had its own Known by list. It comes from a secret, so it now follows the secret's list.".to_string()],
        n => vec![format!("{n} links had their own Known by lists. They come from secrets, so they now follow the secrets' lists.")],
    })
}

/// Adds the built-in Secret Label (ADR 0034). A custom Label of that name (ignoring case) is taken over with its id
/// and Node assignments, as World Rules was in version 13. The note counts the Nodes it now marks, and is given only
/// when a custom Label was taken over and some Node carries it, so running the step again says nothing.
fn take_over_secret_label(tx: &Transaction, path: &Path) -> Result<Vec<String>, EngineError> {
    let custom: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM labels WHERE name = ?1 COLLATE NOCASE AND builtin = 0",
            params![OLD_SECRET_LABEL],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    let marked: i64 = if custom == 0 {
        0
    } else {
        tx.query_row(
            "SELECT COUNT(DISTINCT nl.node_id) FROM node_labels nl
             JOIN labels l ON l.id = nl.label_id
             WHERE l.name = ?1 COLLATE NOCASE AND l.builtin = 0",
            params![OLD_SECRET_LABEL],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?
    };
    tx.execute(
        "UPDATE labels SET name = ?1, builtin = 1 WHERE name = ?1 COLLATE NOCASE",
        params![OLD_SECRET_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute(
        "INSERT INTO labels (name, builtin)
         SELECT ?1, 1 WHERE NOT EXISTS (SELECT 1 FROM labels WHERE name = ?1 COLLATE NOCASE)",
        params![OLD_SECRET_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    Ok(match marked {
        0 => Vec::new(),
        1 => vec![
            "1 Node with your own Secret Label is now secret. Nobody is recorded as knowing it, so View as hides it until you fill in its Known by list.".to_string(),
        ],
        n => vec![format!(
            "{n} Nodes with your own Secret Label are now secret. Nobody is recorded as knowing them, so View as hides them until you fill in their Known by lists."
        )],
    })
}

/// A Node that knows a secret, by id and title (ADR 0034). The wire form is camelCase like the rest of a Secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudienceNode {
    pub id: i64,
    pub title: String,
}

/// One of a Node's DM Secrets, in the DM's order, with who knows it (ADR 0034). `known_by` is `None` only in an answer
/// for an Audience, which never says who knows a secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Secret {
    pub id: i64,
    pub node_id: i64,
    pub position: i64,
    pub text: String,
    pub known_by: Option<KnownBy>,
}

/// One entry of a Node's secret list as the card sends it, with its Known by. An entry with no id is a new secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretEntry {
    pub id: Option<i64>,
    pub text: String,
    pub known_by: KnownByContent,
}

/// What the Duke's card holds when saved as one: the Node's title, hook, traits and its whole list of secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardContent {
    pub title: String,
    pub hook: String,
    pub traits: Vec<String>,
    pub secrets: Vec<SecretEntry>,
}

/// The Known by a secret has once the engine reads it. A scope of Some with no knowers is Nobody, and Everyone and Nobody
/// never hide or name anyone: this is the value a stored row means, so a row with no knower rows reads as Nobody.
pub(crate) fn effective_known_by(
    scope: KnownByScope,
    being_hidden: bool,
    knowers: Vec<AudienceNode>,
) -> KnownBy {
    match scope {
        KnownByScope::Some if !knowers.is_empty() => KnownBy {
            scope,
            being_hidden,
            level: level_of(scope, being_hidden),
            knowers,
        },
        KnownByScope::Everyone => KnownBy {
            scope,
            being_hidden: false,
            knowers: Vec::new(),
            level: level_of(scope, false),
        },
        _ => KnownBy {
            scope: KnownByScope::Nobody,
            being_hidden: false,
            knowers: Vec::new(),
            level: level_of(KnownByScope::Nobody, false),
        },
    }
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

/// The secrets of each of these Nodes, in the DM's order, without their knowers. The Known by of each is the stored scope
/// and being-hidden flag until `attach_knowers` gives it its knowers and the effective value. One query per chunk of ids.
fn rows_of_many(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<Secret>>, EngineError> {
    let mut by_node: HashMap<i64, Vec<Secret>> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT id, node_id, position, text, known_by_scope, being_hidden FROM secrets
             WHERE node_id IN ({marks}) ORDER BY node_id, position, id"
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |row| {
                let scope_text: String = row.get(4)?;
                let scope = scope_from_text(&scope_text).unwrap_or(KnownByScope::Nobody);
                let being_hidden: bool = row.get(5)?;
                Ok(Secret {
                    id: row.get(0)?,
                    node_id: row.get(1)?,
                    position: row.get(2)?,
                    text: row.get(3)?,
                    known_by: Some(KnownBy {
                        scope,
                        being_hidden,
                        knowers: Vec::new(),
                        level: level_of(scope, being_hidden),
                    }),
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
        let (scope, being_hidden) = secret
            .known_by
            .take()
            .map(|k| (k.scope, k.being_hidden))
            .unwrap_or((KnownByScope::Nobody, false));
        let named = knowers.remove(&secret.id).unwrap_or_default();
        secret.known_by = Some(effective_known_by(scope, being_hidden, named));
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

/// How many Known by entries a Node has: the secrets that name it as a knower, and the secret Nodes that do. A Node's
/// own secrets count when it knows them. Edge Audiences are not counted. Deleting the Node removes exactly these entries.
pub fn node_known_by_count(path: &Path, node_id: i64) -> Result<usize, EngineError> {
    let conn = connect(path)?;
    require_node(&conn, path, node_id)?;
    let count: i64 = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM secret_knowers WHERE node_id = ?1)
                  + (SELECT COUNT(*) FROM node_knowers WHERE knower_id = ?1)",
            params![node_id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(count as usize)
}

/// The Known by list of each of these Nodes, lowest id first. One query per chunk of ids.
fn knowers_of_many(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, Vec<AudienceNode>>, EngineError> {
    let mut by_node: HashMap<i64, Vec<AudienceNode>> = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT k.node_id, n.id, n.title FROM node_knowers k
             JOIN nodes n ON n.id = k.knower_id
             WHERE k.node_id IN ({marks}) ORDER BY k.node_id, n.id"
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
            let (node_id, knower) = row.map_err(|e| classify(path, e))?;
            by_node.entry(node_id).or_default().push(knower);
        }
    }
    Ok(by_node)
}

/// Sets each Node's secrets, its Stub flag and its Known by (ADR 0034). The hook and traits decide the rest of the Stub
/// rule: a Node is a Stub only while it holds no secret at all. Called by every loader that builds Nodes.
pub(crate) fn attach(
    conn: &Connection,
    path: &Path,
    nodes: &mut [Node],
) -> Result<(), EngineError> {
    let ids: Vec<i64> = nodes.iter().map(|n| n.id).collect();
    let mut by_node = rows_of_many(conn, path, &ids)?;
    attach_knowers(conn, path, &mut by_node)?;
    let scopes = stored_scopes(conn, path, &ids)?;
    let mut who_knows = knowers_of_many(conn, path, &ids)?;
    for node in nodes.iter_mut() {
        let secrets = by_node.remove(&node.id).unwrap_or_default();
        node.stub = node.stub && secrets.is_empty();
        node.secrets = secrets;
        let (scope, being_hidden) = scopes
            .get(&node.id)
            .copied()
            .unwrap_or((KnownByScope::Nobody, false));
        let named = who_knows.remove(&node.id).unwrap_or_default();
        node.known_by = Some(effective_known_by(scope, being_hidden, named));
    }
    Ok(())
}

/// The stored scope and being-hidden flag of each of these Nodes, as the rows hold them. One query per chunk of ids.
fn stored_scopes(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, (KnownByScope, bool)>, EngineError> {
    let mut found = HashMap::new();
    for chunk in ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql =
            format!("SELECT id, known_by_scope, being_hidden FROM nodes WHERE id IN ({marks})");
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |row| {
                let scope_text: String = row.get(1)?;
                let scope = scope_from_text(&scope_text).unwrap_or(KnownByScope::Nobody);
                Ok((row.get::<_, i64>(0)?, (scope, row.get::<_, bool>(2)?)))
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (id, value) = row.map_err(|e| classify(path, e))?;
            found.insert(id, value);
        }
    }
    Ok(found)
}

/// The Node ids among these that are not known to everyone (ADR 0034, amendment of 2026-12-30): the one rule for "this
/// Node is secret" in the View as filter. One query per chunk of ids, so a Node's Edges can be checked together.
pub(crate) fn secret_ids_of(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashSet<i64>, EngineError> {
    let mut found = HashSet::new();
    for chunk in ids.chunks(CHUNK) {
        let marks = vec!["?"; chunk.len()].join(",");
        let sql =
            format!("SELECT id FROM nodes WHERE known_by_scope <> 'everyone' AND id IN ({marks})");
        let args: Vec<Value> = chunk.iter().map(|id| Value::Integer(*id)).collect();
        let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(args.iter()), |row| {
                row.get::<_, i64>(0)
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            found.insert(row.map_err(|e| classify(path, e))?);
        }
    }
    Ok(found)
}

/// The Known by of each of these Nodes, as the engine reads it. A Node that is gone has no entry. One query per chunk of
/// ids for the scopes, and one for the knowers.
pub(crate) fn known_by_of_nodes(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
) -> Result<HashMap<i64, KnownBy>, EngineError> {
    let scopes = stored_scopes(conn, path, ids)?;
    let mut who_knows = knowers_of_many(conn, path, ids)?;
    Ok(scopes
        .into_iter()
        .map(|(id, (scope, being_hidden))| {
            let named = who_knows.remove(&id).unwrap_or_default();
            (id, effective_known_by(scope, being_hidden, named))
        })
        .collect())
}

/// The Known by a Node has, as the engine reads it: its stored scope and flag with the Nodes that know it.
pub(crate) fn known_by_of_node(
    conn: &Connection,
    path: &Path,
    node_id: i64,
) -> Result<KnownBy, EngineError> {
    let (scope_text, being_hidden): (String, bool) = conn
        .query_row(
            "SELECT known_by_scope, being_hidden FROM nodes WHERE id = ?1",
            params![node_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| classify(path, e))?;
    let scope = scope_from_text(&scope_text).unwrap_or(KnownByScope::Nobody);
    let named = knowers_of_many(conn, path, &[node_id])?
        .remove(&node_id)
        .unwrap_or_default();
    Ok(effective_known_by(scope, being_hidden, named))
}

/// Sets who knows a Node (ADR 0034, amendment of 2026-12-30). One Undo step. `Some` needs at least one knower, and each
/// knower must be a Node. `Everyone` and `Nobody` drop any knowers and the being-hidden flag. Nothing is saved when refused.
pub fn set_node_known_by(
    path: &Path,
    node_id: i64,
    content: KnownByContent,
) -> Result<KnownBy, EngineError> {
    crate::undo::write_world(path, None, |tx| {
        let title = crate::title_of(tx, path, node_id)?;
        let (scope, being_hidden, knowers) = validated_known_by(tx, path, &content)?;
        store_node_known_by(tx, path, node_id, (scope, being_hidden, &knowers))?;
        let known = known_by_of_node(tx, path, node_id)?;
        Ok((known, format!("Set who knows {title}")))
    })
}

/// Stores a Node's Known by inside the caller's write. A choice that means what the Node already means (its effective
/// Known by, so a Some with no knowers is Nobody) writes nothing, which records no Undo step and keeps the redo.
pub(crate) fn store_node_known_by(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
    (scope, being_hidden, knowers): (KnownByScope, bool, &[i64]),
) -> Result<(), EngineError> {
    let now = known_by_of_node(tx, path, node_id)?;
    let now_knowers: Vec<i64> = now.knowers.iter().map(|k| k.id).collect();
    let same =
        now.scope == scope && now.being_hidden == being_hidden && now_knowers.as_slice() == knowers;
    if same {
        return Ok(());
    }
    tx.execute(
        "UPDATE nodes SET known_by_scope = ?2, being_hidden = ?3 WHERE id = ?1",
        params![node_id, scope_text(scope), being_hidden],
    )
    .map_err(|e| classify(path, e))?;
    write_node_knowers(tx, path, node_id, knowers)
}

/// What an Audience may read of a Node (ADR 0034): only the secrets it knows, no Known by, and the Stub flag over what
/// is left. A secret is known to an Audience when it is Everyone or the Audience is one of its knowers. Without an
/// Audience the Node is left whole. Used by every query that takes a View as filter.
pub(crate) fn for_audience(node: &mut Node, audience: Option<i64>) {
    let Some(who) = audience else { return };
    node.secrets.retain(|s| {
        s.known_by.as_ref().is_some_and(|k| {
            k.scope == KnownByScope::Everyone || k.knowers.iter().any(|n| n.id == who)
        })
    });
    for secret in &mut node.secrets {
        secret.known_by = None;
    }
    node.known_by = None;
    node.stub = node.hook.is_empty() && node.traits.is_empty() && node.secrets.is_empty();
}

/// Makes the Known by list of a Node exactly these Nodes, inside the caller's write. Every knower must be a Node.
/// Only the rows that differ are changed, so undo replays the change exactly.
pub(crate) fn write_node_knowers(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
    knower_ids: &[i64],
) -> Result<(), EngineError> {
    let mut wanted = knower_ids.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    for &knower in &wanted {
        require_node(tx, path, knower)?;
    }
    let current = knower_ids_of(tx, path, node_id)?;
    for knower in current.iter().filter(|k| !wanted.contains(k)) {
        tx.execute(
            "DELETE FROM node_knowers WHERE node_id = ?1 AND knower_id = ?2",
            params![node_id, knower],
        )
        .map_err(|e| classify(path, e))?;
    }
    for knower in wanted.iter().filter(|k| !current.contains(k)) {
        tx.execute(
            "INSERT INTO node_knowers (node_id, knower_id) VALUES (?1, ?2)",
            params![node_id, knower],
        )
        .map_err(|e| classify(path, e))?;
    }
    Ok(())
}

/// The ids of the Nodes that know a Node, lowest first. Empty means nobody.
pub(crate) fn knower_ids_of(
    conn: &Connection,
    path: &Path,
    node_id: i64,
) -> Result<Vec<i64>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT knower_id FROM node_knowers WHERE node_id = ?1 ORDER BY knower_id")
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![node_id], |row| row.get(0))
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<Vec<i64>>>()
        .map_err(|e| classify(path, e))
}

/// Writes the Node's whole secret list, with each secret's Known by (ADR 0034). The list is the whole truth: an entry with
/// an id changes that secret, an entry without one is new, a stored secret missing from the list is deleted with its
/// knowers, and the position follows the list. Blank text drops the entry, whatever its Known by says. Checks run before
/// anything is written: an id that is not a secret of this Node or that the list names twice, then each kept entry's
/// Known by (`Some` needs a knower, and each knower must be a Node). Everyone and Nobody drop any knowers and the flag.
/// A secret whose text and Known by are as stored is not written, so a save that changes nothing records no step.
pub(crate) fn write_list(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
    list: &[SecretEntry],
) -> Result<(), EngineError> {
    let mut stored_map = rows_of_many(tx, path, &[node_id])?;
    attach_knowers(tx, path, &mut stored_map)?;
    let stored = stored_map.remove(&node_id).unwrap_or_default();
    let mut named = HashSet::new();
    for entry in list {
        if let Some(id) = entry.id {
            let ours = stored.iter().any(|s| s.id == id);
            if !ours || !named.insert(id) {
                return Err(EngineError::SecretNotFound(id));
            }
        }
    }
    let kept: Vec<&SecretEntry> = list.iter().filter(|e| !e.text.trim().is_empty()).collect();
    let mut wanted = Vec::with_capacity(kept.len());
    for entry in &kept {
        wanted.push(validated_known_by(tx, path, &entry.known_by)?);
    }

    let keep: HashSet<i64> = kept.iter().filter_map(|e| e.id).collect();
    for secret in stored.iter().filter(|s| !keep.contains(&s.id)) {
        tx.execute("DELETE FROM secrets WHERE id = ?1", params![secret.id])
            .map_err(|e| classify(path, e))?;
    }
    for (position, (entry, (scope, being_hidden, knowers))) in kept.iter().zip(&wanted).enumerate()
    {
        let position = position as i64;
        let text = entry.text.trim();
        let scope_word = scope_text(*scope);
        match entry.id {
            Some(id) => {
                let Some(current) = stored.iter().find(|s| s.id == id) else {
                    return Err(EngineError::SecretNotFound(id));
                };
                let text = if current.text.trim() == text {
                    current.text.as_str()
                } else {
                    text
                };
                let now = current.known_by.as_ref();
                let same_known_by =
                    now.is_some_and(|k| k.scope == *scope && (k.being_hidden == *being_hidden));
                if current.position != position || current.text != text || !same_known_by {
                    tx.execute(
                        "UPDATE secrets SET text = ?1, position = ?2, known_by_scope = ?3, being_hidden = ?4
                         WHERE id = ?5",
                        params![text, position, scope_word, being_hidden, id],
                    )
                    .map_err(|e| classify(path, e))?;
                }
                write_knowers(tx, path, id, knowers)?;
            }
            None => {
                tx.execute(
                    "INSERT INTO secrets (node_id, position, text, known_by_scope, being_hidden)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![node_id, position, text, scope_word, being_hidden],
                )
                .map_err(|e| classify(path, e))?;
                let id = tx.last_insert_rowid();
                write_knowers(tx, path, id, knowers)?;
            }
        }
    }
    Ok(())
}

/// Checks one secret's Known by before a write and returns what is stored: the scope, the flag, and the knowers sorted
/// and each once. `Some` needs a knower, and each knower must be a Node.
fn validated_known_by(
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
