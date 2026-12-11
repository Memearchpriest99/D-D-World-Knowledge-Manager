//! The loop rule for containment (ADRs 0015, 0016), enforced once for every writing command.
//!
//! Only current, canon containment Edges are structural. After a write, `undo::write_world` hands
//! this module the Edges the write touched; any touched structural Edge that closes a loop among
//! the structural Edges refuses the write, which is rolled back with the blocking chain in the
//! message. Undo and redo do not come through here: they return to a state that was valid.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use rusqlite::Connection;

use super::{classify, title_of, EngineError};

/// The columns that decide whether an Edge is structural, and what it joins.
const STRUCTURAL_SQL: &str = "containment = 1 AND time_state = 'current' AND certainty = 'canon'";

/// Refuses the write if any of `touched` (Edge ids) is a structural Edge that closes a loop.
/// The caller passes only Edges whose structure changed in the write.
pub(crate) fn require_acyclic(
    conn: &Connection,
    path: &Path,
    touched: &[i64],
) -> Result<(), EngineError> {
    if touched.is_empty() {
        return Ok(());
    }
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, source, target FROM edges WHERE {STRUCTURAL_SQL}"
        ))
        .map_err(|e| classify(path, e))?;
    let structural: Vec<(i64, i64, i64)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| classify(path, e))?;
    let mut up: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
    for &(id, source, target) in &structural {
        up.entry(source).or_default().push((id, target));
    }
    let touched: HashSet<i64> = touched.iter().copied().collect();
    for &(id, child, container) in structural.iter().filter(|(id, _, _)| touched.contains(id)) {
        if let Some(chain) = blocking_chain(&up, id, child, container) {
            return Err(EngineError::ContainmentLoop {
                child: title_of(conn, path, child)?,
                container: title_of(conn, path, container)?,
                chain: chain
                    .into_iter()
                    .map(|node| title_of(conn, path, node))
                    .collect::<Result<_, _>>()?,
            });
        }
    }
    Ok(())
}

/// The Nodes from `container` up to `child` through structural Edges other than `edge`, shortest
/// first, if the container is already inside the child; `[child]` when the Edge points at itself.
fn blocking_chain(
    up: &HashMap<i64, Vec<(i64, i64)>>,
    edge: i64,
    child: i64,
    container: i64,
) -> Option<Vec<i64>> {
    if child == container {
        return Some(vec![child]);
    }
    let mut came_from: HashMap<i64, i64> = HashMap::new();
    let mut queue = VecDeque::from([container]);
    while let Some(node) = queue.pop_front() {
        for &(id, next) in up.get(&node).into_iter().flatten() {
            if id == edge || next == container || came_from.contains_key(&next) {
                continue;
            }
            came_from.insert(next, node);
            if next == child {
                let mut chain = vec![child];
                let mut at = child;
                while let Some(&before) = came_from.get(&at) {
                    chain.push(before);
                    at = before;
                }
                chain.reverse();
                return Some(chain);
            }
            queue.push_back(next);
        }
    }
    None
}
