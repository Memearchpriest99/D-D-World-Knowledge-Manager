//! Only current, canon containment Edges are structural (ADRs 0015, 0016, hardening decision 1):
//! the loop check, the first container and clustering ignore past and rumored ones, and one check
//! in the shared write path refuses any write that closes a loop, naming the blocking chain.
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_child_node, create_edge, create_node, create_world, get_edge, list_unplaced, redo,
    set_edge_certainty, set_edge_containment, set_edge_time_state, set_edges_time_state, tree_view,
    undo, Certainty, EdgeFilter, EngineError, HopLimit, TimeState,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn node(path: &Path, title: &str) -> i64 {
    create_node(path, title).unwrap().id
}

fn everything() -> EdgeFilter {
    EdgeFilter {
        include_past: true,
        include_rumors: true,
        as_of: None,
        audience: None,
    }
}

fn parent_of(path: &Path, filter: EdgeFilter, id: i64) -> Option<i64> {
    let view = tree_view(path, None, HopLimit::All, 0, false, filter).unwrap();
    view.nodes
        .iter()
        .find(|n| n.node.id == id)
        .unwrap_or_else(|| panic!("node {id} not in the tree"))
        .parent_id
}

fn assert_loop(err: EngineError) -> String {
    assert!(
        matches!(err, EngineError::ContainmentLoop { .. }),
        "got {err:?}"
    );
    err.to_string()
}

#[test]
fn a_past_containment_edge_does_not_block_the_reverse_current_one() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Old Keep");
    let b = node(&path, "New Town");
    let was = create_edge(&path, a, b, "was in", true).unwrap().id;
    set_edge_time_state(&path, was, TimeState::Past).unwrap();

    create_edge(&path, b, a, "is in", true).expect("past containment must not block");
}

#[test]
fn a_rumored_containment_edge_does_not_block_the_reverse_current_one() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Old Keep");
    let b = node(&path, "New Town");
    let rumor = create_edge(&path, a, b, "is in", true).unwrap().id;
    set_edge_certainty(&path, rumor, Certainty::Rumor).unwrap();

    create_edge(&path, b, a, "is in", true).expect("rumored containment must not block");
}

#[test]
fn flipping_a_past_edge_back_to_current_is_refused_when_it_closes_a_loop_and_names_the_chain() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    let c = node(&path, "Cedar");
    let was = create_edge(&path, a, b, "was in", true).unwrap().id;
    set_edge_time_state(&path, was, TimeState::Past).unwrap();
    create_edge(&path, b, c, "is in", true).unwrap();
    create_edge(&path, c, a, "is in", true).unwrap();
    // Cedar is in Alder, Birch is in Cedar; Alder in Birch again would close the loop.

    let text = assert_loop(set_edge_time_state(&path, was, TimeState::Current).unwrap_err());

    assert!(
        text.contains("\"Birch\" is already inside \"Cedar\", which is inside \"Alder\""),
        "the message names the chain: {text}"
    );
    assert_eq!(get_edge(&path, was).unwrap().time_state, TimeState::Past);
}

#[test]
fn flipping_a_rumored_edge_to_canon_is_refused_when_it_closes_a_loop() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    let rumor = create_edge(&path, a, b, "is in", true).unwrap().id;
    set_edge_certainty(&path, rumor, Certainty::Rumor).unwrap();
    create_edge(&path, b, a, "is in", true).unwrap();

    assert_loop(set_edge_certainty(&path, rumor, Certainty::Canon).unwrap_err());

    assert_eq!(get_edge(&path, rumor).unwrap().certainty, Certainty::Rumor);
}

#[test]
fn marking_a_list_current_refuses_the_whole_list_and_saves_nothing() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    let c = node(&path, "Cedar");
    let ab = create_edge(&path, a, b, "was in", true).unwrap().id;
    let ac = create_edge(&path, a, c, "was in", true).unwrap().id;
    set_edges_time_state(&path, &[ab, ac], TimeState::Past).unwrap();
    create_edge(&path, b, a, "is in", true).unwrap();

    assert_loop(set_edges_time_state(&path, &[ac, ab], TimeState::Current).unwrap_err());

    assert_eq!(get_edge(&path, ac).unwrap().time_state, TimeState::Past);
}

