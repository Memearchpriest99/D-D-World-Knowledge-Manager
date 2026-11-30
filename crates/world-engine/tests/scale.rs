//! Scale: several thousand Nodes keep neighbourhood and search responsive (spec: Testing Decisions).
//! Fixtures are seeded with one bulk SQL transaction because driving ~20,000 commands would
//! dominate test time. Every asserted result comes through the public commands.
//! Budgets are wall-clock limits: a release build must answer within the release budget, and a
//! debug build (what plain cargo test runs) within the larger debug budget. See ADR 0008 for the
//! 200 to 10,000 Node target this covers.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use world_engine::{delete_node, edges_of_node, get_node, redo, set_node_text, undo, TextField};

use rusqlite::{params, Connection};
use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, graph_cache_loads, neighbourhood,
    neighbourhood_node_rows_loaded, neighbourhood_page, search_nodes, HopLimit, Neighbourhood,
    NODE_CAP, SEARCH_LIMIT,
};

const NODE_COUNT: usize = 5_000;
const EDGE_COUNT: usize = 15_000;
const SPOKES: usize = 2_000;

/// The scale tests run one at a time: they are wall-clock budgets, and concurrent loads would
/// evict each other from the process-wide graph cache (which holds a few Worlds).
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Neighbourhood re-centres the canvas on a click: 100 ms is the threshold at which a response
/// still feels immediate. Debug builds run the same code several times slower, hence 500 ms.
const NEIGHBOURHOOD_BUDGET: (u64, u64) = (100, 500);
/// All hops walks the whole connected World before the cap, so it gets the same budget as a 2-hop walk.
const ALL_HOPS_BUDGET: (u64, u64) = (100, 500);
/// Search runs on each keystroke, so it gets a tighter release budget.
const SEARCH_BUDGET: (u64, u64) = (50, 250);
/// A bulk write (a hub delete, its undo or redo) with thousands of rows, in release and debug.
const BULK_WRITE_BUDGET: (u64, u64) = (500, 2500);
/// One text edit while typing, on average.
const TEXT_EDIT_BUDGET: (u64, u64) = (20, 150);
/// The first All-hops query after a write rebuilds the cached graph before it answers, so it gets
/// a larger budget than a warm query. Each batch of a show-more walk is a warm query (100 ms, 500 ms).
const CACHE_REBUILD_BUDGET: (u64, u64) = (250, 1000);

fn budget((release_ms, debug_ms): (u64, u64)) -> Duration {
    Duration::from_millis(if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    })
}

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

struct Fixture {
    path: PathBuf,
    /// Every Edge as (source, target), in insertion order: the reference for expected results.
    edges: Vec<(i64, i64)>,
    hub: i64,
    gilded: i64,
}

/// Builds a World with NODE_COUNT random Nodes and EDGE_COUNT random Edges, a hub with SPOKES
/// spokes, and one Node whose title is known for the search test.
fn seed_world(dir: &Path) -> Fixture {
    let path = dir.join("scale.world");
    create_world(&path, "Scale").expect("world should be created");
    let mut conn = Connection::open(&path).unwrap();
    let tx = conn.transaction().unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut node_ids = Vec::new();
    {
        let mut insert_node = tx
            .prepare("INSERT INTO nodes (title, hook) VALUES (?1, ?2)")
            .unwrap();
        let mut label = tx
            .prepare("INSERT INTO node_labels (node_id, label_id) VALUES (?1, ?2)")
            .unwrap();
        let words = [
            "Stone", "Ash", "Mire", "Vale", "Thorn", "Ember", "Gate", "Hollow", "Crow", "Reach",
        ];
        for i in 0..NODE_COUNT {
            let title = format!(
                "{} {} {}",
                words[rng.below(words.len())],
                words[rng.below(words.len())],
                i
            );
            insert_node
                .execute(params![title, "A filler Node."])
                .unwrap();
            let id = tx.last_insert_rowid();
            node_ids.push(id);
            // Roughly a third of Nodes carry a built-in Label (label ids 1 to 15 are seeded).
            if rng.below(3) == 0 {
                label
                    .execute(params![id, 1 + rng.below(15) as i64])
                    .unwrap();
            }
        }
        insert_node
            .execute(params!["The Gilded Lantern", "A tavern on the old road."])
            .unwrap();
        let gilded = tx.last_insert_rowid();
        node_ids.push(gilded);
        insert_node
            .execute(params!["Hub Node", "The hub of the scale test."])
            .unwrap();
        let hub = tx.last_insert_rowid();
        node_ids.push(hub);

        let mut insert_edge = tx
            .prepare("INSERT INTO edges (source, target, predicate) VALUES (?1, ?2, 'links to')")
            .unwrap();
        let mut edges = Vec::new();
        // Random edges among filler Nodes only, so the hub's neighbourhood is exactly its spokes.
        while edges.len() < EDGE_COUNT {
            let a = node_ids[rng.below(NODE_COUNT)];
            let b = node_ids[rng.below(NODE_COUNT)];
            if a != b {
                insert_edge.execute(params![a, b]).unwrap();
                edges.push((a, b));
            }
        }
        for &spoke in &node_ids[..SPOKES] {
            insert_edge.execute(params![hub, spoke]).unwrap();
            edges.push((hub, spoke));
        }
        drop(insert_edge);
        drop(label);
        drop(insert_node);
        tx.commit().unwrap();
        Fixture {
            path,
            edges,
            hub,
            gilded,
        }
    }
}

