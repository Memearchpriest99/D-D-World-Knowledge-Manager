//! The in-memory graph: the single traversal engine (ADR 0008). The graph is loaded from SQLite
//! once per World revision and cached in process memory; a write changes the revision, so the
//! next query reloads. SQL is only used to read the Edge rows. Only current, canon Edges are
//! traversed in Phase 1; containment Edges are among them, flagged by `Edge::containment`.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{classify, connect, edge_from_row, load_nodes, require_node, revision_on, Edge, EngineError, Node};

/// How many Worlds keep a loaded graph at once. The least recently used graph is dropped first.
const MAX_CACHED_WORLDS: usize = 4;

/// The most Nodes one neighbourhood request returns. Ask for the next batch with an offset.
pub const NODE_CAP: usize = 500;

/// How far a neighbourhood reaches from its focus: N hops (N of at least 1), or every Node in the
/// focus's connected component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HopLimit {
    Hops(u32),
    All,
}

/// A Node in a neighbourhood and how many hops it is from the focus (0 for the focus itself).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeighbourNode {
    pub node: Node,
    pub hops: u32,
}

/// One batch of the Nodes within a hop range of a focus, with the Edges walked among them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Neighbourhood {
    pub focus_id: i64,
    pub hops: HopLimit,
    /// How many Nodes are within range in all, the focus included, before the cap.
    pub total: usize,
    /// Where this batch starts in the nearest-first order (0 for the first batch).
    pub offset: usize,
    /// How many Nodes this batch returns (at most NODE_CAP).
    pub returned: usize,
    /// True when Nodes within range follow this batch.
    pub truncated: bool,
    /// The focus first (in the first batch), then by distance, then by id.
    pub nodes: Vec<NeighbourNode>,
    /// Walked Edges between two shown Nodes (this batch or an earlier one) that touch this batch,
    /// oldest first. Accumulating every batch gives each walked Edge exactly once; none dangles.
    pub edges: Vec<Edge>,
}

thread_local! {
    /// Node rows loaded by neighbourhood queries on this thread (the test hook for the cap).
    static NODE_ROWS_LOADED: Cell<u64> = const { Cell::new(0) };
}

/// Test hook: Node rows that neighbourhood queries on the calling thread have loaded so far.
#[doc(hidden)]
pub fn neighbourhood_node_rows_loaded() -> u64 {
    NODE_ROWS_LOADED.with(|c| c.get())
}

/// The Nodes within `hops` of `focus_id`, following Edges in both directions: the first batch.
pub fn neighbourhood(path: &Path, focus_id: i64, hops: u32) -> Result<Neighbourhood, EngineError> {
    neighbourhood_page(path, focus_id, HopLimit::Hops(hops), 0)
}

/// The Nodes within `range` of `focus_id`, nearest first, from `offset`, at most NODE_CAP of them.
pub fn neighbourhood_page(path: &Path, focus_id: i64, range: HopLimit, offset: usize) -> Result<Neighbourhood, EngineError> {
    neighbourhood_batch(path, focus_id, range, offset, NODE_CAP)
}

/// The whole range in one batch, with no cap. Test hook: the accumulated pages must equal this.
#[doc(hidden)]
pub fn neighbourhood_uncapped(path: &Path, focus_id: i64, range: HopLimit) -> Result<Neighbourhood, EngineError> {
    neighbourhood_batch(path, focus_id, range, 0, usize::MAX)
}

fn neighbourhood_batch(
    path: &Path,
    focus_id: i64,
    range: HopLimit,
    offset: usize,
    cap: usize,
) -> Result<Neighbourhood, EngineError> {
    let limit = match range {
        HopLimit::Hops(0) => return Err(EngineError::InvalidHopCount(0)),
        HopLimit::Hops(n) => Some(n),
        HopLimit::All => None,
    };
    let mut conn = connect(path)?;
    require_node(&conn, path, focus_id)?;
    let graph = cached_graph(path, &mut conn)?;
    let (distance, walked) = graph.walk(focus_id, limit);

    let total = distance.len();
    let mut ordered: Vec<(u32, i64)> = distance.iter().map(|(&id, &d)| (d, id)).collect();
    ordered.sort();
    // The batch is the Nodes [offset, end); the shown Nodes are everything before `end`.
    let end = offset.saturating_add(cap).min(total);
    let shown: HashSet<i64> = ordered[..end].iter().map(|&(_, id)| id).collect();
    let batch: Vec<(u32, i64)> = ordered[offset.min(end)..end].to_vec();
    let ids: Vec<i64> = batch.iter().map(|&(_, id)| id).collect();
    // Node rows are loaded for this batch only, never for the rest of the range.
    let mut loaded: HashMap<i64, Node> = if ids.is_empty() {
        HashMap::new()
    } else {
        NODE_ROWS_LOADED.with(|c| c.set(c.get() + ids.len() as u64));
        load_nodes(&conn, path, &ids)?
            .into_iter()
            .map(|node| (node.id, node))
            .collect()
    };
    let nodes = batch
        .into_iter()
        .map(|(d, id)| {
            let node = loaded.remove(&id).ok_or(EngineError::NodeNotFound(id))?;
            Ok(NeighbourNode { node, hops: d })
        })
        .collect::<Result<Vec<_>, EngineError>>()?;

    // Every walked Edge between two shown Nodes that touches this batch: each Edge appears in the
    // batch that first shows its later end, so accumulating the batches gives every Edge once.
    let in_batch: HashSet<i64> = ids.into_iter().collect();
    let edges: Vec<Edge> = walked
        .into_iter()
        .map(|i| &graph.edges[i])
        .filter(|e| shown.contains(&e.source) && shown.contains(&e.target))
        .filter(|e| in_batch.contains(&e.source) || in_batch.contains(&e.target))
        .cloned()
        .collect();
    let returned = nodes.len();

    Ok(Neighbourhood {
        focus_id,
        hops: range,
        total,
        offset,
        returned,
        truncated: offset + returned < total,
        nodes,
        edges,
    })
}

