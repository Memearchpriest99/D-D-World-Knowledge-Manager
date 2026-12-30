//! The in-memory graph: the single traversal engine (ADR 0008). The graph is loaded from SQLite
//! once per World revision and cached in process memory; a write changes the revision, so the
//! next query reloads. SQL is only used to read the Edge rows. The cache holds every Edge with its
//! Time State and Certainty; each query applies an `EdgeFilter`, and each filter's index is built
//! once per cached graph.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::calendar::CalendarDate;
use crate::dates::{self, Timeline};
use crate::known_by::{known_by_columns, KnownByLevel};
use crate::secrets::for_audience;
use crate::tiers::{place_nodes, NodeTier, TierRef};
use crate::{
    classify, connect, edge_from_row, load_nodes, require_node, revision_on, Certainty, Edge,
    EngineError, Node, TimeState,
};

/// How many Worlds keep a loaded graph at once. The least recently used graph is dropped first.
const MAX_CACHED_WORLDS: usize = 4;

/// How many filtered Views one cached graph keeps: those of a filter with an "as of" date or an audience. A scrubbed
/// date or an audience change adds one, and the oldest is dropped first, so the cache stays small.
const MAX_FILTERED_VIEWS: usize = 8;

/// The most Nodes one neighbourhood request returns. Ask for the next batch with an offset.
pub const NODE_CAP: usize = 500;

/// How far a neighbourhood reaches from its focus: N hops (N of at least 1), or every Node in the
/// focus's connected component.
///
/// Wire form (the UI's hop buttons and Tree levels): a number of hops, or the word `all`. Input takes
/// a number, or `all` in any case, and refuses any other word with the same message the UI shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopLimit {
    Hops(u32),
    All,
}

impl Serialize for HopLimit {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            HopLimit::Hops(n) => serializer.serialize_u32(*n),
            HopLimit::All => serializer.serialize_str("all"),
        }
    }
}

impl<'de> Deserialize<'de> for HopLimit {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Count(u32),
            Word(String),
        }
        match Wire::deserialize(deserializer)? {
            Wire::Count(n) => Ok(HopLimit::Hops(n)),
            Wire::Word(word) if word.eq_ignore_ascii_case("all") => Ok(HopLimit::All),
            Wire::Word(word) => Err(serde::de::Error::custom(format!(
                "Hops must be a number or \"all\", not \"{word}\"."
            ))),
        }
    }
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
    neighbourhood_page(
        path,
        focus_id,
        HopLimit::Hops(hops),
        0,
        EdgeFilter::default(),
    )
}

/// The Nodes within `range` of `focus_id`, nearest first, from `offset`, at most NODE_CAP of them.
pub fn neighbourhood_page(
    path: &Path,
    focus_id: i64,
    range: HopLimit,
    offset: usize,
    filter: EdgeFilter,
) -> Result<Neighbourhood, EngineError> {
    neighbourhood_batch(path, focus_id, range, offset, filter, NODE_CAP)
}

/// The whole range in one batch, with no cap. Test hook: the accumulated pages must equal this.
#[doc(hidden)]
pub fn neighbourhood_uncapped(
    path: &Path,
    focus_id: i64,
    range: HopLimit,
    filter: EdgeFilter,
) -> Result<Neighbourhood, EngineError> {
    neighbourhood_batch(path, focus_id, range, 0, filter, usize::MAX)
}