/// Reference answer: BFS over the seeded Edges, independent of the engine.
fn reference_reach(edges: &[(i64, i64)], focus: i64, hops: u32) -> HashMap<i64, u32> {
    let mut adjacency: HashMap<i64, Vec<i64>> = HashMap::new();
    for &(a, b) in edges {
        adjacency.entry(a).or_default().push(b);
        adjacency.entry(b).or_default().push(a);
    }
    let mut distance = HashMap::from([(focus, 0u32)]);
    let mut queue = VecDeque::from([focus]);
    while let Some(id) = queue.pop_front() {
        let d = distance[&id];
        if d >= hops {
            continue;
        }
        for &other in adjacency.get(&id).into_iter().flatten() {
            if let std::collections::hash_map::Entry::Vacant(slot) = distance.entry(other) {
                slot.insert(d + 1);
                queue.push_back(other);
            }
        }
    }
    distance
}

/// Runs `f` five times and returns its last result with the median elapsed time, so one cold
/// read or a noisy neighbour cannot fail a budget on its own.
fn median_time<T>(mut f: impl FnMut() -> T) -> (T, Duration) {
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

fn reached(hood: &Neighbourhood) -> BTreeSet<(i64, u32)> {
    hood.nodes.iter().map(|n| (n.node.id, n.hops)).collect()
}

/// The first batch the engine must return: the NODE_CAP nearest Nodes, nearest first, then by id.
fn expected_batch(distance: &HashMap<i64, u32>) -> BTreeSet<(i64, u32)> {
    let mut ordered: Vec<(u32, i64)> = distance.iter().map(|(&id, &d)| (d, id)).collect();
    ordered.sort();
    ordered
        .into_iter()
        .take(NODE_CAP)
        .map(|(d, id)| (id, d))
        .collect()
}

#[test]
fn a_five_thousand_node_world_answers_neighbourhood_queries_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());
    let focus_ids: Vec<i64> = fixture.edges.iter().take(10).map(|e| e.0).collect();

    for &focus in &focus_ids {
        for hops in [1u32, 2] {
            let start = Instant::now();
            let hood =
                neighbourhood(&fixture.path, focus, hops).expect("neighbourhood should succeed");
            let elapsed = start.elapsed();
            eprintln!(
                "{hops}-hop from {focus}: {} of {} Nodes in {elapsed:?}",
                hood.nodes.len(),
                hood.total
            );

            let expected = reference_reach(&fixture.edges, focus, hops);
            assert_eq!(
                hood.total,
                expected.len(),
                "{hops}-hop from {focus} reports the total in range"
            );
            assert_eq!(
                reached(&hood),
                expected_batch(&expected),
                "{hops}-hop from {focus} returns the nearest batch"
            );
            assert!(
                elapsed < budget(NEIGHBOURHOOD_BUDGET),
                "{hops}-hop neighbourhood of {} Nodes took {elapsed:?}, budget {:?}",
                hood.nodes.len(),
                budget(NEIGHBOURHOOD_BUDGET)
            );
        }
    }
}

