//! Reversing an Edge (hardening decision 6): source and target swap, everything else about the Edge
//! stays, one undo step restores the direction, and a structural Edge that would close a loop in
//! its new direction is refused by the shared write path with nothing changed.
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, edges_of_node, get_edge, redo, reverse_edge,
    set_edge_certainty, set_edge_containment, set_edge_time_state, set_node_text, undo, Certainty,
    EngineError, TextField, TimeState,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn node(path: &Path, title: &str) -> i64 {
    create_node(path, title).unwrap().id
}

/// The mention flag is not part of the public Edge, so the test reads it from the file.
fn from_mention(path: &Path, id: i64) -> bool {
    let conn = Connection::open(path).unwrap();
    let flag: i64 = conn
        .query_row(
            "SELECT from_mention FROM edges WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .unwrap();
    flag == 1
}

fn set_from_mention(path: &Path, id: i64) {
    let conn = Connection::open(path).unwrap();
    conn.execute(
        "UPDATE edges SET from_mention = 1 WHERE id = ?1",
        params![id],
    )
    .unwrap();
}

#[test]
fn reversing_swaps_source_and_target_and_keeps_the_rest_of_the_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Harasia");
    let b = node(&path, "The Sapphire Empire");
    let edge = create_edge(&path, a, b, "rules", false).unwrap().id;
    set_edge_time_state(&path, edge, TimeState::Past).unwrap();
    set_edge_certainty(&path, edge, Certainty::Rumor).unwrap();
    set_from_mention(&path, edge);
    let before = get_edge(&path, edge).unwrap();

    let after = reverse_edge(&path, edge).unwrap();

    assert_eq!(after.id, edge);
    assert_eq!((after.source, after.target), (b, a));
    assert_eq!(after.predicate, before.predicate);
    assert_eq!(after.time_state, before.time_state);
    assert_eq!(after.certainty, before.certainty);
    assert_eq!(after.containment, before.containment);
    assert_eq!(get_edge(&path, edge).unwrap(), after);
    assert!(
        !from_mention(&path, edge),
        "a reversed Edge is the DM's own, no longer a mention Edge"
    );
}

#[test]
fn a_reversed_mention_edge_survives_a_save_of_its_new_source() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = node(&path, "King Aldric");
    let hand = node(&path, "The Red Hand");
    set_node_text(
        &path,
        king,
        TextField::Hook,
        &format!("Funds @[The Red Hand](node:{hand})"),
        None,
    )
    .unwrap();
    let mention_edge = edges_of_node(&path, king).unwrap()[0].edge.id;

    reverse_edge(&path, mention_edge).unwrap();
    // Saving the Red Hand's own text, which never mentions the King, must not drop the Edge.
    set_node_text(&path, hand, TextField::Hook, "A secret cabal", None).unwrap();

    let after = get_edge(&path, mention_edge).expect("the reversed Edge is still there");
    assert_eq!((after.source, after.target), (hand, king));
}

#[test]
fn reversing_a_containment_edge_keeps_its_containment_flag() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let child = node(&path, "Old Keep");
    let parent = node(&path, "Harasia");
    let edge = create_edge(&path, child, parent, "is in", true).unwrap().id;

    let after = reverse_edge(&path, edge).unwrap();

    assert!(after.containment);
    assert_eq!((after.source, after.target), (parent, child));
}

#[test]
fn reversing_a_containment_edge_that_would_close_a_loop_is_refused_and_nothing_changes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    let c = node(&path, "Cedar");
    // Alder is in Birch, Birch is in Cedar, and Alder is also directly in Cedar: a valid diamond.
    create_edge(&path, a, b, "is in", true).unwrap();
    create_edge(&path, b, c, "is in", true).unwrap();
    let direct = create_edge(&path, a, c, "is in", true).unwrap().id;
    let before = get_edge(&path, direct).unwrap();

    // Turned round, Cedar would be inside Alder, which is inside Birch, which is inside Cedar.
    let err = reverse_edge(&path, direct).unwrap_err();

    assert!(
        matches!(err, EngineError::ContainmentLoop { .. }),
        "got {err:?}"
    );
    let text = err.to_string();
    assert!(text.contains("is already inside"), "{text}");
    assert_eq!(get_edge(&path, direct).unwrap(), before);
}

#[test]
fn reversing_a_past_containment_edge_is_not_checked_for_loops() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    create_edge(&path, a, b, "is in", true).unwrap();
    // Past containment is not structural, so Birch can be recorded as having been inside Alder.
    let past = create_edge(&path, b, a, "was in", false).unwrap().id;
    set_edge_time_state(&path, past, TimeState::Past).unwrap();
    set_edge_containment(&path, past, true).unwrap();

    let after = reverse_edge(&path, past).expect("a past Edge is not structural");
    assert_eq!((after.source, after.target), (a, b));
}

#[test]
fn one_undo_step_restores_the_original_direction_and_redo_puts_it_back() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Harasia");
    let b = node(&path, "The Sapphire Empire");
    let edge = create_edge(&path, a, b, "rules", false).unwrap().id;

    reverse_edge(&path, edge).unwrap();
    let history = undo(&path).unwrap();
    let restored = get_edge(&path, edge).unwrap();
    assert_eq!((restored.source, restored.target), (a, b));
    assert_eq!(history.redo_label.as_deref(), Some("Reverse Edge rules"));

    redo(&path).unwrap();
    let again = get_edge(&path, edge).unwrap();
    assert_eq!((again.source, again.target), (b, a));
}

#[test]
fn an_unknown_edge_is_not_found_and_writes_nothing() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = reverse_edge(&path, 9999).unwrap_err();

    assert!(
        matches!(err, EngineError::EdgeNotFound(9999)),
        "got {err:?}"
    );
}