fn neighbourhood_batch(
    path: &Path,
    focus_id: i64,
    range: HopLimit,
    offset: usize,
    filter: EdgeFilter,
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
    let view = graph.view(filter);
    // A focus the Audience may not see shows nothing, as the hidden focus of a tree does (ADR 0034).
    let (distance, walked): (HashMap<i64, u32>, Vec<usize>) =
        if graph.secret_hidden(focus_id, filter.audience) {
            (HashMap::new(), Vec::new())
        } else {
            graph.walk(&view, focus_id, limit)
        };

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
            let mut node = loaded.remove(&id).ok_or(EngineError::NodeNotFound(id))?;
            for_audience(&mut node, filter.audience);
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
        .map(|e| as_seen_by(e, filter.audience))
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
        Ok(FileStamp {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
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

/// Drops the cached graph of a World, so the next query loads it again (used after a restore).
pub(crate) fn forget_cached_graph(path: &Path) {
    lock_cache().entries.retain(|(p, _)| p != path);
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
        CachedGraph {
            revision: loaded_revision,
            stamp,
            graph: Arc::clone(&graph),
        },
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

/// Which Edges a query sees (ADR 0004). Past Edges are hidden unless `include_past`, and rumored
/// Edges are hidden unless `include_rumors`. The default shows current Edges, rumored ones included.
/// A Node reached only through a hidden Edge is not returned, and hop counts follow the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EdgeFilter {
    pub include_past: bool,
    pub include_rumors: bool,
    /// The "as of a date" view (ADR 0031): when set, an Edge outside its since and until, an Event after the date
    /// and a Period not covering it are left out, and so are the Edges touching them. None when no date is set.
    pub as_of: Option<CalendarDate>,
    /// The "View as" audience (ADR 0028, ticket 01): when set, an Edge is shown only if it has no Audience or its
    /// Audience includes this Node, and a Node with Edges is shown only if some Edge knows it. None shows everything.
    pub audience: Option<i64>,
}

impl Default for EdgeFilter {
    fn default() -> Self {
        EdgeFilter {
            include_past: false,
            include_rumors: true,
            as_of: None,
            audience: None,
        }
    }
}

impl EdgeFilter {
    /// The filter from the optional flags the UI sends. An absent flag takes the default (past Edges
    /// hidden, rumored Edges shown); a present flag is taken as given, whatever the other flag is.
    pub fn from_flags(include_past: Option<bool>, include_rumors: Option<bool>) -> EdgeFilter {
        let default = EdgeFilter::default();
        EdgeFilter {
            include_past: include_past.unwrap_or(default.include_past),
            include_rumors: include_rumors.unwrap_or(default.include_rumors),
            as_of: None,
            audience: None,
        }
    }
}

impl EdgeFilter {
    fn admits(self, edge: &Edge) -> bool {
        (self.include_past || edge.time_state == TimeState::Current)
            && (self.include_rumors || edge.certainty == Certainty::Canon)
    }

    /// Which of the four per-filter indexes this filter uses.
    fn slot(self) -> usize {
        usize::from(self.include_past) * 2 + usize::from(self.include_rumors)
    }
}

/// Every Edge of the World in every state, with every Node id, and one traversal index per filter,
/// each built the first time a query asks for that filter.
struct Graph {
    /// Every Edge, oldest first, whatever its Time State and Certainty.
    edges: Vec<Edge>,
    /// Every Node id, ascending.
    node_ids: Vec<i64>,
    /// The dates the "as of" view reads; None when the World has no calendar.
    timeline: Option<Timeline>,
    /// The Audience Nodes of each Edge that has any, by Edge id, lowest first (ADR 0028). An Edge absent here is
    /// known to everyone. A secret link is always here, with the knowers of its secrets, empty when nobody knows it.
    audiences: HashMap<i64, Vec<i64>>,
    /// The Edges known to nobody (ADR 0034). Not a secret link: one of those has its knowers in `audiences`.
    nobody: HashSet<i64>,
    /// Every Node that is not known to everyone, and the Nodes on its Known by list, lowest id first. A Node absent here is
    /// public. An empty list is nobody (ADR 0034).
    secret_knowers: HashMap<i64, Vec<i64>>,
    /// Every Node that touches at least one Edge, whatever the Edge's state. A Node outside this set has no Edges.
    nodes_with_edges: HashSet<i64>,
    /// The traversal index of each plain filter (no "as of" date, no audience), built once.
    views: [OnceLock<Arc<View>>; 4],
    /// The traversal index of each filter with an "as of" date or an audience, oldest first, at most
    /// MAX_FILTERED_VIEWS. Dropped with the graph, so a write (a new revision) empties it.
    filtered: Mutex<Vec<(EdgeFilter, Arc<View>)>>,
}

/// An Edge as the View as Audience is given it: without its level, which would tell the Audience who else knows it, or
/// that it is hidden (ADR 0034). The DM's view keeps it.
fn as_seen_by(edge: &Edge, audience: Option<i64>) -> Edge {
    let mut seen = edge.clone();
    if audience.is_some() {
        seen.level = None;
    }
    seen
}

/// The traversal indexes for one filter: the Edges it admits, by the Nodes they touch, and the
/// containment relationships among them.
#[derive(Clone)]
struct View {
    incident: HashMap<i64, Vec<usize>>,
    /// Containment children of each container (the sources), oldest Edge first.
    children: HashMap<i64, Vec<i64>>,
    /// Containers of each contained Node (the targets), oldest Edge first.
    containers: HashMap<i64, Vec<i64>>,
    /// Nodes in no containment relationship under this filter, by id.
    unplaced: Vec<i64>,
}

impl Graph {
    fn load(conn: &Connection, path: &Path) -> Result<Self, EngineError> {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT id, source, target, predicate, time_state, certainty, containment, secret{}
                 FROM edges ORDER BY id",
                known_by_columns("edges")
            ))
            .map_err(|e| classify(path, e))?;
        let edges = stmt
            .query_map([], edge_from_row)
            .map_err(|e| classify(path, e))?
            .collect::<rusqlite::Result<Vec<Edge>>>()
            .map_err(|e| classify(path, e))?;
        let node_ids: Vec<i64> = {
            let mut stmt = conn
                .prepare("SELECT id FROM nodes ORDER BY id")
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map([], |row| row.get(0))
                .map_err(|e| classify(path, e))?;
            rows.collect::<rusqlite::Result<Vec<i64>>>()
                .map_err(|e| classify(path, e))?
        };
        let timeline = dates::load_timeline(conn, path)?;
        let mut audiences: HashMap<i64, Vec<i64>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT edge_id, node_id FROM edge_audiences ORDER BY edge_id, node_id")
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
                .map_err(|e| classify(path, e))?;
            for row in rows {
                let (edge_id, node_id) = row.map_err(|e| classify(path, e))?;
                audiences.entry(edge_id).or_default().push(node_id);
            }
        }
        // A secret link is known by the knowers of its secrets. It always has an entry, so nobody is an empty list and
        // never the "known to everyone" of an Edge with no entry (ADR 0034). A Public link has no entry at all: that is
        // what known to everyone means (known-by ticket 04).
        {
            let public_links: HashSet<i64> = edges
                .iter()
                .filter(|e| e.secret && e.level == Some(KnownByLevel::Public))
                .map(|e| e.id)
                .collect();
            for edge in edges
                .iter()
                .filter(|e| e.secret && !public_links.contains(&e.id))
            {
                audiences.entry(edge.id).or_default();
            }
            // An Edge that is not Public has its knowers listed too, so Only these with nobody picked is an empty list.
            for edge in edges
                .iter()
                .filter(|e| !e.secret && e.level != Some(KnownByLevel::Public))
            {
                audiences.entry(edge.id).or_default();
            }
            let mut stmt = conn
                .prepare(
                    "SELECT DISTINCT se.edge_id, k.node_id FROM secret_edges se
                     JOIN secrets s ON s.id = se.secret_id AND s.known_by_scope = 'some'
                     JOIN secret_knowers k ON k.secret_id = s.id
                     ORDER BY se.edge_id, k.node_id",
                )
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
                .map_err(|e| classify(path, e))?;
            for row in rows {
                let (edge_id, node_id) = row.map_err(|e| classify(path, e))?;
                if audiences.contains_key(&edge_id) {
                    audiences.entry(edge_id).or_default().push(node_id);
                }
            }
        }
        let mut secret_knowers: HashMap<i64, Vec<i64>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT id FROM nodes WHERE known_by_scope <> 'everyone'")
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, i64>(0))
                .map_err(|e| classify(path, e))?;
            for row in rows {
                secret_knowers
                    .entry(row.map_err(|e| classify(path, e))?)
                    .or_default();
            }
            let mut stmt = conn
                .prepare(
                    "SELECT k.node_id, k.knower_id FROM node_knowers k
                     JOIN nodes n ON n.id = k.node_id AND n.known_by_scope = 'some'
                     ORDER BY k.node_id, k.knower_id",
                )
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
                .map_err(|e| classify(path, e))?;
            for row in rows {
                let (node_id, knower) = row.map_err(|e| classify(path, e))?;
                if let Some(list) = secret_knowers.get_mut(&node_id) {
                    list.push(knower);
                }
            }
        }
        let nodes_with_edges: HashSet<i64> =
            edges.iter().flat_map(|e| [e.source, e.target]).collect();
        let nobody: HashSet<i64> = edges
            .iter()
            .filter(|e| !e.secret && e.level == Some(KnownByLevel::Unknown))
            .map(|e| e.id)
            .collect();
        Ok(Graph {
            edges,
            node_ids,
            timeline,
            audiences,
            nobody,
            secret_knowers,
            nodes_with_edges,
            views: std::array::from_fn(|_| OnceLock::new()),
            filtered: Mutex::new(Vec::new()),
        })
    }

    /// The date the filter's "as of" view applies, when the World has dates to apply it to.
    fn as_of_for(&self, filter: EdgeFilter) -> Option<(&Timeline, CalendarDate)> {
        Some((self.timeline.as_ref()?, filter.as_of?))
    }

    /// Whether the filter shows the Edge: its Time State and Certainty pass, and the view shows it (see `shown_by_view`).
    fn admits(&self, edge: &Edge, filter: EdgeFilter) -> bool {
        filter.admits(edge) && self.shown_by_view(edge, filter)
    }

    /// Whether the "View as" audience and the "as of" date (if set) show the Edge and both its Nodes. The Edge filters
    /// (Time State, Certainty) are not part of this, so the hidden set is about the view alone.
    fn shown_by_view(&self, edge: &Edge, filter: EdgeFilter) -> bool {
        self.known_to(edge.id, filter.audience)
            && self.ends_shown(edge, filter.audience)
            && self.as_of_for(filter).is_none_or(|(t, at)| {
                t.edge_visible(edge.id, at)
                    && t.node_visible(edge.source, at)
                    && t.node_visible(edge.target, at)
            })
    }

    /// Whether the Audience is left out of a secret Node (ADR 0034): the Node is not known to everyone, the view has an
    /// Audience, and that Audience is not on its Known by list. An empty list leaves everybody out, and so does an
    /// Audience id that is no Node. A public Node, and every Node with no Audience, is never hidden this way.
    ///
    /// This is the one rule for "this Audience does not know this secret Node". Every filtered query asks it.
    fn secret_hidden(&self, node_id: i64, audience: Option<i64>) -> bool {
        audience.is_some() && self.is_secret(node_id) && !self.secret_known(node_id, audience)
    }

    /// Whether the Node is not known to everyone (ADR 0034, amendment of 2026-12-30).
    fn is_secret(&self, node_id: i64) -> bool {
        self.secret_knowers.contains_key(&node_id)
    }

    /// Whether the Audience is on the Known by list of a secret Node. Such a Node is shown whatever its Edges.
    fn secret_known(&self, node_id: i64, audience: Option<i64>) -> bool {
        audience.is_some_and(|who| {
            self.secret_knowers
                .get(&node_id)
                .is_some_and(|knowers| knowers.contains(&who))
        })
    }

    /// Whether both ends of an Edge are open to the Audience. An Edge with a hidden end is hidden too (ADR 0034).
    fn ends_shown(&self, edge: &Edge, audience: Option<i64>) -> bool {
        !self.secret_hidden(edge.source, audience) && !self.secret_hidden(edge.target, audience)
    }

    /// What the view leaves out, by id (ADR 0028, ADR 0031, ADR 0034): an Edge the view does not show, and a Node the
    /// date hides, a secret Node the Audience does not know, or a public Node that has Edges and none of them shown. The
    /// last rule matches a filtered query, which reaches a Node only through a shown Edge, so ghosting the hidden set
    /// fades exactly what the query drops. A secret Node the Audience knows is shown whatever its Edges.
    fn hidden_under(&self, filter: EdgeFilter) -> dates::AsOfHidden {
        // Each Edge is judged once: the shown flags give both the Edges left out and the Nodes the shown Edges reach.
        let shown: Vec<bool> = self
            .edges
            .iter()
            .map(|e| self.shown_by_view(e, filter))
            .collect();
        let reached: HashSet<i64> = self
            .edges
            .iter()
            .zip(&shown)
            .filter(|(_, &is_shown)| is_shown)
            .flat_map(|(e, _)| [e.source, e.target])
            .collect();
        let edge_ids = self
            .edges
            .iter()
            .zip(&shown)
            .filter(|(_, &is_shown)| !is_shown)
            .map(|(e, _)| e.id)
            .collect();
        let node_ids = self
            .node_ids
            .iter()
            .copied()
            .filter(|&id| {
                let dated = self
                    .as_of_for(filter)
                    .is_some_and(|(t, at)| !t.node_visible(id, at));
                // A secret Node its Audience knows stays, even when all its Edges are hidden. The DM's own view has no such rule.
                let kept_for_audience = filter.audience.is_some() && self.is_secret(id);
                let unreached = !kept_for_audience
                    && self.nodes_with_edges.contains(&id)
                    && !reached.contains(&id);
                dated || self.secret_hidden(id, filter.audience) || unreached
            })
            .collect();
        dates::AsOfHidden { node_ids, edge_ids }
    }

    /// The Nodes at the ends of the Edges that `keep` admits, in any state. Both the audience's known set and the
    /// hidden set's reached set are this.
    fn ends_of(&self, keep: impl Fn(&Edge) -> bool) -> HashSet<i64> {
        self.edges
            .iter()
            .filter(|e| keep(e))
            .flat_map(|e| [e.source, e.target])
            .collect()
    }

    /// Whether an Edge is known to the audience (ADR 0028): an Edge with no Audience is known to everyone, and
    /// otherwise its Audience has to include the Node. With no audience, every Edge is shown.
    fn known_to(&self, edge_id: i64, audience: Option<i64>) -> bool {
        match audience {
            None => true,
            Some(_) if self.nobody.contains(&edge_id) => false,
            Some(node) => self
                .audiences
                .get(&edge_id)
                .is_none_or(|ids| ids.contains(&node)),
        }
    }

    /// The traversal indexes under `filter`. A filter with an "as of" date or an audience changes what is left out,
    /// so its View is kept in the bounded filtered cache; the plain filters are built once per cached graph.
    fn view(&self, filter: EdgeFilter) -> Arc<View> {
        if self.as_of_for(filter).is_none() && filter.audience.is_none() {
            return Arc::clone(
                self.views[filter.slot()].get_or_init(|| Arc::new(View::build(self, filter))),
            );
        }
        let lock = || {
            self.filtered
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        };
        if let Some((_, view)) = lock().iter().find(|(key, _)| *key == filter) {
            return Arc::clone(view);
        }
        // Built outside the lock: a concurrent query may build the same View, and either result is the same.
        let view = Arc::new(View::build(self, filter));
        let mut cache = lock();
        if cache.iter().all(|(key, _)| *key != filter) {
            if cache.len() == MAX_FILTERED_VIEWS {
                cache.remove(0);
            }
            cache.push((filter, Arc::clone(&view)));
        }
        view
    }

    /// Breadth-first walk from `focus` over the Edges of `view`. Returns each reached Node's
    /// distance and the indices of the Edges incident to a Node closer than `limit` (no limit when None).
    fn walk(&self, view: &View, focus: i64, limit: Option<u32>) -> (HashMap<i64, u32>, Vec<usize>) {
        let mut distance: HashMap<i64, u32> = HashMap::from([(focus, 0)]);
        let mut walked: BTreeSet<usize> = BTreeSet::new();
        let mut queue = VecDeque::from([focus]);
        while let Some(id) = queue.pop_front() {
            let d = distance[&id];
            if limit.is_some_and(|hops| d >= hops) {
                continue;
            }
            for &i in view.incident.get(&id).into_iter().flatten() {
                walked.insert(i);
                let edge = &self.edges[i];
                let other = if edge.source == id {
                    edge.target
                } else {
                    edge.source
                };
                if let std::collections::hash_map::Entry::Vacant(slot) = distance.entry(other) {
                    slot.insert(d + 1);
                    queue.push_back(other);
                }
            }
        }
        (distance, walked.into_iter().collect())
    }
}

