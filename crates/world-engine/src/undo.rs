//! Undo and redo (ADR 0020). Every writing command runs through `write_world`, which records the
//! row-level changes made inside its transaction (temp triggers on the data tables fill a
//! connection-local journal) and pushes them as one step onto an in-process stack kept per World.
//! Undo and redo replay recorded changes on a connection without the journal, so they are never
//! recorded as steps themselves.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use super::checkpoint::{self, CheckpointOutcome};
use super::{bump_revision, classify, connect, EngineError};

/// The most steps kept per World; the oldest are dropped first.
const UNDO_LIMIT: usize = 500;
/// Edits with the same group key closer together than this (milliseconds) are one step.
const GROUP_WINDOW_MS: u64 = 1_500;

/// The labels of the steps the next undo and redo would take back or reapply. None when there is none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
}

struct TableSpec {
    name: &'static str,
    columns: &'static [&'static str],
    key: &'static [&'static str],
}

/// The tables that hold World content. Hop buttons (view preferences), the meta table (which holds
/// the revision) and the full-text index (kept by its own triggers) are not journaled.
const JOURNALED: [TableSpec; 18] = [
    TableSpec {
        name: "nodes",
        columns: &["id", "title", "hook", "traits"],
        key: &["id"],
    },
    TableSpec {
        name: "secrets",
        columns: &[
            "id",
            "node_id",
            "position",
            "text",
            "known_by_scope",
            "being_hidden",
        ],
        key: &["id"],
    },
    TableSpec {
        name: "secret_knowers",
        columns: &["secret_id", "node_id"],
        key: &["secret_id", "node_id"],
    },
    TableSpec {
        name: "node_knowers",
        columns: &["node_id", "knower_id"],
        key: &["node_id", "knower_id"],
    },
    TableSpec {
        name: "labels",
        columns: &["id", "name", "builtin"],
        key: &["id"],
    },
    TableSpec {
        name: "node_labels",
        columns: &["node_id", "label_id"],
        key: &["node_id", "label_id"],
    },
    TableSpec {
        name: "edges",
        columns: &[
            "id",
            "source",
            "target",
            "predicate",
            "time_state",
            "certainty",
            "containment",
            "secret",
            "known_by_scope",
            "being_hidden",
            "from_mention",
            "since_year",
            "since_month",
            "since_day",
            "since_precision",
            "since_about",
            "until_year",
            "until_month",
            "until_day",
            "until_precision",
            "until_about",
        ],
        key: &["id"],
    },
    TableSpec {
        name: "secret_edges",
        columns: &["secret_id", "edge_id"],
        key: &["secret_id", "edge_id"],
    },
    TableSpec {
        name: "tiers",
        columns: &["id", "name", "position", "colour_slot"],
        key: &["id"],
    },
    TableSpec {
        name: "tier_labels",
        columns: &["label_id", "tier_id"],
        key: &["label_id"],
    },
    TableSpec {
        name: "dismissed_proposals",
        columns: &["session_node_id", "fingerprint"],
        key: &["session_node_id", "fingerprint"],
    },
    TableSpec {
        name: "calendar",
        columns: &[
            "id",
            "days_per_week",
            "leap_every",
            "leap_month",
            "leap_days",
            "present_year",
            "present_month",
            "present_day",
            "enabled",
        ],
        key: &["id"],
    },
    TableSpec {
        name: "calendar_months",
        columns: &["number", "name", "days", "outside_week"],
        key: &["number"],
    },
    TableSpec {
        name: "calendar_weekdays",
        columns: &["position", "name"],
        key: &["position"],
    },
    TableSpec {
        name: "calendar_renames",
        columns: &[
            "id",
            "kind",
            "number",
            "name",
            "effective_year",
            "effective_month",
            "effective_day",
            "note",
        ],
        key: &["id"],
    },
    TableSpec {
        name: "node_dates",
        columns: &[
            "node_id",
            "start_year",
            "start_month",
            "start_day",
            "start_precision",
            "start_about",
            "end_year",
            "end_month",
            "end_day",
            "end_precision",
            "end_about",
            "repeat_every",
            "repeat_until_year",
            "repeat_until_month",
            "repeat_until_day",
        ],
        key: &["node_id"],
    },
    TableSpec {
        name: "eras",
        columns: &[
            "position",
            "name",
            "start_year",
            "start_month",
            "start_day",
            "epoch",
            "before_label",
            "after_label",
            "year_zero",
            "primary_kind",
            "hook",
            "secret",
            "dm_secret",
        ],
        key: &["position"],
    },
    TableSpec {
        name: "edge_audiences",
        columns: &["edge_id", "node_id"],
        key: &["edge_id", "node_id"],
    },
];

