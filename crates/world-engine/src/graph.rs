//! The in-memory graph: the single traversal engine (ADR 0008). It is loaded from
//! SQLite on demand for each query, so SQL is only used to read the Edge rows.
//! Only current, canon Edges are traversed in Phase 1.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::{classify, connect, edge_from_row, load_nodes, require_node, Edge, EngineError, Node};

/// A Node in a neighbourhood and how many hops it is from the focus (0 for the focus itself).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeighbourNode {
    pub node: Node,
    pub hops: u8,
}

/// The focus Node with every Node within `hops` of it, and the Edges that were walked to reach them.
/// Each Edge keeps its own source and target, so its direction is visible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Neighbourhood {
    pub focus_id: i64,
    pub hops: u8,
    /// The focus first, then by distance, then by id.
    pub nodes: Vec<NeighbourNode>,
    /// Edges incident to a Node closer than `hops`, oldest first. Both ends are in `nodes`.
    pub edges: Vec<Edge>,
}

/// The Nodes within `hops` (1 or 2) of `focus_id`, following Edges in both directions.
pub fn neighbourhood(path: &Path, focus_id: i64, hops: u8) -> Result<Neighbourhood, EngineError> {
    if !(1..=2).contains(&hops) {
        return Err(EngineError::InvalidHopCount(hops));
    }
    let conn = connect(path)?;
    require_node(&conn, path, focus_id)?;
    let graph = Graph::load(&conn, path)?;
    let (distance, walked) = graph.walk(focus_id, hops);

    let mut ordered: Vec<(u8, i64)> = distance.iter().map(|(&id, &d)| (d, id)).collect();
    ordered.sort();
    // One batched load for the whole neighbourhood, not one query per Node.
    let ids: Vec<i64> = ordered.iter().map(|&(_, id)| id).collect();
    let mut loaded: HashMap<i64, Node> = load_nodes(&conn, path, &ids)?
        .into_iter()
        .map(|node| (node.id, node))
        .collect();
    let nodes = ordered
        .into_iter()
        .map(|(d, id)| {
            let node = loaded.remove(&id).ok_or(EngineError::NodeNotFound(id))?;
            Ok(NeighbourNode { node, hops: d })
        })
        .collect::<Result<Vec<_>, EngineError>>()?;
    let edges = walked.into_iter().map(|i| graph.edges[i].clone()).collect();

    Ok(Neighbourhood {
        focus_id,
        hops,
        nodes,
        edges,
    })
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
    /// indices of the Edges incident to a Node closer than `hops`.
    fn walk(&self, focus: i64, hops: u8) -> (HashMap<i64, u8>, Vec<usize>) {
        let mut distance: HashMap<i64, u8> = HashMap::from([(focus, 0)]);
        let mut walked: BTreeSet<usize> = BTreeSet::new();
        let mut queue = VecDeque::from([focus]);
        while let Some(id) = queue.pop_front() {
            let d = distance[&id];
            if d >= hops {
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
