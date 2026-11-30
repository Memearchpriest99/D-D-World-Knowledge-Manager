//! Node deletion: the count of touching Edges, the cascade to Edges and label assignments, and refusals for missing Nodes.
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_edge, create_label, create_node, create_world, delete_node, edges_of_node, get_edge,
    get_node, list_nodes, list_nodes_with_label, node_deletion_impact, open_world, set_node_labels,
    EngineError,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

#[test]
fn deleting_a_node_reports_every_edge_that_touches_it_in_either_direction() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let spy = create_node(&path, "Mira the Spy").unwrap().id;
    let town = create_node(&path, "Brackwater").unwrap().id;
    create_edge(&path, king, hand, "secretly funds", false).unwrap();
    create_edge(&path, spy, king, "reports to", false).unwrap();
    create_edge(&path, town, spy, "is home of", false).unwrap();

    assert_eq!(node_deletion_impact(&path, king).unwrap(), 2);
    assert_eq!(node_deletion_impact(&path, hand).unwrap(), 1);
    assert_eq!(node_deletion_impact(&path, town).unwrap(), 1);
}

#[test]
fn a_node_with_no_edges_would_remove_zero_edges() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let lonely = create_node(&path, "The Old Inn").unwrap().id;

    assert_eq!(node_deletion_impact(&path, lonely).unwrap(), 0);
}

#[test]
fn the_impact_of_deleting_a_missing_node_says_so() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = node_deletion_impact(&path, 42).unwrap_err();

    assert!(matches!(err, EngineError::NodeNotFound(42)), "got {err:?}");
}

#[test]
fn deleting_a_node_removes_it_and_every_edge_touching_it_and_reports_how_many() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let spy = create_node(&path, "Mira the Spy").unwrap().id;
    let kept = create_edge(&path, spy, hand, "is a member of", false).unwrap();
    let out = create_edge(&path, king, hand, "secretly funds", false).unwrap();
    let inc = create_edge(&path, spy, king, "reports to", false).unwrap();

    let removed = delete_node(&path, king).expect("delete should succeed");

    assert_eq!(removed, 2);
    assert!(
        matches!(get_node(&path, king).unwrap_err(), EngineError::NodeNotFound(id) if id == king)
    );
    assert!(get_edge(&path, out.id).is_err());
    assert!(get_edge(&path, inc.id).is_err());
    assert_eq!(get_edge(&path, kept.id).unwrap(), kept);
    assert_eq!(edges_of_node(&path, hand).unwrap().len(), 1);
    assert_eq!(edges_of_node(&path, spy).unwrap().len(), 1);
}

#[test]
fn other_nodes_are_unaffected_by_a_deletion_and_the_deletion_persists_after_reopening() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let before = get_node(&path, hand).unwrap();
    create_edge(&path, king, hand, "secretly funds", false).unwrap();

    delete_node(&path, king).unwrap();
    open_world(&path).unwrap();

    assert_eq!(get_node(&path, hand).unwrap(), before);
    let titles: Vec<String> = list_nodes(&path)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();
    assert_eq!(titles, vec!["The Red Hand".to_string()]);
    assert!(edges_of_node(&path, hand).unwrap().is_empty());
}

#[test]
fn deleting_a_node_removes_its_label_assignments_but_keeps_the_labels() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let person = create_label(&path, "Royal Person").unwrap().id;
    set_node_labels(&path, king, &[person]).unwrap();

    delete_node(&path, king).unwrap();

    assert!(list_nodes_with_label(&path, person).unwrap().is_empty());
    assert!(world_engine::list_labels(&path)
        .unwrap()
        .iter()
        .any(|l| l.id == person));
}

#[test]
fn deleting_one_of_two_nodes_with_the_same_title_keeps_the_other() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let inn_a = create_node(&path, "The Old Inn").unwrap().id;
    let inn_b = create_node(&path, "The Old Inn").unwrap().id;

    delete_node(&path, inn_a).unwrap();

    let remaining = list_nodes(&path).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, inn_b);
}

#[test]
fn deleting_a_missing_node_says_so_and_changes_nothing() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;

    let err = delete_node(&path, 9999).unwrap_err();

    assert!(
        matches!(err, EngineError::NodeNotFound(9999)),
        "got {err:?}"
    );
    assert_eq!(list_nodes(&path).unwrap().len(), 1);
    assert_eq!(get_node(&path, king).unwrap().title, "King Aldric");
}