impl View {
    fn build(graph: &Graph, filter: EdgeFilter) -> View {
        let mut incident: HashMap<i64, Vec<usize>> = HashMap::new();
        let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut containers: HashMap<i64, Vec<i64>> = HashMap::new();
        for (i, edge) in graph.edges.iter().enumerate() {
            if !graph.admits(edge, filter) {
                continue;
            }
            incident.entry(edge.source).or_default().push(i);
            incident.entry(edge.target).or_default().push(i);
            if edge.is_structural() {
                children.entry(edge.target).or_default().push(edge.source);
                containers.entry(edge.source).or_default().push(edge.target);
            }
        }
        // The Nodes an audience knows: the ends of every Edge it knows, in any state, whose ends it may see.
        let audience = filter.audience;
        let known_nodes: Option<HashSet<i64>> = audience.map(|_| {
            graph.ends_of(|e| graph.known_to(e.id, audience) && graph.ends_shown(e, audience))
        });
        let unplaced = graph
            .node_ids
            .iter()
            .copied()
            .filter(|id| !children.contains_key(id) && !containers.contains_key(id))
            .filter(|&id| {
                graph
                    .as_of_for(filter)
                    .is_none_or(|(t, at)| t.node_visible(id, at))
            })
            .filter(|&id| !graph.secret_hidden(id, audience))
            .filter(|id| {
                known_nodes.as_ref().is_none_or(|known| {
                    !graph.nodes_with_edges.contains(id)
                        || known.contains(id)
                        || graph.secret_known(*id, audience)
                })
            })
            .collect();
        View {
            incident,
            children,
            containers,
            unplaced,
        }
    }
}

