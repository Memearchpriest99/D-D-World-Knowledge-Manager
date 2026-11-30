//! The revision-keyed graph cache (ADR 0008, ticket 15). Every assertion goes through the
//! public commands: neighbourhood queries and the writes that change the World. The load
//! counter is a test hook, used only to check when the graph is rebuilt.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use std::sync::{Mutex, MutexGuard};

use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, delete_edge, graph_cache_loads, graph_cache_size,
    neighbourhood, rename_edge, set_edge_containment, Neighbourhood,
};

/// The cache is one process-wide structure, so tests in this file take turns: a test's Worlds
/// must not be evicted by another test running at the same moment.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn new_world(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{name}.world"));
    create_world(&path, name).expect("world should be created");
    path
}

fn predicates(hood: &Neighbourhood) -> Vec<String> {
    let mut out: Vec<String> = hood.edges.iter().map(|e| e.predicate.clone()).collect();
    out.sort();
    out
}

/// A World with a focus Node, one Node it funds, and the Edge between them.
/// Returns (focus id, other id, edge id).
fn seeded(path: &Path) -> (i64, i64, i64) {
    let focus = create_node(path, "King Aldric").unwrap().id;
    let other = create_node(path, "Lord Mire").unwrap().id;
    let edge = create_edge(path, focus, other, "funds", false).unwrap().id;
    (focus, other, edge)
}

#[test]
fn repeated_queries_on_an_unchanged_world_do_not_rebuild_the_graph() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let path = new_world(dir.path(), "Eldermarch");
    let (focus, _, _) = seeded(&path);

    let first = neighbourhood(&path, focus, 2).unwrap();
    assert_eq!(
        graph_cache_loads(&path),
        1,
        "the first query loads the graph once"
    );

    for _ in 0..5 {
        let again = neighbourhood(&path, focus, 2).unwrap();
        assert_eq!(again, first, "a cached answer is the same answer");
    }
    assert_eq!(graph_cache_loads(&path), 1, "unchanged World: no rebuild");
}

#[test]
fn the_first_query_after_each_write_reflects_it_and_rebuilds_once() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let path = new_world(dir.path(), "Eldermarch");
    let (focus, _, funds) = seeded(&path);
    neighbourhood(&path, focus, 1).unwrap();
    let mut loads = graph_cache_loads(&path);

    // New Edge to a new Node.
    let third = create_node(&path, "The Red Hand").unwrap().id;
    create_edge(&path, focus, third, "trades with", false).unwrap();
    let hood = neighbourhood(&path, focus, 1).unwrap();
    assert!(
        hood.nodes.iter().any(|n| n.node.id == third),
        "new Node is visible"
    );
    assert_eq!(predicates(&hood), vec!["funds", "trades with"]);
    assert_eq!(
        graph_cache_loads(&path),
        loads + 1,
        "one rebuild after the write"
    );
    loads += 1;
    neighbourhood(&path, focus, 1).unwrap();
    assert_eq!(
        graph_cache_loads(&path),
        loads,
        "no rebuild without a write"
    );

    // Renamed Edge.
    rename_edge(&path, funds, "bankrolls").unwrap();
    let hood = neighbourhood(&path, focus, 1).unwrap();
    assert_eq!(
        predicates(&hood),
        vec!["bankrolls", "trades with"],
        "rename is visible"
    );
    assert_eq!(graph_cache_loads(&path), loads + 1);
    loads += 1;

    // Containment flag flipped.
    set_edge_containment(&path, funds, true).unwrap();
    let hood = neighbourhood(&path, focus, 1).unwrap();
    let flipped = hood
        .edges
        .iter()
        .find(|e| e.id == funds)
        .expect("edge is still walked");
    assert!(flipped.containment, "containment flag is visible");
    assert_eq!(graph_cache_loads(&path), loads + 1);
    loads += 1;

    // Deleted Edge.
    delete_edge(&path, funds).unwrap();
    let hood = neighbourhood(&path, focus, 1).unwrap();
    assert_eq!(
        predicates(&hood),
        vec!["trades with"],
        "deleted Edge is gone"
    );
    assert_eq!(graph_cache_loads(&path), loads + 1);
}