#[test]
fn a_hub_with_two_thousand_spokes_expands_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());

    let (hood, elapsed) = median_time(|| {
        neighbourhood(&fixture.path, fixture.hub, 1).expect("hub neighbourhood should succeed")
    });

    assert_eq!(
        hood.total,
        SPOKES + 1,
        "the hub and all its spokes are in range"
    );
    assert_eq!(hood.nodes.len(), NODE_CAP, "the first batch is capped");
    assert_eq!(hood.nodes[0].node.id, fixture.hub, "the hub leads");
    assert_eq!(
        hood.edges.len(),
        NODE_CAP - 1,
        "each spoke Edge in the batch is returned, and no other"
    );
    eprintln!("1-hop hub ({SPOKES} spokes): {elapsed:?}");
    assert!(
        elapsed < budget(NEIGHBOURHOOD_BUDGET),
        "2,000-spoke hub took {elapsed:?}, budget {:?}",
        budget(NEIGHBOURHOOD_BUDGET)
    );

    // Two hops from the hub reach the spokes' own neighbours, most of the World.
    let (wide, elapsed) = median_time(|| {
        neighbourhood(&fixture.path, fixture.hub, 2)
            .expect("2-hop hub neighbourhood should succeed")
    });
    let expected = reference_reach(&fixture.edges, fixture.hub, 2);
    assert_eq!(
        wide.total,
        expected.len(),
        "2-hop from the hub reports the total in range"
    );
    assert_eq!(
        reached(&wide),
        expected_batch(&expected),
        "2-hop from the hub returns the nearest batch"
    );
    eprintln!("2-hop hub ({} Nodes): {elapsed:?}", wide.nodes.len());
    assert!(
        elapsed < budget(NEIGHBOURHOOD_BUDGET),
        "2-hop neighbourhood of the hub ({} Nodes) took {elapsed:?}, budget {:?}",
        wide.nodes.len(),
        budget(NEIGHBOURHOOD_BUDGET)
    );
}

#[test]
fn repeated_neighbourhood_queries_on_an_unchanged_five_thousand_node_world_reuse_the_graph() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());

    let cold_start = Instant::now();
    let first =
        neighbourhood(&fixture.path, fixture.hub, 2).expect("first 2-hop query should succeed");
    let cold = cold_start.elapsed();
    let (again, warm) = median_time(|| {
        neighbourhood(&fixture.path, fixture.hub, 2).expect("repeated query should succeed")
    });
    eprintln!(
        "2-hop hub ({} Nodes): first query {cold:?}, repeated query (median of 5) {warm:?}",
        first.nodes.len()
    );

    assert_eq!(
        again, first,
        "a repeated query returns the same neighbourhood"
    );
    assert_eq!(
        graph_cache_loads(&fixture.path),
        1,
        "the unchanged World's graph is loaded once"
    );
    assert!(
        warm < budget(NEIGHBOURHOOD_BUDGET),
        "repeated 2-hop query took {warm:?}, budget {:?}",
        budget(NEIGHBOURHOOD_BUDGET)
    );
}

#[test]
fn searching_five_thousand_titles_stays_within_budget_and_finds_a_typo() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());

    let (hits, elapsed) =
        median_time(|| search_nodes(&fixture.path, "lantrn", None).expect("search should succeed"));

    assert_eq!(
        hits.first().map(|h| h.id),
        Some(fixture.gilded),
        "the typo still ranks the right Node first"
    );
    assert!(hits.len() <= SEARCH_LIMIT);
    eprintln!("search over {NODE_COUNT} Nodes: {elapsed:?}");
    assert!(
        elapsed < budget(SEARCH_BUDGET),
        "search over {NODE_COUNT} Nodes took {elapsed:?}, budget {:?}",
        budget(SEARCH_BUDGET)
    );
}