/// What the "View as" audience and the "as of a date" view leave out of the World, by id, for ghosting them
/// (ADR 0028, ADR 0031). Only `as_of` and `audience` of the filter are read: the Edge filters do not change it.
/// Filtering a query by the same `EdgeFilter` leaves out exactly these Edges and Nodes.
pub fn hidden_in_view(path: &Path, filter: EdgeFilter) -> Result<dates::AsOfHidden, EngineError> {
    let mut conn = connect(path)?;
    let graph = cached_graph(path, &mut conn)?;
    Ok(graph.hidden_under(filter))
}

/// One Node in a tree view, with its depth and its Tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeNode {
    pub node: Node,
    /// Shortest containment distance from the focus (or from the nearest root of the forest).
    pub depth: u32,
    /// The Node's Tier, or None when it is unplaced in the height bands.
    pub tier: Option<TierRef>,
    /// True when the Tier comes from the container because no Label of the Node is tiered.
    pub inferred: bool,
    /// The first container (ADR 0015): the target of the earliest current, canon containment Edge,
    /// whether or not that container is in this result.
    pub parent_id: Option<i64>,
    /// True when any container sits in the same or a lower Tier than this Node, a backwards
    /// containment Edge (allowed, but flagged; ADR 0018).
    pub mismatch: bool,
    /// Every containment child of this Node in the whole World, oldest Edge first, each once. The
    /// tree page counts the ones not loaded yet for "+N more", so the count stays right as batches arrive.
    pub child_ids: Vec<i64>,
}

