//! Edge Time State and Certainty (ADR 0004). An Edge is flipped in place. Each command runs through
//! the shared write path, so it is one undo step and one revision. A list is one step. An unknown id
//! fails the whole call before anything is written. Setting an Edge to the state it already has is
//! not a change: nothing is written, the revision does not move and no step is recorded (the same
//! rule as `set_edge_containment`).

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection};

use super::undo::write_world;
use super::{classify, load_edge, Certainty, Edge, EngineError, TimeState};

/// The column and stored value an Edge state command writes, and the word its undo label uses.
#[derive(Clone, Copy)]
struct Field {
    column: &'static str,
    value: &'static str,
    word: &'static str,
}

fn time_field(state: TimeState) -> Field {
    match state {
        TimeState::Current => Field {
            column: "time_state",
            value: "current",
            word: "current",
        },
        TimeState::Past => Field {
            column: "time_state",
            value: "past",
            word: "past",
        },
    }
}

fn certainty_field(state: Certainty) -> Field {
    match state {
        Certainty::Canon => Field {
            column: "certainty",
            value: "canon",
            word: "canon",
        },
        Certainty::Rumor => Field {
            column: "certainty",
            value: "rumor",
            word: "rumor",
        },
    }
}

/// Sets an Edge to past or current. Returns the saved Edge.
pub fn set_edge_time_state(path: &Path, id: i64, state: TimeState) -> Result<Edge, EngineError> {
    set_states(path, &[id], time_field(state)).map(first)
}

/// Sets an Edge to canon or rumor. Returns the saved Edge.
pub fn set_edge_certainty(path: &Path, id: i64, state: Certainty) -> Result<Edge, EngineError> {
    set_states(path, &[id], certainty_field(state)).map(first)
}

/// Sets every listed Edge to past or current in one step. Returns the Edges in the order given
/// (each id once). Edges already in that state are left as they are.
pub fn set_edges_time_state(
    path: &Path,
    ids: &[i64],
    state: TimeState,
) -> Result<Vec<Edge>, EngineError> {
    set_states(path, ids, time_field(state))
}

/// Sets every listed Edge to canon or rumor in one step. Returns the Edges in the order given.
pub fn set_edges_certainty(
    path: &Path,
    ids: &[i64],
    state: Certainty,
) -> Result<Vec<Edge>, EngineError> {
    set_states(path, ids, certainty_field(state))
}

fn first(mut edges: Vec<Edge>) -> Edge {
    edges.remove(0)
}

fn set_states(path: &Path, ids: &[i64], field: Field) -> Result<Vec<Edge>, EngineError> {
    let mut unique: Vec<i64> = Vec::new();
    let mut seen = HashSet::new();
    for &id in ids {
        if seen.insert(id) {
            unique.push(id);
        }
    }
    if unique.is_empty() {
        return Ok(Vec::new());
    }
    // Checked on a plain connection first: a call that changes nothing is not a write at all.
    {
        let conn = super::connect(path)?;
        if changed_ids(&conn, path, &unique, field)?.is_empty() {
            return unique
                .iter()
                .map(|&id| load_edge(&conn, path, id))
                .collect();
        }
    }
    write_world(path, None, |tx| {
        let changed = changed_ids(tx, path, &unique, field)?;
        for &id in &changed {
            tx.execute(
                &format!("UPDATE edges SET {} = ?1 WHERE id = ?2", field.column),
                params![field.value, id],
            )
            .map_err(|e| classify(path, e))?;
        }
        let edges = unique
            .iter()
            .map(|&id| load_edge(tx, path, id))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((edges, mark_label(changed.len(), field.word)))
    })
}

/// The ids whose stored value differs from the target. An id that is not an Edge is an error.
fn changed_ids(
    conn: &Connection,
    path: &Path,
    ids: &[i64],
    field: Field,
) -> Result<Vec<i64>, EngineError> {
    let mut changed = Vec::new();
    for &id in ids {
        let current: String = match conn.query_row(
            &format!("SELECT {} FROM edges WHERE id = ?1", field.column),
            params![id],
            |row| row.get(0),
        ) {
            Ok(value) => value,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(EngineError::EdgeNotFound(id)),
            Err(e) => return Err(classify(path, e)),
        };
        if current != field.value {
            changed.push(id);
        }
    }
    Ok(changed)
}

fn mark_label(count: usize, word: &str) -> String {
    if count == 1 {
        format!("Mark Edge {word}")
    } else {
        format!("Mark {count} Edges {word}")
    }
}