#[test]
fn all_hops_from_the_two_thousand_spoke_hub_returns_the_nearest_batch_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());
    let expected = reference_reach(&fixture.edges, fixture.hub, u32::MAX);

    let (hood, elapsed) = median_time(|| {
        neighbourhood_page(
            &fixture.path,
            fixture.hub,
            HopLimit::All,
            0,
            world_engine::EdgeFilter::default(),
        )
        .expect("All-hops query should succeed")
    });

    assert_eq!(
        hood.total,
        expected.len(),
        "All hops reports every Node in the World's component"
    );
    assert_eq!(
        reached(&hood),
        expected_batch(&expected),
        "All hops returns the nearest batch"
    );
    assert!(
        hood.truncated,
        "a World this size needs more than one batch"
    );
    eprintln!(
        "All hops from the hub: {} of {} Nodes in {elapsed:?}",
        hood.nodes.len(),
        hood.total
    );
    assert!(
        elapsed < budget(ALL_HOPS_BUDGET),
        "All hops from the hub took {elapsed:?}, budget {:?}",
        budget(ALL_HOPS_BUDGET)
    );
}

#[test]
fn all_hops_from_a_typical_node_returns_the_nearest_batch_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());
    let focus = fixture.edges[7].0;
    let expected = reference_reach(&fixture.edges, focus, u32::MAX);

    let (hood, elapsed) = median_time(|| {
        neighbourhood_page(
            &fixture.path,
            focus,
            HopLimit::All,
            0,
            world_engine::EdgeFilter::default(),
        )
        .expect("All-hops query should succeed")
    });

    assert_eq!(
        hood.total,
        expected.len(),
        "All hops reports every Node in the focus's component"
    );
    assert_eq!(
        reached(&hood),
        expected_batch(&expected),
        "All hops from a typical Node returns the nearest batch"
    );
    eprintln!(
        "All hops from {focus}: {} of {} Nodes in {elapsed:?}",
        hood.nodes.len(),
        hood.total
    );
    assert!(
        elapsed < budget(ALL_HOPS_BUDGET),
        "All hops from a typical Node took {elapsed:?}, budget {:?}",
        budget(ALL_HOPS_BUDGET)
    );
}

#[test]
fn a_capped_all_hops_query_loads_only_the_batch_node_rows() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());

    let before = neighbourhood_node_rows_loaded();
    let hood = neighbourhood_page(
        &fixture.path,
        fixture.hub,
        HopLimit::All,
        0,
        world_engine::EdgeFilter::default(),
    )
    .expect("All-hops query should succeed");

    assert_eq!(hood.nodes.len(), NODE_CAP);
    assert_eq!(
        neighbourhood_node_rows_loaded() - before,
        NODE_CAP as u64,
        "only the returned batch's rows are loaded"
    );
}

#[test]
fn all_hops_show_more_walks_every_batch_once_and_covers_the_whole_component_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());
    let focus = fixture.hub;
    let expected = reference_reach(&fixture.edges, focus, u32::MAX);
    let everything: BTreeSet<(i64, u32)> = expected.iter().map(|(&id, &d)| (id, d)).collect();

    let mut seen = BTreeSet::new();
    let mut offset = 0;
    let mut batches = 0;
    let mut worst = Duration::ZERO;
    loop {
        let start = Instant::now();
        let page = neighbourhood_page(
            &fixture.path,
            focus,
            HopLimit::All,
            offset,
            world_engine::EdgeFilter::default(),
        )
        .expect("show-more batch should succeed");
        let elapsed = start.elapsed();
        worst = worst.max(elapsed);
        batches += 1;

        assert_eq!(
            page.total,
            expected.len(),
            "every batch reports the same total"
        );
        assert_eq!(
            page.offset, offset,
            "the batch starts where the last one ended"
        );
        assert!(page.nodes.len() <= NODE_CAP, "a batch is capped");
        for node in &page.nodes {
            assert!(
                seen.insert((node.node.id, node.hops)),
                "Node {} appears in two batches",
                node.node.id
            );
        }
        assert!(
            elapsed < budget(ALL_HOPS_BUDGET),
            "show-more batch at offset {offset} took {elapsed:?}, budget {:?}",
            budget(ALL_HOPS_BUDGET)
        );
        offset += page.returned;
        if !page.truncated {
            break;
        }
    }

    assert_eq!(
        seen, everything,
        "the batches together are the whole component, no Node missing"
    );
    assert_eq!(
        batches,
        expected.len().div_ceil(NODE_CAP),
        "one batch per NODE_CAP Nodes"
    );
    eprintln!(
        "All hops show-more from the hub: {batches} batches for {} Nodes, slowest batch {worst:?}",
        expected.len()
    );
}

