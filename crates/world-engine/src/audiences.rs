//! Edges made from session Proposals, and the table of an Edge's knowers (ADR 0028, schema 16). The scope and the
//! being-hidden flag of an Edge's Known by are columns of the Edge, and its knowers are the rows of `edge_audiences`
//! (`known_by.rs` reads and writes both). Writes go through the shared write path (ADR 0020), so undo, redo and
//! Checkpoints carry them.

use std::path::Path;

use rusqlite::{params, Connection, Transaction};

use crate::known_by::{write_known_by, KnownByContent, KnownByScope};
use crate::undo::write_world;
use crate::{
    classify, insert_edge, insert_stub, load_edge, require_node, validate_predicate,
    validate_title, Edge, EngineError,
};

/// Accepts a session Proposal's new Edge with the Known by the DM reviewed, and a title for a new knower (ADR 0034).
/// What is saved is `known_by` as sent: the engine does not work the start out again. `new_knower` is a title no Node has
/// yet: a Stub is made for it, as a knower of the Edge. It is dropped unless the scope is `some`, so no Stub is made for
/// Everyone or Nobody. The Edge is made as `create_edge` makes it (current, canon, not containment). One undo step;
/// nothing is saved when refused, a new Stub included.
pub fn accept_session_edge_known_by(
    path: &Path,
    source: i64,
    target: i64,
    predicate: &str,
    known_by: KnownByContent,
    new_knower: Option<&str>,
) -> Result<Edge, EngineError> {
    let predicate = validate_predicate(predicate)?;
    if source == target {
        return Err(EngineError::SelfLoop);
    }
    let new_knower = new_knower
        .map(str::trim)
        .filter(|t| !t.is_empty() && known_by.scope == KnownByScope::Some)
        .map(validate_title)
        .transpose()?;
    write_world(path, None, |tx| {
        require_node(tx, path, source)?;
        require_node(tx, path, target)?;
        let mut content = known_by;
        if let Some(title) = &new_knower {
            content.knower_ids.push(audience_node(tx, path, title)?);
        }
        let made = insert_edge(tx, path, source, target, &predicate, false)?;
        write_known_by(tx, path, made.id, &content)?;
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
