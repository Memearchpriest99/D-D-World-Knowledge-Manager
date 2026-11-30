//! Deep and wide trees: a 5,000-Node containment chain must not overflow the stack, and a 5,000-Node
//! forest answers tree queries within budget. Fixtures are seeded with one bulk SQL transaction (as
//! in tests/scale.rs); every asserted result comes through the public tree query.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection};
use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, graph_cache_loads, tree_view, HopLimit, NODE_CAP,
};

const NODE_COUNT: usize = 5_000;
const EDGE_COUNT: usize = 15_000;
const TREE_SIZE: usize = 50;

/// Wall-clock budgets run one at a time, as in tests/scale.rs.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Tree queries get the same budget as neighbourhood queries: 100 ms release, 500 ms debug.
const TREE_BUDGET: (u64, u64) = (100, 500);
/// The first tree query after a write rebuilds the cached graph first: a larger budget than a warm query.
const TREE_REBUILD_BUDGET: (u64, u64) = (250, 1000);

fn budget((release_ms, debug_ms): (u64, u64)) -> Duration {
    Duration::from_millis(if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    })
}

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

/// Node ids in creation order, and each Node's container (its containment parent), if any.
struct Fixture {
    path: PathBuf,
    ids: Vec<i64>,
    parent: HashMap<i64, i64>,
    /// Every plain (non-containment) Edge as (source, target).
    links: Vec<(i64, i64)>,
}

/// Creates the World and its Nodes in one open transaction. Returns the Node ids in order.
fn create_with_bulk(
    dir: &Path,
    nodes: usize,
    seed: impl FnOnce(&Connection, &[i64]),
) -> (PathBuf, Vec<i64>) {
    let path = dir.join("tree.world");
    create_world(&path, "Tree").expect("world should be created");
    let mut conn = Connection::open(&path).unwrap();
    let tx = conn.transaction().unwrap();
    let mut ids = Vec::with_capacity(nodes);
    {
        let mut insert = tx
            .prepare("INSERT INTO nodes (title, hook) VALUES (?1, ?2)")
            .unwrap();
        for i in 0..nodes {
            insert
                .execute(params![format!("Node {i}"), "A filler Node."])
                .unwrap();
            ids.push(tx.last_insert_rowid());
        }
    }
    seed(&tx, &ids);
    tx.commit().unwrap();
    (path, ids)
}

/// A chain: each Node is located in the one before it.
fn seed_chain(dir: &Path) -> Fixture {
    let mut parent = HashMap::new();
    let (path, ids) = create_with_bulk(dir, NODE_COUNT, |tx, ids| {
        let mut insert = tx
            .prepare("INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, 'located in', 1)")
            .unwrap();
        for pair in ids.windows(2) {
            insert.execute(params![pair[1], pair[0]]).unwrap();
            parent.insert(pair[1], pair[0]);
        }
    });
    Fixture {
        path,
        ids,
        parent,
        links: Vec::new(),
    }
}

/// Groups of TREE_SIZE Nodes, each a tree (every non-root located in an earlier Node of its group),
/// plus random plain links. Returns the containment parent of every non-root.
fn seed_forest(dir: &Path) -> Fixture {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut parent = HashMap::new();
    let mut links = Vec::new();
    let (path, ids) = create_with_bulk(dir, NODE_COUNT, |tx, ids| {
        let mut contain = tx
            .prepare("INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, 'located in', 1)")
            .unwrap();
        for i in 0..ids.len() {
            if i % TREE_SIZE == 0 {
                continue;
            }
            let group_start = i - i % TREE_SIZE;
            let container = ids[group_start + rng.below(i - group_start)];
            contain.execute(params![ids[i], container]).unwrap();
            parent.insert(ids[i], container);
        }
        let mut link = tx
            .prepare("INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, 'links to', 0)")
            .unwrap();
        while links.len() < EDGE_COUNT - parent.len() {
            let a = ids[rng.below(ids.len())];
            let b = ids[rng.below(ids.len())];
            if a != b {
                link.execute(params![a, b]).unwrap();
                links.push((a, b));
            }
        }
    });
    Fixture {
        path,
        ids,
        parent,
        links,
    }
}

/// Every page of a tree query, concatenated: the Nodes and Edges, and the total.
fn all_pages(
    path: &Path,
    focus: Option<i64>,
    levels: HopLimit,
    links: bool,
) -> (Vec<i64>, Vec<i64>, usize) {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut offset = 0;
    loop {
        let page = tree_view(
            path,
            focus,
            levels,
            offset,
            links,
            world_engine::EdgeFilter::default(),
        )
        .expect("tree page should succeed");
        nodes.extend(page.nodes.iter().map(|n| n.node.id));
        edges.extend(page.edges.iter().map(|e| e.id));
        if !page.truncated {
            return (nodes, edges, page.total);
        }
        offset += page.returned;
    }
}

