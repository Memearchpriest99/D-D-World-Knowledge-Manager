//! Scale with mixed Edge states (ticket 25): on 5,000 Nodes and 15,000 Edges, about a fifth of them past
//! or rumored, every filter combination answers within the existing budgets, and each answer matches
//! an independent reference walk over the Edges the filter admits. The hub's spokes are containment
//! Edges, so the tree and unplaced queries have real work to do.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection};
use tempfile::tempdir;
use world_engine::{
    create_world, graph_cache_loads, list_unplaced, neighbourhood_page, resolve_tiers,
    set_edge_time_state, tree_view, EdgeFilter, HopLimit, TimeState, NODE_CAP,
};

const NODE_COUNT: usize = 5_000;
const EDGE_COUNT: usize = 15_000;
const SPOKES: usize = 2_000;

/// The scale tests run one at a time: they are wall-clock budgets, and concurrent loads would evict
/// each other from the process-wide graph cache.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Warm queries get the budgets of tests/scale.rs (release, then debug, in milliseconds).
const WARM_BUDGET: (u64, u64) = (100, 500);
/// The first query for a filter builds that filter's index before it answers.
const FIRST_QUERY_BUDGET: (u64, u64) = (250, 1000);

fn budget((release_ms, debug_ms): (u64, u64)) -> Duration {
    Duration::from_millis(if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    })
}

const COMBINATIONS: [EdgeFilter; 4] = [
    EdgeFilter {
        include_past: false,
        include_rumors: false,
    },
    EdgeFilter {
        include_past: false,
        include_rumors: true,
    },
    EdgeFilter {
        include_past: true,
        include_rumors: false,
    },
    EdgeFilter {
        include_past: true,
        include_rumors: true,
    },
];

/// Deterministic xorshift, so every run sees the same World.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// One seeded Edge, as the reference sees it.
#[derive(Clone, Copy)]
struct Seeded {
    source: i64,
    target: i64,
    past: bool,
    rumor: bool,
    containment: bool,
}

fn admits(e: &Seeded, f: EdgeFilter) -> bool {
    (f.include_past || !e.past) && (f.include_rumors || !e.rumor)
}

struct Fixture {
    path: PathBuf,
    /// Every Edge in insertion order, with its state: the reference for expected results.
    edges: Vec<Seeded>,
    /// The Edge ids, in the same order as `edges`.
    edge_ids: Vec<i64>,
    hub: i64,
}