fn spec_of(name: &str) -> Option<&'static TableSpec> {
    JOURNALED.iter().find(|s| s.name == name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Insert,
    Update,
    Delete,
}

/// One row-level change: the row's full before and after values as JSON objects.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    table: &'static str,
    op: Op,
    key: String,
    old: Option<String>,
    new: Option<String>,
}

struct Step {
    label: String,
    changes: Vec<Change>,
    group: Option<String>,
    /// When the step was last edited, on the undo clock.
    edited_at: u64,
}

#[derive(Default)]
pub(crate) struct WorldHistory {
    undo: VecDeque<Step>,
    redo: VecDeque<Step>,
    /// False after an undo or redo, so a following edit never joins the step it came after.
    merge_allowed: bool,
}

/// The undo stacks of every open World. Writes, undo and redo hold it for their whole run, so a
/// restore that holds it too never lands between another write's read and its commit.
pub(crate) fn lock_history() -> MutexGuard<'static, HashMap<PathBuf, WorldHistory>> {
    static HISTORY: OnceLock<Mutex<HashMap<PathBuf, WorldHistory>>> = OnceLock::new();
    HISTORY
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

static CLOCK: Mutex<Option<fn() -> u64>> = Mutex::new(None);

/// Replaces the clock that times edit grouping, in milliseconds. Tests use this to control time.
pub fn set_undo_clock(clock: fn() -> u64) {
    *CLOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(clock);
}

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let custom = *CLOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match custom {
        Some(clock) => clock(),
        None => START.get_or_init(Instant::now).elapsed().as_millis() as u64,
    }
}

/// Connects for a write that will be journaled: the journal table and its triggers exist only on
/// this connection, so nothing else that writes to the file is recorded.
fn connect_recording(path: &Path) -> Result<Connection, EngineError> {
    let conn = connect(path)?;
    let mut sql = String::from(
        "CREATE TEMP TABLE world_journal (
             seq INTEGER PRIMARY KEY,
             tbl TEXT NOT NULL,
             op TEXT NOT NULL,
             key TEXT NOT NULL,
             old TEXT,
             new TEXT
         );",
    );
    for spec in JOURNALED.iter() {
        let t = spec.name;
        let row = |prefix: &str| {
            list(
                spec.columns.iter().map(|c| format!("'{c}', {prefix}.{c}")),
                ", ",
            )
        };
        let key = |prefix: &str| {
            list(
                spec.key
                    .iter()
                    .map(|k| format!("CAST({prefix}.{k} AS TEXT)")),
                " || ':' || ",
            )
        };
        sql += &format!(
            "CREATE TEMP TRIGGER journal_{t}_insert AFTER INSERT ON {t} BEGIN
                 INSERT INTO world_journal (tbl, op, key, old, new)
                 VALUES ('{t}', 'insert', {}, NULL, json_object({})); END;
             CREATE TEMP TRIGGER journal_{t}_delete AFTER DELETE ON {t} BEGIN
                 INSERT INTO world_journal (tbl, op, key, old, new)
                 VALUES ('{t}', 'delete', {}, json_object({}), NULL); END;
             CREATE TEMP TRIGGER journal_{t}_update AFTER UPDATE ON {t} BEGIN
                 INSERT INTO world_journal (tbl, op, key, old, new)
                 VALUES ('{t}', 'update', {}, json_object({}), json_object({})); END;",
            key("new"),
            row("new"),
            key("old"),
            row("old"),
            key("new"),
            row("old"),
            row("new"),
        );
    }
    conn.execute_batch(&sql).map_err(|e| classify(path, e))?;
    Ok(conn)
}

fn list(items: impl Iterator<Item = String>, separator: &str) -> String {
    items.collect::<Vec<_>>().join(separator)
}

/// Runs a writing command in one transaction on a journaled connection, bumps the revision inside
/// it, and records its changes as one step (joined to the previous step when it is a grouped edit
/// of the same field). `change` returns the command's result and the step's label. A failed
/// command writes nothing and records nothing. A command that changes no rows records no step.
pub(crate) fn write_world<T>(
    path: &Path,
    group: Option<&str>,
    change: impl FnOnce(&Transaction) -> Result<(T, String), EngineError>,
) -> Result<T, EngineError> {
    let mut histories = lock_history();
    checkpoint::before_write(path);
    let mut conn = connect_recording(path)?;
    let tx = conn.transaction().map_err(|e| classify(path, e))?;
    let (value, label) = change(&tx)?;
    bump_revision(&tx, path)?;
    let changes = read_journal(&tx, path)?;
    // The one loop check for every writing command (hardening decision 2): a failure drops `tx`,
    // which rolls the write back.
    super::structure::require_acyclic(&tx, path, &structure_touched(&changes))?;
    tx.commit().map_err(|e| classify(path, e))?;
    if !changes.is_empty() {
        let history = histories.entry(path.to_path_buf()).or_default();
        record(history, label, changes, group, now_ms());
    }
    Ok(value)
}