/// What identifies a World file apart from its revision. A file replaced or restored by copying
/// changes its length or modification time even when its revision number happens to match.
#[derive(Clone, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    fn read(path: &Path) -> Result<Self, EngineError> {
        let meta = fs::metadata(path)?;
        Ok(FileStamp { len: meta.len(), modified: meta.modified().ok() })
    }
}

struct CachedGraph {
    revision: u64,
    stamp: FileStamp,
    graph: Arc<Graph>,
}

#[derive(Default)]
struct GraphCache {
    /// Least recently used first.
    entries: Vec<(PathBuf, CachedGraph)>,
    /// How many times each World's graph has been loaded this session (the test hook).
    loads: HashMap<PathBuf, u64>,
}

fn lock_cache() -> MutexGuard<'static, GraphCache> {
    static CACHE: OnceLock<Mutex<GraphCache>> = OnceLock::new();
    CACHE
        .get_or_init(|| Mutex::new(GraphCache::default()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The graph for the World at `path`, reused while its revision and file stamp are unchanged.
/// The stamp is read before the revision and the load, so a file swapped mid-query is caught by
/// the next query rather than cached under the wrong key.
fn cached_graph(path: &Path, conn: &mut Connection) -> Result<Arc<Graph>, EngineError> {
    let stamp = FileStamp::read(path)?;
    let revision = revision_on(conn, path)?;
    {
        let mut cache = lock_cache();
        let found = cache
            .entries
            .iter()
            .position(|(p, c)| p == path && c.revision == revision && c.stamp == stamp);
        if let Some(i) = found {
            let entry = cache.entries.remove(i);
            let graph = Arc::clone(&entry.1.graph);
            cache.entries.push(entry);
            return Ok(graph);
        }
    }
    // Load the graph and the revision it belongs to in one read transaction, so they agree.
    let tx = conn.transaction().map_err(|e| classify(path, e))?;
    let loaded_revision = revision_on(&tx, path)?;
    let graph = Arc::new(Graph::load(&tx, path)?);
    tx.commit().map_err(|e| classify(path, e))?;

    let mut cache = lock_cache();
    cache.entries.retain(|(p, _)| p != path);
    cache.entries.push((
        path.to_path_buf(),
        CachedGraph { revision: loaded_revision, stamp, graph: Arc::clone(&graph) },
    ));
    while cache.entries.len() > MAX_CACHED_WORLDS {
        cache.entries.remove(0);
    }
    *cache.loads.entry(path.to_path_buf()).or_insert(0) += 1;
    Ok(graph)
}

/// Test hook: how many times the graph for the World at `path` has been loaded from SQLite.
#[doc(hidden)]
pub fn graph_cache_loads(path: &Path) -> u64 {
    lock_cache().loads.get(path).copied().unwrap_or(0)
}

/// Test hook: how many World graphs the cache currently holds (never more than the bound).
#[doc(hidden)]
pub fn graph_cache_size() -> usize {
    lock_cache().entries.len()
}

/// Every traversable Edge, indexed by the Nodes it touches.
struct Graph {
    edges: Vec<Edge>,
    incident: HashMap<i64, Vec<usize>>,
}

impl Graph {
    fn load(conn: &Connection, path: &Path) -> Result<Self, EngineError> {
        let mut stmt = conn
            .prepare(
                "SELECT id, source, target, predicate, time_state, certainty, containment
                 FROM edges WHERE time_state = 'current' AND certainty = 'canon' ORDER BY id",
            )
            .map_err(|e| classify(path, e))?;
        let edges = stmt
            .query_map([], edge_from_row)
            .map_err(|e| classify(path, e))?
            .collect::<rusqlite::Result<Vec<Edge>>>()
            .map_err(|e| classify(path, e))?;
        let mut incident: HashMap<i64, Vec<usize>> = HashMap::new();
        for (i, edge) in edges.iter().enumerate() {
            incident.entry(edge.source).or_default().push(i);
            incident.entry(edge.target).or_default().push(i);
        }
        Ok(Graph { edges, incident })
    }

    /// Breadth-first walk from `focus`. Returns each reached Node's distance and the
    /// indices of the Edges incident to a Node closer than `limit` (no limit when None).
    fn walk(&self, focus: i64, limit: Option<u32>) -> (HashMap<i64, u32>, Vec<usize>) {
        let mut distance: HashMap<i64, u32> = HashMap::from([(focus, 0)]);
        let mut walked: BTreeSet<usize> = BTreeSet::new();
        let mut queue = VecDeque::from([focus]);
        while let Some(id) = queue.pop_front() {
            let d = distance[&id];
            if limit.is_some_and(|hops| d >= hops) {
                continue;
            }
            for &i in self.incident.get(&id).into_iter().flatten() {
                walked.insert(i);
                let edge = &self.edges[i];
                let other = if edge.source == id { edge.target } else { edge.source };
                if !distance.contains_key(&other) {
                    distance.insert(other, d + 1);
                    queue.push_back(other);
                }
            }
        }
        (distance, walked.into_iter().collect())
    }
}
