//! Tab child creation (ADR 0018): the new child is the source, the selected Node the container, and refusals leave nothing behind.
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_child_node, create_world, edges_of_node, get_node, list_nodes, open_world, Certainty,
    EdgeDirection, EngineError, TimeState,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

#[test]
fn tab_child_creates_a_child_node_and_an_edge_from_the_child_to_the_parent() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let parent = world_engine::create_node(&path, "The Old Inn").unwrap().id;

    let created = create_child_node(&path, parent, "Brother Ansel", "is run by", true)
        .expect("child creation should succeed");

    assert_eq!(created.node.title, "Brother Ansel");
    assert!(
        created.node.stub,
        "a new child is a Stub until it has content"
    );
    assert_eq!(created.edge.source, created.node.id);
    assert_eq!(created.edge.target, parent);
    assert_eq!(created.edge.predicate, "is run by");
    assert_eq!(created.edge.time_state, TimeState::Current);
    assert_eq!(created.edge.certainty, Certainty::Canon);

    let parent_edges = edges_of_node(&path, parent).unwrap();
    assert_eq!(parent_edges.len(), 1);
    assert_eq!(parent_edges[0].direction, EdgeDirection::Incoming);
    assert_eq!(parent_edges[0].other_id, created.node.id);
}

#[test]
fn the_child_edge_is_containment_when_asked_and_plain_when_switched_off() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let parent = world_engine::create_node(&path, "Eldermarch").unwrap().id;

    let contained = create_child_node(&path, parent, "Thornwick", "located in", true).unwrap();
    let linked = create_child_node(&path, parent, "Rival Guild", "rivals", false).unwrap();

    assert!(contained.edge.containment);
    assert!(!linked.edge.containment);
}

#[test]
fn the_predicate_is_trimmed_and_the_child_survives_reopening() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let parent = world_engine::create_node(&path, "The Red Hand").unwrap().id;
    let created =
        create_child_node(&path, parent, "  Tomas Vell  ", "  secretly leads  ", false).unwrap();

    open_world(&path).unwrap();

    assert_eq!(created.node.title, "Tomas Vell");
    assert_eq!(created.edge.predicate, "secretly leads");
    assert_eq!(
        get_node(&path, created.node.id).unwrap().title,
        "Tomas Vell"
    );
    let edges = edges_of_node(&path, parent).unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].edge, created.edge);
}

#[test]
fn a_blank_predicate_is_refused_and_neither_the_node_nor_the_edge_is_saved() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let parent = world_engine::create_node(&path, "Eldermarch").unwrap().id;
    let before = list_nodes(&path).unwrap().len();

    let err = create_child_node(&path, parent, "Ghost Town", "   ", true).unwrap_err();

    assert!(matches!(err, EngineError::InvalidPredicate), "got {err:?}");
    assert_eq!(list_nodes(&path).unwrap().len(), before);
    assert!(edges_of_node(&path, parent).unwrap().is_empty());
}

#[test]
fn a_blank_title_is_refused_and_nothing_is_saved() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let parent = world_engine::create_node(&path, "Eldermarch").unwrap().id;

    let err = create_child_node(&path, parent, "   ", "located in", true).unwrap_err();

    assert!(matches!(err, EngineError::InvalidTitle), "got {err:?}");
    assert_eq!(list_nodes(&path).unwrap().len(), 1);
    assert!(edges_of_node(&path, parent).unwrap().is_empty());
}

#[test]
fn a_missing_parent_is_refused_and_no_child_is_left_behind() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = create_child_node(&path, 9999, "Orphan", "located in", true).unwrap_err();

    assert!(
        matches!(err, EngineError::NodeNotFound(9999)),
        "got {err:?}"
    );
    assert!(list_nodes(&path).unwrap().is_empty());
}
