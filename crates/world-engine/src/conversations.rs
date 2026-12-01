//! The Lore Assistant's saved conversations (Phase 3 ticket 10, ADR 0023). Each is one row of the World
//! file's `conversations` table: a random id never reused, times, a title, the number of turns, whether any
//! answer read DM Secrets, and the conversation itself as JSON, which the engine stores without reading.
//!
//! These writes are outside the shared write path, like saved hop buttons: not undoable and not counted in
//! the revision. Every write runs with SQLite's `secure_delete` on, so text that is deleted or replaced is
//! overwritten in the file. Deleting a conversation also deletes it from every Checkpoint of the World, and
//! a restore either keeps the conversations the World has at that moment (the default) or takes the
//! Checkpoint's, as the DM chooses (`RestoreChats` in checkpoint.rs).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::{classify, connect, EngineError};

/// What the caller saves: the title shown in the list (the first question), the number of turns, whether
/// any answer read DM Secrets, and the conversation as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRecord {
    pub title: String,
    pub turns: u32,
    pub read_secrets: bool,
    pub body: String,
}

/// A saved conversation as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub created_ms: u64,
    pub updated_ms: u64,
    pub turns: u32,
    /// True once any answer in it read DM Secrets; it stays true.
    pub read_secrets: bool,
}

/// A saved conversation with its JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredConversation {
    pub summary: ConversationSummary,
    pub body: String,
}

/// Every column, in table order, for carrying the rows across a restore.
#[derive(Clone, Debug)]
pub(crate) struct ConversationRow {
    summary: ConversationSummary,
    body: String,
}

const SUMMARY_COLUMNS: &str = "id, title, created_ms, updated_ms, turns, read_secrets";

fn summary_of(row: &Row) -> rusqlite::Result<ConversationSummary> {
    Ok(ConversationSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        created_ms: row.get::<_, i64>(2)?.max(0) as u64,
        updated_ms: row.get::<_, i64>(3)?.max(0) as u64,
        turns: row.get::<_, i64>(4)?.clamp(0, i64::from(u32::MAX)) as u32,
        read_secrets: row.get::<_, i64>(5)? != 0,
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Overwrites deleted and replaced content with zeros on this connection.
fn secure(conn: &Connection, path: &Path) -> Result<(), EngineError> {
    conn.pragma_update(None, "secure_delete", true)
        .map_err(|e| classify(path, e))
}

/// A connection for writing conversations: secure_delete on.
fn connect_secure(path: &Path) -> Result<Connection, EngineError> {
    let conn = connect(path)?;
    secure(&conn, path)?;
    Ok(conn)
}

fn summary_on(
    conn: &Connection,
    path: &Path,
    id: &str,
) -> Result<ConversationSummary, EngineError> {
    conn.query_row(
        &format!("SELECT {SUMMARY_COLUMNS} FROM conversations WHERE id = ?1"),
        params![id],
        summary_of,
    )
    .optional()
    .map_err(|e| classify(path, e))?
    .ok_or_else(|| EngineError::ConversationNotFound(id.to_string()))
}

/// Saves a conversation: a new one when `id` is None, else the one with that id. Its updated time is later
/// than every other conversation's, so the list shows it first. The secrets mark only ever turns on.
/// Not undoable and does not move the revision.
pub fn save_conversation(
    path: &Path,
    id: Option<&str>,
    record: &ConversationRecord,
) -> Result<ConversationSummary, EngineError> {
    // Held like a write, so a save never lands in a file that a restore is replacing.
    let _histories = super::undo::lock_history();
    let conn = connect_secure(path)?;
    let latest: Option<i64> = conn
        .query_row("SELECT MAX(updated_ms) FROM conversations", [], |r| {
            r.get(0)
        })
        .map_err(|e| classify(path, e))?;
    let stamp = (now_ms() as i64).max(latest.map_or(0, |l| l + 1));
    let turns = i64::from(record.turns);
    let id = match id {
        Some(id) => {
            let changed = conn
                .execute(
                    "UPDATE conversations SET updated_ms = ?2, title = ?3, turns = ?4,
                         read_secrets = MAX(read_secrets, ?5), body = ?6
                     WHERE id = ?1",
                    params![
                        id,
                        stamp,
                        record.title,
                        turns,
                        record.read_secrets,
                        record.body
                    ],
                )
                .map_err(|e| classify(path, e))?;
            if changed == 0 {
                return Err(EngineError::ConversationNotFound(id.to_string()));
            }
            id.to_string()
        }
        None => {
            let id = super::checkpoint::random_uuid()?;
            conn.execute(
                "INSERT INTO conversations (id, created_ms, updated_ms, title, turns, read_secrets, body)
                 VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6)",
                params![id, stamp, record.title, turns, record.read_secrets, record.body],
            )
            .map_err(|e| classify(path, e))?;
            id
        }
    };
    summary_on(&conn, path, &id)
}

/// The saved conversations, most recently updated first.
pub fn list_conversations(path: &Path) -> Result<Vec<ConversationSummary>, EngineError> {
    let conn = connect(path)?;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM conversations ORDER BY updated_ms DESC, id"
        ))
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], summary_of)
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    Ok(rows)
}