#[test]
fn a_write_to_one_world_leaves_another_worlds_cache_alone() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let a = new_world(dir.path(), "Alpha");
    let b = new_world(dir.path(), "Beta");
    let (a_focus, _, _) = seeded(&a);
    let (b_focus, _, _) = seeded(&b);
    neighbourhood(&a, a_focus, 1).unwrap();
    neighbourhood(&b, b_focus, 1).unwrap();

    let extra = create_node(&a, "The Far Isles").unwrap().id;
    create_edge(&a, a_focus, extra, "rules", false).unwrap();

    neighbourhood(&b, b_focus, 1).unwrap();
    assert_eq!(
        graph_cache_loads(&b),
        1,
        "Beta is unchanged, so it is not rebuilt"
    );
    let hood_a = neighbourhood(&a, a_focus, 1).unwrap();
    assert_eq!(
        graph_cache_loads(&a),
        2,
        "Alpha is rebuilt once after its write"
    );
    assert!(hood_a.nodes.iter().any(|n| n.node.id == extra));
}

#[test]
fn a_replaced_world_file_is_not_served_from_the_cache_even_at_the_same_revision() {
    let _serial = serial();
    // Two Worlds built by the same writes, so they share a revision and Node ids. Only the
    // final Predicate differs, and it has the same length, so only the file's identity differs.
    let dir = tempdir().unwrap();
    let original = new_world(dir.path(), "Original");
    let (focus, _, funds) = seeded(&original);
    rename_edge(&original, funds, "funds").unwrap();
    assert_eq!(
        predicates(&neighbourhood(&original, focus, 1).unwrap()),
        vec!["funds"]
    );

    let twin_dir = tempdir().unwrap();
    let twin = new_world(twin_dir.path(), "Twin");
    let (twin_focus, _, twin_funds) = seeded(&twin);
    rename_edge(&twin, twin_funds, "fears").unwrap();
    assert_eq!(twin_focus, focus, "same ids in both Worlds");
    assert_eq!(
        world_engine::world_revision(&twin).unwrap(),
        world_engine::world_revision(&original).unwrap(),
        "same revision in both Worlds"
    );

    fs::copy(&twin, &original).unwrap();
    let hood = neighbourhood(&original, focus, 1).unwrap();
    assert_eq!(
        predicates(&hood),
        vec!["fears"],
        "the replaced file is read, not the cached one"
    );
}

#[test]
fn the_cache_holds_a_bounded_number_of_worlds() {
    let _serial = serial();
    let dir = tempdir().unwrap();
    let worlds: Vec<PathBuf> = (0..6)
        .map(|i| new_world(dir.path(), &format!("World{i}")))
        .collect();
    let mut focus_ids = Vec::new();
    for path in &worlds {
        let (focus, _, _) = seeded(path);
        focus_ids.push(focus);
        neighbourhood(path, focus, 1).unwrap();
        assert!(
            graph_cache_size() <= 4,
            "at most a few Worlds are kept at once"
        );
    }
    assert_eq!(graph_cache_loads(&worlds[0]), 1);
    // The first World has been evicted by the later ones, so it is rebuilt on its next query.
    neighbourhood(&worlds[0], focus_ids[0], 1).unwrap();
    assert_eq!(graph_cache_loads(&worlds[0]), 2);
}

#[test]
fn threads_with_their_own_worlds_see_each_write_on_the_next_query() {
    let _serial = serial();
    let handles: Vec<_> = (0..4)
        .map(|i| {
            thread::spawn(move || {
                let dir = tempdir().unwrap();
                let path = new_world(dir.path(), &format!("Thread{i}"));
                let focus = create_node(&path, "Focus").unwrap().id;
                for round in 0..10 {
                    let other = create_node(&path, &format!("Node {round}")).unwrap().id;
                    create_edge(&path, focus, other, "links to", false).unwrap();
                    let hood = neighbourhood(&path, focus, 1).unwrap();
                    assert_eq!(
                        hood.nodes.len(),
                        round + 2,
                        "every write is visible to the next query"
                    );
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("thread should finish");
    }
}