/// One batch of a tree view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeView {
    pub focus_id: Option<i64>,
    pub levels: HopLimit,
    /// How many Nodes the levels reach in all, before the cap.
    pub total: usize,
    pub offset: usize,
    pub returned: usize,
    pub truncated: bool,
    /// Nodes in no containment relationship, over the whole World.
    pub unplaced_count: usize,
    /// Trees largest first; within a tree, by depth then id. This batch's slice of that order.
    pub nodes: Vec<TreeNode>,
    /// Containment Edges (and, when asked, other links) between shown Nodes; each appears in the
    /// batch where its later end first appears.
    pub edges: Vec<Edge>,
}

/// One page of Nodes from a list (the unplaced Nodes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodePage {
    pub total: usize,
    pub offset: usize,
    pub returned: usize,
    pub truncated: bool,
    pub nodes: Vec<Node>,
}

/// The tree under `focus` (its contained Nodes, N levels or All), or with no focus the top N
/// levels of the whole forest. Capped at NODE_CAP Nodes per request, from `offset`. Only the Edges
/// the filter admits count: a hidden containment Edge neither places a Node nor adds a child.
pub fn tree_view(
    path: &Path,
    focus_id: Option<i64>,
    levels: HopLimit,
    offset: usize,
    include_other_links: bool,
    filter: EdgeFilter,
) -> Result<TreeView, EngineError> {
    tree_view_batch(
        path,
        focus_id,
        levels,
        offset,
        include_other_links,
        filter,
        NODE_CAP,
    )
}