/// The Edges this write may have made structural or moved within the structure: inserted, or
/// changed in containment flag, Time State, Certainty, source or target.
fn structure_touched(changes: &[Change]) -> Vec<i64> {
    const STRUCTURAL: [&str; 5] = ["containment", "time_state", "certainty", "source", "target"];
    changes
        .iter()
        .filter(|c| c.table == "edges")
        .filter(|c| match (c.op, &c.old, &c.new) {
            (Op::Insert, _, _) => true,
            (Op::Update, Some(old), Some(new)) => {
                let (Ok(old), Ok(new)) = (
                    serde_json::from_str::<serde_json::Value>(old),
                    serde_json::from_str::<serde_json::Value>(new),
                ) else {
                    return true;
                };
                STRUCTURAL.iter().any(|k| old[k] != new[k])
            }
            _ => false,
        })
        .filter_map(|c| c.key.parse().ok())
        .collect()
}

fn read_journal(tx: &Transaction, path: &Path) -> Result<Vec<Change>, EngineError> {
    let mut stmt = tx
        .prepare("SELECT tbl, op, key, old, new FROM world_journal ORDER BY seq")
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    let mut changes = Vec::new();
    for (table, op, key, old, new) in rows {
        let spec = spec_of(&table).ok_or_else(|| EngineError::CorruptWorld(path.to_path_buf()))?;
        let op = match op.as_str() {
            "insert" => Op::Insert,
            "update" => Op::Update,
            _ => Op::Delete,
        };
        absorb(
            &mut changes,
            Change {
                table: spec.name,
                op,
                key,
                old,
                new,
            },
        );
    }
    Ok(changes)
}

/// Adds a change to a step's list. A row already in the list keeps its first before-state and takes
/// the latest after-state; a row that ends where it began is dropped.
fn absorb(changes: &mut Vec<Change>, next: Change) {
    let Some(i) = changes
        .iter()
        .position(|c| c.table == next.table && c.key == next.key)
    else {
        changes.push(next);
        return;
    };
    let first = changes[i].clone();
    let merged = match (first.op, next.op) {
        (Op::Insert, Op::Update) | (Op::Update, Op::Update) => Change {
            new: next.new,
            ..first
        },
        (Op::Insert, Op::Delete) => {
            changes.remove(i);
            return;
        }
        (Op::Update, Op::Delete) => Change {
            op: Op::Delete,
            new: None,
            ..first
        },
        (Op::Delete, Op::Insert) => Change {
            op: Op::Update,
            new: next.new,
            ..first
        },
        _ => {
            changes.push(next);
            return;
        }
    };
    if merged.op == Op::Update && merged.old == merged.new {
        changes.remove(i);
    } else {
        changes[i] = merged;
    }
}

fn record(
    history: &mut WorldHistory,
    label: String,
    changes: Vec<Change>,
    group: Option<&str>,
    now: u64,
) {
    history.redo.clear();
    if let (Some(key), true) = (group, history.merge_allowed) {
        if let Some(top) = history.undo.back_mut() {
            if top.group.as_deref() == Some(key)
                && now.saturating_sub(top.edited_at) <= GROUP_WINDOW_MS
            {
                for change in changes {
                    absorb(&mut top.changes, change);
                }
                top.edited_at = now;
                if top.changes.is_empty() {
                    history.undo.pop_back();
                }
                return;
            }
        }
    }
    history.undo.push_back(Step {
        label,
        changes,
        group: group.map(str::to_string),
        edited_at: now,
    });
    if history.undo.len() > UNDO_LIMIT {
        history.undo.pop_front();
    }
    history.merge_allowed = true;
}

/// The SQL that writes or matches one row of a table. Parameter 1 is the row as a JSON object.
fn replay_sql(spec: &TableSpec, op: Op) -> String {
    let t = spec.name;
    let value = |c: &str| format!("json_extract(?1, '$.{c}')");
    let keys = list(
        spec.key.iter().map(|k| format!("{k} = {}", value(k))),
        " AND ",
    );
    match op {
        Op::Insert => format!(
            "INSERT INTO {t} ({}) VALUES ({})",
            list(spec.columns.iter().map(|c| c.to_string()), ", "),
            list(spec.columns.iter().map(|c| value(c)), ", ")
        ),
        Op::Delete => format!("DELETE FROM {t} WHERE {keys}"),
        Op::Update => format!(
            "UPDATE {t} SET {} WHERE {keys}",
            list(
                spec.columns.iter().map(|c| format!("{c} = {}", value(c))),
                ", "
            )
        ),
    }
}