/// One saved conversation with its JSON.
pub fn load_conversation(path: &Path, id: &str) -> Result<StoredConversation, EngineError> {
    let conn = connect(path)?;
    let summary = summary_on(&conn, path, id)?;
    let body: String = conn
        .query_row(
            "SELECT body FROM conversations WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(StoredConversation { summary, body })
}

/// Deletes a conversation from the World file and from every Checkpoint of the World, overwriting its text
/// in each. Not undoable. A Checkpoint that cannot be cleaned is reported after the others are tried.
pub fn delete_conversation(path: &Path, id: &str) -> Result<(), EngineError> {
    let _histories = super::undo::lock_history();
    let conn = connect_secure(path)?;
    let removed = conn
        .execute("DELETE FROM conversations WHERE id = ?1", params![id])
        .map_err(|e| classify(path, e))?;
    drop(conn);
    if removed == 0 {
        return Err(EngineError::ConversationNotFound(id.to_string()));
    }
    let mut failed = None;
    for checkpoint in super::checkpoint::checkpoint_files(path)? {
        if let Err(e) = scrub_checkpoint(&checkpoint, id) {
            failed.get_or_insert((checkpoint, e.to_string()));
        }
    }
    match failed {
        None => Ok(()),
        Some((checkpoint, reason)) => {
            Err(EngineError::ConversationScrubFailed { checkpoint, reason })
        }
    }
}

/// Deletes the conversation from one Checkpoint copy, if that copy has it. A copy older than schema 10
/// has no conversation table and is left alone.
fn scrub_checkpoint(file: &Path, id: &str) -> Result<(), EngineError> {
    let conn = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| classify(file, e))?;
    if !has_conversations(&conn, file)? {
        return Ok(());
    }
    secure(&conn, file)?;
    conn.execute("DELETE FROM conversations WHERE id = ?1", params![id])
        .map_err(|e| classify(file, e))?;
    Ok(())
}

fn has_conversations(conn: &Connection, path: &Path) -> Result<bool, EngineError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'conversations'",
            [],
            |r| r.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(count > 0)
}

/// Every conversation of the World, for carrying across a restore. The caller holds the history lock.
pub(crate) fn read_all(path: &Path) -> Result<Vec<ConversationRow>, EngineError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| classify(path, e))?;
    if !has_conversations(&conn, path)? {
        return Ok(Vec::new());
    }
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {SUMMARY_COLUMNS}, body FROM conversations"
        ))
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ConversationRow {
                summary: summary_of(row)?,
                body: row.get(6)?,
            })
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    Ok(rows)
}

/// Replaces the restored World's conversations with the ones carried from the World it replaced, in one
/// transaction, so a restore that keeps the current chats neither loses a newer conversation nor brings
/// back a deleted one.
pub(crate) fn replace_all(path: &Path, rows: &[ConversationRow]) -> Result<(), EngineError> {
    let _histories = super::undo::lock_history();
    let mut conn = connect_secure(path)?;
    let tx = conn.transaction().map_err(|e| classify(path, e))?;
    tx.execute("DELETE FROM conversations", [])
        .map_err(|e| classify(path, e))?;
    for row in rows {
        let s = &row.summary;
        tx.execute(
            "INSERT INTO conversations (id, created_ms, updated_ms, title, turns, read_secrets, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                s.id,
                s.created_ms as i64,
                s.updated_ms as i64,
                s.title,
                i64::from(s.turns),
                s.read_secrets,
                row.body
            ],
        )
        .map_err(|e| classify(path, e))?;
    }
    tx.commit().map_err(|e| classify(path, e))
}