fn tree_view_batch(
    path: &Path,
    focus_id: Option<i64>,
    levels: HopLimit,
    offset: usize,
    include_other_links: bool,
    filter: EdgeFilter,
    cap: usize,
) -> Result<TreeView, EngineError> {
    let limit = match levels {
        HopLimit::Hops(0) => return Err(EngineError::InvalidHopCount(0)),
        HopLimit::Hops(n) => Some(n),
        HopLimit::All => None,
    };
    let mut conn = connect(path)?;
    if let Some(focus) = focus_id {
        require_node(&conn, path, focus)?;
    }
    let graph = cached_graph(path, &mut conn)?;
    let view = graph.view(filter);

    // With a focus: the focus at depth 0 and N levels below it. With no focus: the roots at depth
    // 0, and N levels means depths below N.
    let (roots, max_depth) = match focus_id {
        Some(focus) if graph.secret_hidden(focus, filter.audience) => (Vec::new(), limit),
        Some(focus) => (vec![focus], limit),
        None => (view.ranked_roots(), limit.map(|n| n - 1)),
    };
    let reach = view.spread(&roots, max_depth);
    let total = reach.len();

    // The global order: trees largest first (their owner rank), then depth, then id. Batches are
    // slices of this order, so paging is stable and every Node appears once.
    let mut order: Vec<(usize, u32, i64)> = reach
        .iter()
        .map(|(&id, &(depth, owner))| (owner, depth, id))
        .collect();
    order.sort();
    let position: HashMap<i64, usize> = order
        .iter()
        .enumerate()
        .map(|(i, &(_, _, id))| (id, i))
        .collect();
    let end = offset.saturating_add(cap).min(total);
    let batch: Vec<(usize, u32, i64)> = order[offset.min(end)..end].to_vec();
    let batch_ids: Vec<i64> = batch.iter().map(|&(_, _, id)| id).collect();

    let mut loaded: HashMap<i64, Node> = if batch_ids.is_empty() {
        HashMap::new()
    } else {
        NODE_ROWS_LOADED.with(|c| c.set(c.get() + batch_ids.len() as u64));
        load_nodes(&conn, path, &batch_ids)?
            .into_iter()
            .map(|mut n| {
                for_audience(&mut n, filter.audience);
                (n.id, n)
            })
            .collect()
    };
    let tiers: Vec<NodeTier> = place_nodes(&conn, path, &view.containers, &batch_ids)?;

    let mut nodes = Vec::with_capacity(batch.len());
    for (i, &(_, depth, id)) in batch.iter().enumerate() {
        let node = loaded.remove(&id).ok_or(EngineError::NodeNotFound(id))?;
        let placed_tier = &tiers[i];
        let parent_id = placed_tier.container_id;
        let mut child_ids: Vec<i64> = Vec::new();
        if let Some(kids) = view.children.get(&id) {
            let mut seen: HashSet<i64> = HashSet::new();
            child_ids.extend(kids.iter().copied().filter(|k| seen.insert(*k)));
        }
        nodes.push(TreeNode {
            node,
            depth,
            tier: placed_tier.tier.clone(),
            inferred: placed_tier.inferred,
            parent_id,
            mismatch: placed_tier.mismatch,
            child_ids,
        });
    }

    // An Edge is shown in the batch where its later end (in the global order) first appears.
    let mut edges = Vec::new();
    for edge in &graph.edges {
        if !graph.admits(edge, filter) || !(edge.is_structural() || include_other_links) {
            continue;
        }
        let (Some(&a), Some(&b)) = (position.get(&edge.source), position.get(&edge.target)) else {
            continue;
        };
        let later = a.max(b);
        if later >= offset && later < end {
            edges.push(as_seen_by(edge, filter.audience));
        }
    }

    let returned = nodes.len();
    Ok(TreeView {
        focus_id,
        levels,
        total,
        offset,
        returned,
        truncated: offset + returned < total,
        unplaced_count: view.unplaced.len(),
        nodes,
        edges,
    })
}