/// Median of five runs, after one warm-up that loads the cached graph.
fn median_time<T>(mut f: impl FnMut() -> T) -> (T, Duration) {
    let _ = f();
    let mut times = Vec::with_capacity(5);
    let mut last = None;
    for _ in 0..5 {
        let start = Instant::now();
        let value = f();
        times.push(start.elapsed());
        last = Some(value);
    }
    times.sort();
    (last.unwrap(), times[2])
}

#[test]
fn a_five_thousand_node_chain_is_walked_without_overflowing_the_stack() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_chain(dir.path());
    let top = fixture.ids[0];
    let bottom = *fixture.ids.last().unwrap();

    let (all, elapsed) = median_time(|| {
        tree_view(
            &fixture.path,
            Some(top),
            HopLimit::All,
            0,
            false,
            world_engine::EdgeFilter::default(),
        )
        .expect("All levels should succeed")
    });
    assert_eq!(all.total, NODE_COUNT, "the whole chain below the top");
    assert_eq!(all.nodes.len(), NODE_CAP, "the first batch is capped");
    assert!(all.truncated);
    assert_eq!(all.nodes[0].depth, 0);
    assert_eq!(
        all.edges.len(),
        NODE_CAP - 1,
        "one containment Edge per step inside the batch"
    );
    assert!(
        elapsed < budget(TREE_BUDGET),
        "All-levels chain took {elapsed:?}, budget {:?}",
        budget(TREE_BUDGET)
    );

    let last_page = tree_view(
        &fixture.path,
        Some(top),
        HopLimit::All,
        NODE_COUNT - NODE_CAP,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        last_page.nodes.last().map(|n| n.node.id),
        Some(bottom),
        "the bottom of the chain is reached"
    );
    assert_eq!(
        last_page.nodes.last().map(|n| n.depth),
        Some((NODE_COUNT - 1) as u32)
    );
    assert!(!last_page.truncated);

    let forest = tree_view(
        &fixture.path,
        None,
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        forest.total, NODE_COUNT,
        "the top of the chain is the only root"
    );
}

#[test]
fn a_five_thousand_node_forest_answers_tree_queries_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_forest(dir.path());
    let roots: BTreeSet<i64> = fixture
        .ids
        .iter()
        .copied()
        .filter(|id| !fixture.parent.contains_key(id))
        .collect();
    let children_of_roots: BTreeSet<i64> = fixture
        .parent
        .iter()
        .filter(|(_, p)| roots.contains(p))
        .map(|(c, _)| *c)
        .collect();

    // Top two levels of the forest: every root and its children, with the containment Edges
    // between them (one per child) and the plain links between shown Nodes when asked.
    let (top, elapsed) = median_time(|| {
        tree_view(
            &fixture.path,
            None,
            HopLimit::Hops(2),
            0,
            false,
            world_engine::EdgeFilter::default(),
        )
        .expect("forest query should succeed")
    });
    eprintln!(
        "forest top 2 levels: first page {} Nodes of {} in {elapsed:?}",
        top.nodes.len(),
        top.total
    );
    assert!(
        elapsed < budget(TREE_BUDGET),
        "top-two-level forest took {elapsed:?}, budget {:?}",
        budget(TREE_BUDGET)
    );
    assert_eq!(top.unplaced_count, 0, "every Node is in the forest");

    let expected_shown: BTreeSet<i64> = roots.union(&children_of_roots).copied().collect();
    let (nodes, edges, total) = all_pages(&fixture.path, None, HopLimit::Hops(2), false);
    assert_eq!(total, expected_shown.len(), "the top two levels in all");
    assert_eq!(
        nodes.iter().copied().collect::<BTreeSet<i64>>(),
        expected_shown,
        "every shown Node once across pages"
    );
    assert_eq!(nodes.len(), expected_shown.len());
    assert_eq!(
        edges.len(),
        children_of_roots.len(),
        "one containment Edge per child, once across pages"
    );
    assert_eq!(
        edges.iter().copied().collect::<BTreeSet<i64>>().len(),
        edges.len()
    );

    // Other links between the shown Nodes, when asked.
    let (_, with_links, _) = all_pages(&fixture.path, None, HopLimit::Hops(2), true);
    let expected_links = fixture
        .links
        .iter()
        .filter(|(a, b)| expected_shown.contains(a) && expected_shown.contains(b))
        .count();
    assert_eq!(with_links.len(), children_of_roots.len() + expected_links);

    // A whole tree, with its levels, from a root of the forest.
    let root = *roots.iter().next().unwrap();
    let mut subtree: BTreeSet<i64> = BTreeSet::from([root]);
    let mut queue = VecDeque::from([root]);
    while let Some(id) = queue.pop_front() {
        for (child, parent) in &fixture.parent {
            if *parent == id && subtree.insert(*child) {
                queue.push_back(*child);
            }
        }
    }
    let (_, elapsed) = median_time(|| {
        tree_view(
            &fixture.path,
            Some(root),
            HopLimit::All,
            0,
            false,
            world_engine::EdgeFilter::default(),
        )
        .expect("tree query should succeed")
    });
    let (got, _, total) = all_pages(&fixture.path, Some(root), HopLimit::All, false);
    assert_eq!(
        total,
        subtree.len(),
        "All levels from a root is its whole tree"
    );
    assert_eq!(got.iter().copied().collect::<BTreeSet<i64>>(), subtree);
    assert!(
        elapsed < budget(TREE_BUDGET),
        "a whole tree took {elapsed:?}, budget {:?}",
        budget(TREE_BUDGET)
    );
}