#[test]
fn the_first_all_hops_query_after_each_write_rebuilds_the_graph_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());
    let base_total = reference_reach(&fixture.edges, fixture.hub, u32::MAX).len();
    neighbourhood_page(
        &fixture.path,
        fixture.hub,
        HopLimit::All,
        0,
        world_engine::EdgeFilter::default(),
    )
    .expect("warm-up query should succeed");

    let mut times = Vec::with_capacity(3);
    for round in 0..3 {
        let loads_before = graph_cache_loads(&fixture.path);
        let newcomer = create_node(&fixture.path, &format!("Newcomer {round}"))
            .unwrap()
            .id;
        create_edge(&fixture.path, fixture.hub, newcomer, "joins", false).unwrap();

        let start = Instant::now();
        let page = neighbourhood_page(
            &fixture.path,
            fixture.hub,
            HopLimit::All,
            0,
            world_engine::EdgeFilter::default(),
        )
        .expect("first query after a write should succeed");
        times.push(start.elapsed());

        assert_eq!(
            graph_cache_loads(&fixture.path),
            loads_before + 1,
            "the write forces exactly one rebuild"
        );
        assert_eq!(
            page.total,
            base_total + round + 1,
            "the first query after a write sees the new Node and Edge"
        );
        let around = neighbourhood(&fixture.path, newcomer, 1)
            .expect("newcomer's neighbourhood should succeed");
        assert!(
            around.nodes.iter().any(|n| n.node.id == fixture.hub),
            "the newcomer is linked to the hub the rebuilt graph shows"
        );
    }
    times.sort();
    let median = times[1];
    eprintln!("first All-hops query after a write (rebuild, median of 3): {median:?}");
    assert!(
        median < budget(CACHE_REBUILD_BUDGET),
        "first query after a write took {median:?}, budget {:?}",
        budget(CACHE_REBUILD_BUDGET)
    );
}

/// Deleting the hub removes every spoke Edge in one step; undo and redo bring them back and take
/// them away again. Timed as one bulk write each, so the journal's cost on bulk writes is visible.
#[test]
fn deleting_the_hub_and_undoing_and_redoing_it_stays_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());

    let started = Instant::now();
    let removed = delete_node(&fixture.path, fixture.hub).unwrap();
    let deleted = started.elapsed();
    eprintln!("hub delete {deleted:?}");
    assert_eq!(removed, SPOKES, "every spoke Edge goes with the hub");

    let started = Instant::now();
    undo(&fixture.path).unwrap();
    let undone = started.elapsed();
    assert_eq!(
        edges_of_node(&fixture.path, fixture.hub).unwrap().len(),
        SPOKES,
        "the spokes are back"
    );

    let started = Instant::now();
    redo(&fixture.path).unwrap();
    let redone = started.elapsed();
    assert!(
        get_node(&fixture.path, fixture.hub).is_err(),
        "redo deletes the hub again"
    );

    eprintln!("hub delete {deleted:?}, undo {undone:?}, redo {redone:?}");
    assert!(
        deleted < budget(BULK_WRITE_BUDGET),
        "deleting the hub took {deleted:?}"
    );
    assert!(
        undone < budget(BULK_WRITE_BUDGET),
        "undoing the hub delete took {undone:?}"
    );
    assert!(
        redone < budget(BULK_WRITE_BUDGET),
        "redoing the hub delete took {redone:?}"
    );
}

/// Typing: many rapid edits to one field with one group key on a five-thousand-Node World.
#[test]
fn rapid_text_edits_on_a_five_thousand_node_world_stay_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fixture = seed_world(dir.path());
    let started = Instant::now();
    for keystroke in 0..200 {
        let text = format!("A tavern with {keystroke} keystrokes.");
        set_node_text(
            &fixture.path,
            fixture.gilded,
            TextField::Hook,
            &text,
            Some("hook"),
        )
        .unwrap();
    }
    let elapsed = started.elapsed();
    eprintln!(
        "200 grouped text edits took {elapsed:?} ({:?} each)",
        elapsed / 200
    );
    assert!(
        elapsed / 200 < budget(TEXT_EDIT_BUDGET),
        "a text edit took {:?} on average",
        elapsed / 200
    );
}