/// The Nodes in no containment relationship under `filter`, by id, one page at a time (at most NODE_CAP).
pub fn list_unplaced(
    path: &Path,
    offset: usize,
    filter: EdgeFilter,
) -> Result<NodePage, EngineError> {
    let mut conn = connect(path)?;
    let graph = cached_graph(path, &mut conn)?;
    let view = graph.view(filter);
    let unplaced = &view.unplaced;
    let total = unplaced.len();
    let end = offset.saturating_add(NODE_CAP).min(total);
    let ids: Vec<i64> = unplaced[offset.min(end)..end].to_vec();
    let mut nodes = if ids.is_empty() {
        Vec::new()
    } else {
        NODE_ROWS_LOADED.with(|c| c.set(c.get() + ids.len() as u64));
        load_nodes(&conn, path, &ids)?
    };
    for node in &mut nodes {
        for_audience(node, filter.audience);
    }
    nodes.sort_by_key(|n| n.id);
    let returned = nodes.len();
    Ok(NodePage {
        total,
        offset,
        returned,
        truncated: offset + returned < total,
        nodes,
    })
}

impl View {
    /// The roots of the forest: Nodes that contain something and sit in no container. Largest
    /// tree (by descendant count) first, then by id.
    fn ranked_roots(&self) -> Vec<i64> {
        let mut roots: Vec<(usize, i64)> = self
            .children
            .keys()
            .filter(|id| !self.containers.contains_key(id))
            .map(|&id| (self.descendant_count(id), id))
            .collect();
        roots.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        roots.into_iter().map(|(_, id)| id).collect()
    }