#[test]
fn a_five_thousand_node_forest_walked_with_show_more_shows_every_node_once_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_forest(dir.path());
    let all_ids: BTreeSet<i64> = fixture.ids.iter().copied().collect();
    let edge_count = fixture.parent.len() + fixture.links.len();
    assert_eq!(edge_count, EDGE_COUNT, "the fixture has 15,000 Edges");

    // All levels from the top of the forest, with other links: the largest response the UI asks for.
    let mut shown = Vec::new();
    let mut edges = BTreeSet::new();
    let mut offset = 0;
    let mut batches = 0;
    let mut worst = Duration::ZERO;
    loop {
        let start = Instant::now();
        let page = tree_view(
            &fixture.path,
            None,
            HopLimit::All,
            offset,
            true,
            world_engine::EdgeFilter::default(),
        )
        .expect("forest batch should succeed");
        let elapsed = start.elapsed();
        worst = worst.max(elapsed);
        batches += 1;

        assert_eq!(page.total, NODE_COUNT, "every Node is in the forest");
        shown.extend(page.nodes.iter().map(|n| n.node.id));
        for edge in &page.edges {
            assert!(
                edges.insert(edge.id),
                "Edge {} is returned in two batches",
                edge.id
            );
        }
        assert!(
            elapsed < budget(TREE_BUDGET),
            "forest batch at offset {offset} took {elapsed:?}, budget {:?}",
            budget(TREE_BUDGET)
        );
        offset += page.returned;
        if !page.truncated {
            break;
        }
    }

    assert_eq!(shown.len(), NODE_COUNT, "every Node shown exactly once");
    assert_eq!(shown.iter().copied().collect::<BTreeSet<i64>>(), all_ids);
    assert_eq!(
        edges.len(),
        EDGE_COUNT,
        "every containment Edge and every other link is returned once"
    );
    assert_eq!(
        batches,
        NODE_COUNT.div_ceil(NODE_CAP),
        "one batch per NODE_CAP Nodes"
    );
    eprintln!("forest All levels with other links: {batches} batches, slowest {worst:?}");
}

#[test]
fn a_focused_tree_with_other_links_answers_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_forest(dir.path());
    let root = fixture.ids[0];

    let (view, elapsed) = median_time(|| {
        tree_view(
            &fixture.path,
            Some(root),
            HopLimit::All,
            0,
            true,
            world_engine::EdgeFilter::default(),
        )
        .expect("focused tree should succeed")
    });

    assert_eq!(view.focus_id, Some(root));
    assert!(view.total >= 1 && view.total <= NODE_CAP);
    eprintln!(
        "focused tree (All levels, other links): {} Nodes, {} Edges in {elapsed:?}",
        view.nodes.len(),
        view.edges.len()
    );
    assert!(
        elapsed < budget(TREE_BUDGET),
        "focused tree with links took {elapsed:?}, budget {:?}",
        budget(TREE_BUDGET)
    );
}

#[test]
fn the_first_tree_query_after_each_write_rebuilds_the_graph_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_forest(dir.path());
    let _ = tree_view(
        &fixture.path,
        None,
        HopLimit::Hops(2),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .expect("warm-up should succeed");

    let mut times = Vec::with_capacity(3);
    for round in 0..3 {
        let loads_before = graph_cache_loads(&fixture.path);
        let newcomer = create_node(&fixture.path, &format!("Latecomer {round}"))
            .unwrap()
            .id;
        create_edge(&fixture.path, fixture.ids[0], newcomer, "located in", true).unwrap();

        let start = Instant::now();
        let view = tree_view(
            &fixture.path,
            None,
            HopLimit::Hops(2),
            0,
            false,
            world_engine::EdgeFilter::default(),
        )
        .expect("first tree query after a write should succeed");
        times.push(start.elapsed());

        assert_eq!(
            graph_cache_loads(&fixture.path),
            loads_before + 1,
            "the write forces exactly one rebuild"
        );
        assert!(
            view.nodes.iter().any(|n| n.node.id == newcomer),
            "the new child shows in the top two levels"
        );
    }
    times.sort();
    let median = times[1];
    eprintln!("first tree query after a write (rebuild, median of 3): {median:?}");
    assert!(
        median < budget(TREE_REBUILD_BUDGET),
        "first tree query after a write took {median:?}, budget {:?}",
        budget(TREE_REBUILD_BUDGET)
    );
}