#[test]
fn setting_the_containment_flag_on_a_plain_link_goes_through_the_same_check() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    create_edge(&path, b, a, "is in", true).unwrap();
    let link = create_edge(&path, a, b, "borders", false).unwrap().id;

    let text = assert_loop(set_edge_containment(&path, link, true).unwrap_err());

    assert!(
        text.contains("\"Alder\" is already inside \"Birch\"")
            || text.contains("\"Birch\" is already inside \"Alder\""),
        "{text}"
    );
}

#[test]
fn a_past_plain_link_may_take_the_flag_but_cannot_then_become_current() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    create_edge(&path, b, a, "is in", true).unwrap();
    let link = create_edge(&path, a, b, "was in", false).unwrap().id;
    set_edge_time_state(&path, link, TimeState::Past).unwrap();

    set_edge_containment(&path, link, true).expect("a past Edge is not structural");

    assert_loop(set_edge_time_state(&path, link, TimeState::Current).unwrap_err());
}

#[test]
fn a_node_cannot_contain_itself_by_any_path() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");

    let text = assert_loop(create_edge(&path, a, a, "is in", true).unwrap_err());

    assert!(text.contains("\"Alder\""), "{text}");
}

#[test]
fn a_chain_of_three_is_named_in_the_error() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let x = node(&path, "X");
    let y = node(&path, "Y");
    let z = node(&path, "Z");
    create_edge(&path, x, y, "is in", true).unwrap();
    create_edge(&path, y, z, "is in", true).unwrap();

    let text = assert_loop(create_edge(&path, z, x, "is in", true).unwrap_err());

    assert!(
        text.contains("\"X\" is already inside \"Y\", which is inside \"Z\""),
        "{text}"
    );
}

#[test]
fn a_tab_child_under_a_parent_is_still_accepted() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let parent = node(&path, "Harasia");

    create_child_node(&path, parent, "Keep", "is in", true).unwrap();
}

#[test]
fn the_first_container_is_the_earliest_current_canon_one() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let child = node(&path, "Keep");
    let old = node(&path, "Old Realm");
    let rumored = node(&path, "Rumored Realm");
    let real = node(&path, "Real Realm");
    let e1 = create_edge(&path, child, old, "was in", true).unwrap().id;
    set_edge_time_state(&path, e1, TimeState::Past).unwrap();
    let e2 = create_edge(&path, child, rumored, "is in", true)
        .unwrap()
        .id;
    set_edge_certainty(&path, e2, Certainty::Rumor).unwrap();
    create_edge(&path, child, real, "is in", true).unwrap();

    assert_eq!(parent_of(&path, everything(), child), Some(real));
}

#[test]
fn a_node_whose_only_container_edges_are_past_or_rumored_is_a_top_level_hub() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let hub = node(&path, "Hub");
    let old = node(&path, "Old Realm");
    let kid = node(&path, "Kid");
    let e1 = create_edge(&path, hub, old, "was in", true).unwrap().id;
    set_edge_time_state(&path, e1, TimeState::Past).unwrap();
    create_edge(&path, kid, hub, "is in", true).unwrap();

    assert_eq!(parent_of(&path, everything(), hub), None);
    // The past Edge neither places the old realm: it is in no structural relationship.
    let unplaced = list_unplaced(&path, 0, everything()).unwrap();
    assert!(unplaced.nodes.iter().any(|n| n.id == old));
}

#[test]
fn undo_and_redo_of_containment_changes_succeed_and_keep_the_graph_acyclic() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = node(&path, "Alder");
    let b = node(&path, "Birch");
    let first = create_edge(&path, a, b, "is in", true).unwrap().id;
    // Flip it past, then add the reverse as current, then take both back.
    set_edge_time_state(&path, first, TimeState::Past).unwrap();
    let second = create_edge(&path, b, a, "is in", true).unwrap().id;

    undo(&path).unwrap();
    undo(&path).unwrap();
    let back = get_edge(&path, first).unwrap();
    assert_eq!(
        (back.time_state, back.containment),
        (TimeState::Current, true)
    );
    assert!(get_edge(&path, second).is_err());

    redo(&path).unwrap();
    redo(&path).unwrap();
    assert_eq!(get_edge(&path, first).unwrap().time_state, TimeState::Past);
    assert!(get_edge(&path, second).unwrap().containment);
    // Still acyclic: the past Edge cannot come back while the reverse is current.
    assert_loop(set_edge_time_state(&path, first, TimeState::Current).unwrap_err());
}