    /// How many Nodes lie below `root` in containment, the root excluded. Iterative, visited-guarded.
    fn descendant_count(&self, root: i64) -> usize {
        let mut seen = HashSet::from([root]);
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            for &child in self.children.get(&id).into_iter().flatten() {
                if seen.insert(child) {
                    stack.push(child);
                }
            }
        }
        seen.len() - 1
    }

    /// Breadth-first spread down containment from `roots` (given in rank order), at most
    /// `max_depth` levels below them. Returns each reached Node's depth and owner: the rank of the
    /// nearest root that reaches it, the earlier root winning a tie.
    fn spread(&self, roots: &[i64], max_depth: Option<u32>) -> HashMap<i64, (u32, usize)> {
        let mut reach: HashMap<i64, (u32, usize)> = HashMap::new();
        let mut frontier: Vec<i64> = Vec::new();
        for (rank, &root) in roots.iter().enumerate() {
            if let std::collections::hash_map::Entry::Vacant(slot) = reach.entry(root) {
                slot.insert((0, rank));
                frontier.push(root);
            }
        }
        let mut depth = 0u32;
        while !frontier.is_empty() {
            if max_depth.is_some_and(|m| depth >= m) {
                break;
            }
            let mut next = Vec::new();
            for &id in &frontier {
                let owner = reach[&id].1;
                for &child in self.children.get(&id).into_iter().flatten() {
                    match reach.get_mut(&child) {
                        None => {
                            reach.insert(child, (depth + 1, owner));
                            next.push(child);
                        }
                        Some(entry) if entry.0 == depth + 1 && owner < entry.1 => entry.1 = owner,
                        Some(_) => {}
                    }
                }
            }
            frontier = next;
            depth += 1;
        }
        reach
    }
}

/// Each contained Node's containers, oldest Edge first.
pub(crate) type Containers = HashMap<i64, Vec<i64>>;

/// The containers of every contained Node under `filter`, and every Node id: the inputs of
/// tier resolution (ADR 0017), read from the same filtered containment set as the tree view.
pub(crate) fn containment_for_tiers(
    path: &Path,
    filter: EdgeFilter,
) -> Result<(Containers, Vec<i64>), EngineError> {
    let mut conn = connect(path)?;
    let graph = cached_graph(path, &mut conn)?;
    let node_ids = graph
        .node_ids
        .iter()
        .copied()
        .filter(|&id| !graph.secret_hidden(id, filter.audience))
        .collect();
    Ok((graph.view(filter).containers.clone(), node_ids))
}
