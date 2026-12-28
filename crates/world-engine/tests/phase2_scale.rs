//! Phase 2 scale: filtered queries after a flip, a bulk flip with undo, a 50-bullet Session Log and a large Checkpoint.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection};
use tempfile::tempdir;
use world_engine::{
    checkpoint_on_open, create_historical_event, create_node, create_world, graph_cache_loads,
    list_checkpoints, list_labels, list_unplaced, neighbourhood_page, redo, restore_checkpoint,
    session_proposals, set_checkpoint_dir, set_edge_certainty, set_edge_time_state,
    set_edges_time_state, set_node_labels, tree_view, undo, update_node, Certainty, EdgeFilter,
    HopLimit, NodeContent, RestoreChats, TimeState, NODE_CAP,
};

mod support;
use support::timing::{best_of, budget};

const NODE_COUNT: usize = 5_000;
const EDGE_COUNT: usize = 15_000;
const SPOKES: usize = 2_000;
const BULK_FLIP: usize = 2_000;
const BULLETS: usize = 50;
const MENTIONS_PER_BULLET: usize = 3;

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Warm queries get the budgets of tests/scale.rs and tests/edge_state_scale.rs (release, debug).
const WARM_BUDGET: (u64, u64) = (100, 500);
/// The first query after a write (a graph rebuild and a filter index) gets the larger rebuild budget.
const FIRST_QUERY_BUDGET: (u64, u64) = (250, 1000);
/// A bulk write of thousands of rows, as tests/scale.rs (hub delete): one command, one undo step.
const BULK_WRITE_BUDGET: (u64, u64) = (500, 2500);
/// A Checkpoint of the large World, as tests/checkpoints.rs (open trigger).
const CHECKPOINT_BUDGET: (u64, u64) = (250, 1000);
/// A restore copies the World back over the file and first checkpoints the current state, so it
/// is two whole-file copies: budgeted as a bulk write, not as one copy.
const RESTORE_BUDGET: (u64, u64) = (500, 2500);

const COMBINATIONS: [EdgeFilter; 4] = [
    EdgeFilter {
        include_past: false,
        include_rumors: false,
        as_of: None,
        audience: None,
    },
    EdgeFilter {
        include_past: false,
        include_rumors: true,
        as_of: None,
        audience: None,
    },
    EdgeFilter {
        include_past: true,
        include_rumors: false,
        as_of: None,
        audience: None,
    },
    EdgeFilter {
        include_past: true,
        include_rumors: true,
        as_of: None,
        audience: None,
    },
];