/// Applies a step's changes to the file. `forward` reapplies them (redo); otherwise they are
/// inverted and applied in reverse order (undo). Foreign keys are checked at commit, so a Node
/// and the Edges that point at it can come back in either order.
fn replay(
    tx: &Transaction,
    path: &Path,
    changes: &[Change],
    forward: bool,
) -> Result<(), EngineError> {
    tx.execute_batch("PRAGMA defer_foreign_keys = ON")
        .map_err(|e| classify(path, e))?;
    let mut ordered: Vec<&Change> = changes.iter().collect();
    if !forward {
        ordered.reverse();
    }
    for change in ordered {
        let spec =
            spec_of(change.table).ok_or_else(|| EngineError::CorruptWorld(path.to_path_buf()))?;
        let (op, state) = match (forward, change.op) {
            (true, Op::Insert) | (true, Op::Update) => (change.op, change.new.as_deref()),
            (true, Op::Delete) => (Op::Delete, change.old.as_deref()),
            (false, Op::Insert) => (Op::Delete, change.new.as_deref()),
            (false, Op::Update) => (Op::Update, change.old.as_deref()),
            (false, Op::Delete) => (Op::Insert, change.old.as_deref()),
        };
        let state = state.ok_or_else(|| EngineError::CorruptWorld(path.to_path_buf()))?;
        tx.prepare_cached(&replay_sql(spec, op))
            .and_then(|mut stmt| stmt.execute(params![state]))
            .map_err(|e| classify(path, e))?;
    }
    Ok(())
}

fn replay_and_bump(path: &Path, changes: &[Change], forward: bool) -> Result<(), EngineError> {
    let mut conn = connect(path)?;
    let tx = conn.transaction().map_err(|e| classify(path, e))?;
    replay(&tx, path, changes, forward)?;
    // Replay does not go through set_node_labels, so a Label put back or taken away is handled here as well.
    super::embeddings::drop_secret_public_vectors(&tx, path, None)?;
    bump_revision(&tx, path)?;
    tx.commit().map_err(|e| classify(path, e))
}

fn labels_of(undo: &VecDeque<Step>, redo: &VecDeque<Step>) -> History {
    History {
        undo_label: undo.back().map(|s| s.label.clone()),
        redo_label: redo.back().map(|s| s.label.clone()),
    }
}

/// Takes back the most recent step. Does nothing when there is no step to undo.
pub fn undo(path: &Path) -> Result<History, EngineError> {
    move_step(path, false)
}

/// Reapplies the most recently undone step. Does nothing when there is nothing to redo.
pub fn redo(path: &Path) -> Result<History, EngineError> {
    move_step(path, true)
}

fn move_step(path: &Path, forward: bool) -> Result<History, EngineError> {
    let mut histories = lock_history();
    checkpoint::before_write(path);
    let history = histories.entry(path.to_path_buf()).or_default();
    let WorldHistory {
        undo,
        redo,
        merge_allowed,
    } = history;
    let (from, to): (&mut VecDeque<Step>, &mut VecDeque<Step>) = if forward {
        (&mut *redo, &mut *undo)
    } else {
        (&mut *undo, &mut *redo)
    };
    let Some(step) = from.pop_back() else {
        return Ok(labels_of(undo, redo));
    };
    match replay_and_bump(path, &step.changes, forward) {
        Ok(()) => {
            to.push_back(step);
            *merge_allowed = false;
        }
        Err(e) => {
            from.push_back(step);
            return Err(e);
        }
    }
    Ok(labels_of(undo, redo))
}

/// The labels of the steps the next undo and redo would act on.
pub fn history_labels(path: &Path) -> Result<History, EngineError> {
    let histories = lock_history();
    Ok(match histories.get(path) {
        Some(h) => labels_of(&h.undo, &h.redo),
        None => History::default(),
    })
}

/// Forgets the World's undo and redo steps. Called when the World closes and when it is restored.
pub fn clear_undo_history(path: &Path) {
    lock_history().remove(path);
}

/// Closes a World: its undo and redo steps are forgotten, so the next session starts with none.
pub fn close_world(path: &Path) -> CheckpointOutcome {
    let outcome = checkpoint::checkpoint_changed(path);
    clear_undo_history(path);
    outcome
}