/// Builds the World in bulk: NODE_COUNT filler Nodes, random Edges among them, and a hub with SPOKES
/// containment Edges (each spoke is located in the hub). About 20% of Edges are past, 15% rumored.
fn seed(dir: &Path) -> Fixture {
    let path = dir.join("mixed.world");
    create_world(&path, "Mixed").expect("world should be created");
    let mut conn = Connection::open(&path).unwrap();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let tx = conn.transaction().unwrap();
    let mut fillers: Vec<i64> = Vec::new();
    {
        let mut insert_node = tx
            .prepare("INSERT INTO nodes (title, hook) VALUES (?1, ?2)")
            .unwrap();
        for i in 0..NODE_COUNT {
            insert_node
                .execute(params![format!("Node {i}"), "A filler Node."])
                .unwrap();
            fillers.push(tx.last_insert_rowid());
        }
    }
    tx.execute(
        "INSERT INTO nodes (title, hook) VALUES ('Hub Node', 'The hub of the mixed scale test.')",
        [],
    )
    .unwrap();
    let hub = tx.last_insert_rowid();

    let mut specs: Vec<(i64, i64, bool)> = Vec::new();
    while specs.len() < EDGE_COUNT - SPOKES {
        let a = fillers[rng.below(NODE_COUNT)];
        let b = fillers[rng.below(NODE_COUNT)];
        if a != b {
            specs.push((a, b, false));
        }
    }
    for &spoke in &fillers[..SPOKES] {
        specs.push((spoke, hub, true));
    }

    let mut edges = Vec::with_capacity(specs.len());
    {
        let mut insert_edge = tx
            .prepare(
                "INSERT INTO edges (source, target, predicate, time_state, certainty, containment)
                 VALUES (?1, ?2, 'links to', ?3, ?4, ?5)",
            )
            .unwrap();
        for (source, target, containment) in specs {
            let past = rng.below(100) < 20;
            let rumor = rng.below(100) < 15;
            insert_edge
                .execute(params![
                    source,
                    target,
                    if past { "past" } else { "current" },
                    if rumor { "rumor" } else { "canon" },
                    containment
                ])
                .unwrap();
            edges.push(Seeded {
                source,
                target,
                past,
                rumor,
                containment,
            });
        }
    }
    tx.commit().unwrap();
    let edge_ids: Vec<i64> = {
        let mut stmt = conn.prepare("SELECT id FROM edges ORDER BY id").unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    Fixture {
        path,
        edges,
        edge_ids,
        hub,
    }
}

/// Reference: breadth-first distances over the admitted Edges, in both directions.
fn reference_reach(edges: &[Seeded], start: i64, f: EdgeFilter) -> HashMap<i64, u32> {
    let mut adjacency: HashMap<i64, Vec<i64>> = HashMap::new();
    for e in edges.iter().filter(|e| admits(e, f)) {
        adjacency.entry(e.source).or_default().push(e.target);
        adjacency.entry(e.target).or_default().push(e.source);
    }
    let mut distance = HashMap::from([(start, 0u32)]);
    let mut queue = VecDeque::from([start]);
    while let Some(id) = queue.pop_front() {
        let d = distance[&id];
        for &next in adjacency.get(&id).into_iter().flatten() {
            if let std::collections::hash_map::Entry::Vacant(slot) = distance.entry(next) {
                slot.insert(d + 1);
                queue.push_back(next);
            }
        }
    }
    distance
}

/// Reference: depths below `root` over the admitted containment Edges (child to container).
fn reference_tree(edges: &[Seeded], root: i64, f: EdgeFilter) -> HashMap<i64, u32> {
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    for e in edges.iter().filter(|e| e.containment && admits(e, f)) {
        children.entry(e.target).or_default().push(e.source);
    }
    let mut depth = HashMap::from([(root, 0u32)]);
    let mut queue = VecDeque::from([root]);
    while let Some(id) = queue.pop_front() {
        let d = depth[&id];
        for &child in children.get(&id).into_iter().flatten() {
            if let std::collections::hash_map::Entry::Vacant(slot) = depth.entry(child) {
                slot.insert(d + 1);
                queue.push_back(child);
            }
        }
    }
    depth
}

/// Reference: the Nodes that no admitted containment Edge touches.
fn reference_unplaced(edges: &[Seeded], node_count: usize, f: EdgeFilter) -> usize {
    let mut placed: HashSet<i64> = HashSet::new();
    for e in edges.iter().filter(|e| e.containment && admits(e, f)) {
        placed.insert(e.source);
        placed.insert(e.target);
    }
    node_count - placed.len()
}

/// The median of five runs, and the last answer.
fn median_time<T>(mut query: impl FnMut() -> T) -> (T, Duration) {
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..5 {
        let start = Instant::now();
        let value = query();
        times.push(start.elapsed());
        last = Some(value);
    }
    times.sort();
    (last.unwrap(), times[2])
}

fn node_count(path: &Path) -> usize {
    Connection::open(path)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM nodes", [], |row| row.get::<_, i64>(0))
        .unwrap() as usize
}

#[test]
fn every_filter_combination_on_five_thousand_nodes_with_mixed_states_meets_the_budgets_and_matches_a_reference(
) {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let mut fx = seed(dir.path());
    let path = fx.path.clone();
    let nodes = node_count(&path);
    assert_eq!(nodes, NODE_COUNT + 1);
    let loads_before = graph_cache_loads(&path);

    for f in COMBINATIONS {
        // The first query for this combination builds its index.
        let start = Instant::now();
        let first = neighbourhood_page(&path, fx.hub, HopLimit::All, 0, f)
            .expect("first query should succeed");
        let first_time = start.elapsed();
        assert!(
            first_time <= budget(FIRST_QUERY_BUDGET),
            "{f:?}: first query took {first_time:?}"
        );

        let reach = reference_reach(&fx.edges, fx.hub, f);
        assert_eq!(
            first.total,
            reach.len(),
            "{f:?}: the reach matches the reference"
        );
        assert_eq!(first.nodes.len(), NODE_CAP.min(reach.len()));
        for n in &first.nodes {
            assert_eq!(
                reach.get(&n.node.id).copied(),
                Some(n.hops),
                "{f:?}: hop count of {}",
                n.node.title
            );
        }
        let (warm, warm_time) =
            median_time(|| neighbourhood_page(&path, fx.hub, HopLimit::All, 0, f).unwrap());
        assert_eq!(
            warm, first,
            "{f:?}: a repeated query returns the same answer"
        );
        assert!(
            warm_time <= budget(WARM_BUDGET),
            "{f:?}: neighbourhood took {warm_time:?}"
        );

        let tree_reference = reference_tree(&fx.edges, fx.hub, f);
        let (tree, tree_time) =
            median_time(|| tree_view(&path, Some(fx.hub), HopLimit::All, 0, false, f).unwrap());
        assert_eq!(
            tree.total,
            tree_reference.len(),
            "{f:?}: the tree reach matches the reference"
        );
        for n in &tree.nodes {
            assert_eq!(
                tree_reference.get(&n.node.id).copied(),
                Some(n.depth),
                "{f:?}: depth of {}",
                n.node.title
            );
        }
        assert!(
            tree_time <= budget(WARM_BUDGET),
            "{f:?}: tree took {tree_time:?}"
        );

        let (unplaced, unplaced_time) = median_time(|| list_unplaced(&path, 0, f).unwrap());
        assert_eq!(
            unplaced.total,
            reference_unplaced(&fx.edges, nodes, f),
            "{f:?}: unplaced count matches the reference"
        );
        assert!(
            unplaced_time <= budget(WARM_BUDGET),
            "{f:?}: unplaced took {unplaced_time:?}"
        );

        let (tiers, tiers_time) = median_time(|| resolve_tiers(&path, f).unwrap());
        assert_eq!(tiers.len(), nodes, "{f:?}: every Node has a tier entry");
        assert!(
            tiers_time <= budget(WARM_BUDGET),
            "{f:?}: tiers took {tiers_time:?}"
        );

        eprintln!(
            "{f:?}: first {first_time:?}, neighbourhood {warm_time:?}, tree {tree_time:?}, unplaced {unplaced_time:?}, tiers {tiers_time:?}"
        );
    }
    assert_eq!(
        graph_cache_loads(&path) - loads_before,
        1,
        "one graph load serves all four combinations"
    );

    // A flip invalidates the cache: the next query rebuilds once and reflects the change.
    let index = fx
        .edges
        .iter()
        .position(|e| e.containment && !e.past)
        .expect("a current containment Edge");
    let flipped = fx.edge_ids[index];
    set_edge_time_state(&path, flipped, TimeState::Past).unwrap();
    fx.edges[index].past = true;
    let loads = graph_cache_loads(&path);
    let start = Instant::now();
    let tree = tree_view(
        &path,
        Some(fx.hub),
        HopLimit::All,
        0,
        false,
        EdgeFilter::default(),
    )
    .unwrap();
    let rebuild_time = start.elapsed();
    assert_eq!(
        graph_cache_loads(&path),
        loads + 1,
        "the flip forces exactly one rebuild"
    );
    assert!(
        rebuild_time <= budget(FIRST_QUERY_BUDGET),
        "rebuild after a flip took {rebuild_time:?}"
    );
    assert_eq!(
        tree.total,
        reference_tree(&fx.edges, fx.hub, EdgeFilter::default()).len()
    );
}