fn count(path: &Path, sql: &str) -> i64 {
    Connection::open(path)
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

fn past_edges(path: &Path) -> i64 {
    count(path, "SELECT COUNT(*) FROM edges WHERE time_state = 'past'")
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

/// One seeded Edge, as the reference sees it.
#[derive(Clone, Copy)]
struct Seeded {
    source: i64,
    target: i64,
    past: bool,
    rumor: bool,
    containment: bool,
}

/// Only current, canon containment Edges are structural, whatever the filter shows.
fn structural(e: &Seeded) -> bool {
    e.containment && !e.past && !e.rumor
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

/// Reference: depths below `root` over the structural containment Edges (child to container).
fn reference_tree(edges: &[Seeded], root: i64) -> HashMap<i64, u32> {
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    for e in edges.iter().filter(|e| structural(e)) {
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

/// Reference: the Nodes that no structural containment Edge touches.
fn reference_unplaced(edges: &[Seeded], node_count: usize) -> usize {
    let mut placed: HashSet<i64> = HashSet::new();
    for e in edges.iter().filter(|e| structural(e)) {
        placed.insert(e.source);
        placed.insert(e.target);
    }
    node_count - placed.len()
}

fn linked_pairs(edges: &[Seeded]) -> HashSet<(i64, i64)> {
    edges
        .iter()
        .flat_map(|e| [(e.source, e.target), (e.target, e.source)])
        .collect()
}

/// Every filter combination, right after a flip: the first query rebuilds the graph once and answers
/// within the rebuild budget; the answers match the reference, and the warm queries stay within budget.
#[test]
fn every_filter_combination_answers_right_after_a_flip_within_budget_and_matches_a_reference() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let mut fx = seed(dir.path());
    let path = fx.path.clone();

    for (round, f) in COMBINATIONS.into_iter().enumerate() {
        // Alternate a Time State flip and a Certainty flip, each on a different Edge that the
        // current filter would show, so every round changes what the next query admits.
        let index = if round % 2 == 0 {
            fx.edges
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.past && !e.containment)
                .nth(round)
                .map(|(i, _)| i)
                .unwrap()
        } else {
            fx.edges
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.rumor && !e.containment)
                .nth(round)
                .map(|(i, _)| i)
                .unwrap()
        };
        let id = fx.edge_ids[index];
        let loads = graph_cache_loads(&path);
        if round % 2 == 0 {
            set_edge_time_state(&path, id, TimeState::Past).unwrap();
            fx.edges[index].past = true;
        } else {
            set_edge_certainty(&path, id, Certainty::Rumor).unwrap();
            fx.edges[index].rumor = true;
        }

        let start = Instant::now();
        let hood = neighbourhood_page(&path, fx.hub, HopLimit::All, 0, f)
            .expect("neighbourhood after a flip");
        let first = start.elapsed();
        assert!(
            first <= budget(FIRST_QUERY_BUDGET),
            "{f:?}: first neighbourhood after a flip took {first:?}"
        );
        assert_eq!(
            graph_cache_loads(&path) - loads,
            1,
            "{f:?}: the flip forces exactly one rebuild"
        );

        let reach = reference_reach(&fx.edges, fx.hub, f);
        assert_eq!(
            hood.total,
            reach.len(),
            "{f:?}: reach after the flip matches the reference"
        );
        assert_eq!(hood.nodes.len(), NODE_CAP.min(reach.len()));
        for n in &hood.nodes {
            assert_eq!(
                reach.get(&n.node.id).copied(),
                Some(n.hops),
                "{f:?}: hops of {}",
                n.node.title
            );
        }
        let (warm, warm_time) = best_of(5, || {
            neighbourhood_page(&path, fx.hub, HopLimit::All, 0, f).unwrap()
        });
        assert_eq!(warm, hood, "{f:?}: the warm answer equals the first answer");
        assert!(
            warm_time <= budget(WARM_BUDGET),
            "{f:?}: warm neighbourhood took {warm_time:?}"
        );

        let tree_reference = reference_tree(&fx.edges, fx.hub);
        let (tree, tree_time) = best_of(5, || {
            tree_view(&path, Some(fx.hub), HopLimit::All, 0, false, f).unwrap()
        });
        assert_eq!(
            tree.total,
            tree_reference.len(),
            "{f:?}: tree reach matches the reference"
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

        let (unplaced, unplaced_time) = best_of(5, || list_unplaced(&path, 0, f).unwrap());
        assert_eq!(
            unplaced.total,
            reference_unplaced(&fx.edges, NODE_COUNT + 1),
            "{f:?}: unplaced matches"
        );
        assert!(
            unplaced_time <= budget(WARM_BUDGET),
            "{f:?}: unplaced took {unplaced_time:?}"
        );

        eprintln!("{f:?}: first after flip {first:?}, neighbourhood {warm_time:?}, tree {tree_time:?}, unplaced {unplaced_time:?}");
    }
}

/// One command flips 2,000 Edges; its undo and redo are each one step, each within the bulk budget,
/// and the neighbourhood answers match the reference in every state. Each round times the flip, the
/// undo and the redo, then undoes the redo, so the next round starts from the same World. Each step
/// keeps its fastest round.
#[test]
fn a_bulk_flip_of_two_thousand_edges_and_its_undo_and_redo_stay_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let mut fx = seed(dir.path());
    let path = fx.path.clone();
    let before = past_edges(&path);

    let chosen: Vec<usize> = fx
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.past && !e.containment)
        .map(|(i, _)| i)
        .take(BULK_FLIP)
        .collect();
    assert_eq!(
        chosen.len(),
        BULK_FLIP,
        "the World has enough current Edges to flip"
    );
    let ids: Vec<i64> = chosen.iter().map(|&i| fx.edge_ids[i]).collect();

    // Fastest round for each of: flip, undo, redo.
    let mut fastest = [Duration::MAX; 3];
    for _ in 0..3 {
        let start = Instant::now();
        let flipped = set_edges_time_state(&path, &ids, TimeState::Past).unwrap();
        fastest[0] = fastest[0].min(start.elapsed());
        assert_eq!(flipped.len(), BULK_FLIP);
        assert_eq!(
            past_edges(&path),
            before + BULK_FLIP as i64,
            "every chosen Edge is past"
        );
        for &i in &chosen {
            fx.edges[i].past = true;
        }
        let hood =
            neighbourhood_page(&path, fx.hub, HopLimit::All, 0, EdgeFilter::default()).unwrap();
        assert_eq!(
            hood.total,
            reference_reach(&fx.edges, fx.hub, EdgeFilter::default()).len(),
            "after the flip"
        );

        let start = Instant::now();
        undo(&path).unwrap();
        fastest[1] = fastest[1].min(start.elapsed());
        assert_eq!(past_edges(&path), before, "one undo puts every Edge back");
        for &i in &chosen {
            fx.edges[i].past = false;
        }
        let hood =
            neighbourhood_page(&path, fx.hub, HopLimit::All, 0, EdgeFilter::default()).unwrap();
        assert_eq!(
            hood.total,
            reference_reach(&fx.edges, fx.hub, EdgeFilter::default()).len(),
            "after the undo"
        );

        let start = Instant::now();
        redo(&path).unwrap();
        fastest[2] = fastest[2].min(start.elapsed());
        assert_eq!(
            past_edges(&path),
            before + BULK_FLIP as i64,
            "one redo flips them all again"
        );

        // Back to the start for the next round.
        undo(&path).unwrap();
        for &i in &chosen {
            fx.edges[i].past = false;
        }
        assert_eq!(past_edges(&path), before, "the undo restores the start");
    }

    let [flip_time, undo_time, redo_time] = fastest;
    eprintln!("bulk flip of {BULK_FLIP} Edges: flip {flip_time:?}, undo {undo_time:?}, redo {redo_time:?} (best of 3)");
    assert!(
        flip_time <= budget(BULK_WRITE_BUDGET),
        "flip took {flip_time:?}"
    );
    assert!(
        undo_time <= budget(BULK_WRITE_BUDGET),
        "undo took {undo_time:?}"
    );
    assert!(
        redo_time <= budget(BULK_WRITE_BUDGET),
        "redo took {redo_time:?}"
    );
}

/// A fifty-bullet Session Log over 150 distinct Nodes: the proposals are complete and warm within budget,
/// and converting the log is one step with an "involved in" Edge per Node and one "recorded in" Edge.
#[test]
fn a_fifty_bullet_session_log_on_the_large_world_is_complete_and_converts_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fx = seed(dir.path());
    let path = fx.path.clone();

    let mentioned: Vec<(i64, String)> = {
        let conn = Connection::open(&path).unwrap();
        let mut stmt = conn
            .prepare("SELECT id, title FROM nodes WHERE id <> ?1 ORDER BY id LIMIT ?2")
            .unwrap();
        let rows = stmt
            .query_map(
                params![fx.hub, (BULLETS * MENTIONS_PER_BULLET) as i64],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    assert_eq!(mentioned.len(), BULLETS * MENTIONS_PER_BULLET);

    let label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Session Log")
        .expect("the built-in label")
        .id;
    let session = create_node(&path, "Session 1").unwrap().id;
    set_node_labels(&path, session, &[label]).unwrap();
    let mention = |k: usize| {
        let (id, title) = &mentioned[k];
        format!("@[{title}](node:{id})")
    };
    let bullets: Vec<String> = (0..BULLETS)
        .map(|i| {
            let k = i * MENTIONS_PER_BULLET;
            format!(
                "Bullet {i}: {} met {} and {}",
                mention(k),
                mention(k + 1),
                mention(k + 2)
            )
        })
        .collect();
    update_node(
        &path,
        session,
        NodeContent {
            title: "Session 1".into(),
            hook: String::new(),
            traits: bullets,
            secrets: String::new(),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    // Expected new-Edge proposals: every pair of mentioned Nodes in a bullet that no Edge links yet.
    let linked = linked_pairs(&fx.edges);
    let mut expected_new = 0;
    for i in 0..BULLETS {
        let ids: Vec<i64> = (0..MENTIONS_PER_BULLET)
            .map(|k| mentioned[i * MENTIONS_PER_BULLET + k].0)
            .collect();
        for (a, rest) in ids.iter().enumerate() {
            for b in &ids[a + 1..] {
                if !linked.contains(&(*rest, *b)) {
                    expected_new += 1;
                }
            }
        }
    }
    assert!(expected_new > 0, "the reference leaves some pairs unlinked");

    let (proposals, warm) = best_of(5, || session_proposals(&path, session).unwrap());
    let new_total: usize = proposals.new_edges.len();
    assert_eq!(
        new_total, expected_new,
        "every unlinked pair of every bullet is proposed"
    );
    assert_eq!(
        proposals.convert.as_ref().map(|c| c.mentioned_count),
        Some(BULLETS * MENTIONS_PER_BULLET)
    );
    assert!(warm <= budget(WARM_BUDGET), "warm proposals took {warm:?}");

    let start = Instant::now();
    let event = create_historical_event(&path, session, None).unwrap();
    let convert = start.elapsed();
    assert_eq!(
        event.edges.len(),
        BULLETS * MENTIONS_PER_BULLET + 1,
        "involved in each Node, and recorded in the log"
    );
    assert!(
        session_proposals(&path, session).unwrap().convert.is_none(),
        "the log is converted once"
    );
    eprintln!("50-bullet log: proposals {warm:?}, convert to Historical Event {convert:?}");
    assert!(
        convert <= budget(BULK_WRITE_BUDGET),
        "converting the log took {convert:?}"
    );
}

/// A Checkpoint of the large World on open, then a restore of it after a change: both within budget,
/// and the restore brings back the checkpointed content. Each round changes the World and takes a
/// Checkpoint, and the fastest round is the one compared with the budget. The restore brings back the
/// newest Checkpoint.
#[test]
fn a_checkpoint_of_the_large_world_on_open_and_its_restore_stay_within_budget() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let fx = seed(dir.path());
    let path = fx.path.clone();
    set_checkpoint_dir(&dir.path().join("checkpoints"));

    let mut fastest_open = Duration::MAX;
    let mut nodes_at_newest = 0;
    for round in 0..3 {
        // Each command changes the World since its newest Checkpoint, so every round takes one.
        create_node(&path, &format!("Changed before opening {round}")).unwrap();
        nodes_at_newest = count(&path, "SELECT COUNT(*) FROM nodes");

        let start = Instant::now();
        let outcome = checkpoint_on_open(&path);
        fastest_open = fastest_open.min(start.elapsed());
        assert!(
            matches!(outcome, world_engine::CheckpointOutcome::Taken(_)),
            "got {outcome:?}"
        );
    }
    assert!(
        fastest_open <= budget(CHECKPOINT_BUDGET),
        "checkpoint on open took {fastest_open:?}"
    );

    create_node(&path, "After the checkpoint").unwrap();
    let list = list_checkpoints(&path).unwrap();
    assert_eq!(list.len(), 3, "one Checkpoint per round, newest first");

    let start = Instant::now();
    restore_checkpoint(&path, &list[0].id, RestoreChats::KeepCurrent).unwrap();
    let restore_time = start.elapsed();
    assert_eq!(
        count(&path, "SELECT COUNT(*) FROM nodes"),
        nodes_at_newest,
        "the restore brings back the checkpointed Nodes"
    );
    assert_eq!(
        count(
            &path,
            "SELECT COUNT(*) FROM nodes WHERE title = 'After the checkpoint'"
        ),
        0
    );
    assert_eq!(
        count(&path, "SELECT COUNT(*) FROM edges"),
        EDGE_COUNT as i64,
        "the Edges come back too"
    );
    eprintln!("checkpoint on open (best of 3) {fastest_open:?}, restore {restore_time:?}");
    assert!(
        restore_time <= budget(RESTORE_BUDGET),
        "restore took {restore_time:?}"
    );
}
