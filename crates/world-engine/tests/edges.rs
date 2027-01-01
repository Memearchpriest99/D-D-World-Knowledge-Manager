//! Edges: create, rename, delete and list per Node, with direction, containment flag and validation, and the v3 upgrade.
mod support;

use std::path::{Path, PathBuf};
use world_engine::CURRENT_SCHEMA_VERSION;

use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, delete_edge, edges_of_node, get_edge, get_node,
    open_world, rename_edge, Certainty, EdgeDirection, EngineError, TimeState,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn two_nodes(path: &Path) -> (i64, i64) {
    let king = create_node(path, "King Aldric").unwrap().id;
    let hand = create_node(path, "The Red Hand").unwrap().id;
    (king, hand)
}

#[test]
fn a_new_edge_defaults_to_current_and_canon_and_is_not_containment() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, hand) = two_nodes(&path);

    let edge =
        create_edge(&path, king, hand, "secretly funds", false).expect("create should succeed");

    assert_eq!(edge.source, king);
    assert_eq!(edge.target, hand);
    assert_eq!(edge.predicate, "secretly funds");
    assert_eq!(edge.time_state, TimeState::Current);
    assert_eq!(edge.certainty, Certainty::Canon);
    assert!(!edge.containment);
}

#[test]
fn an_edge_persists_after_reopening_the_world() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, hand) = two_nodes(&path);
    let created = create_edge(&path, king, hand, "secretly funds", true).unwrap();

    open_world(&path).unwrap();
    let reopened = get_edge(&path, created.id).expect("the Edge should still be there");

    assert_eq!(reopened, created);
}

#[test]
fn an_edge_predicate_can_be_renamed_and_the_rename_persists() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, hand) = two_nodes(&path);
    let id = create_edge(&path, king, hand, "is mentioned", false)
        .unwrap()
        .id;

    let renamed = rename_edge(&path, id, "  openly opposes  ").expect("rename should succeed");
    open_world(&path).unwrap();

    assert_eq!(renamed.predicate, "openly opposes");
    assert_eq!(get_edge(&path, id).unwrap().predicate, "openly opposes");
}

#[test]
fn an_edge_can_be_deleted_on_its_own_and_its_nodes_remain() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, hand) = two_nodes(&path);
    let id = create_edge(&path, king, hand, "funds", false).unwrap().id;

    delete_edge(&path, id).expect("delete should succeed");

    assert!(edges_of_node(&path, king).unwrap().is_empty());
    assert!(edges_of_node(&path, hand).unwrap().is_empty());
    assert!(get_edge(&path, id).is_err());
    assert_eq!(get_node(&path, king).unwrap().title, "King Aldric");
    assert_eq!(get_node(&path, hand).unwrap().title, "The Red Hand");
}

#[test]
fn the_containment_flag_can_be_set_and_is_read_back_after_reopening() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, hand) = two_nodes(&path);
    let id = create_edge(&path, hand, king, "located in", true)
        .unwrap()
        .id;

    open_world(&path).unwrap();

    assert!(get_edge(&path, id).unwrap().containment);
}

#[test]
fn a_self_loop_is_rejected_and_nothing_is_saved() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, _) = two_nodes(&path);

    let err = create_edge(&path, king, king, "is his own brother", false).unwrap_err();

    assert!(matches!(err, EngineError::SelfLoop), "got {err:?}");
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn an_edge_to_a_node_that_does_not_exist_is_rejected() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, _) = two_nodes(&path);

    let err = create_edge(&path, king, 9999, "funds", false).unwrap_err();

    assert!(
        matches!(err, EngineError::NodeNotFound(9999)),
        "got {err:?}"
    );
    assert!(edges_of_node(&path, king).unwrap().is_empty());
}

#[test]
fn a_blank_predicate_is_rejected_on_create_and_rename() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (king, hand) = two_nodes(&path);

    let err = create_edge(&path, king, hand, "   ", false).unwrap_err();
    assert!(matches!(err, EngineError::InvalidPredicate), "got {err:?}");

    let id = create_edge(&path, king, hand, "funds", false).unwrap().id;
    let err = rename_edge(&path, id, "").unwrap_err();
    assert!(matches!(err, EngineError::InvalidPredicate), "got {err:?}");
    assert_eq!(get_edge(&path, id).unwrap().predicate, "funds");
}

#[test]
fn renaming_or_deleting_a_missing_edge_says_so() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    assert!(matches!(
        rename_edge(&path, 42, "x").unwrap_err(),
        EngineError::EdgeNotFound(42)
    ));
    assert!(matches!(
        delete_edge(&path, 42).unwrap_err(),
        EngineError::EdgeNotFound(42)
    ));
}

#[test]
fn a_node_lists_its_outgoing_and_incoming_edges_with_direction_and_the_other_end() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let spy = create_node(&path, "Mira the Spy").unwrap().id;
    let funds = create_edge(&path, king, hand, "secretly funds", false)
        .unwrap()
        .id;
    let employs = create_edge(&path, spy, king, "reports to", false)
        .unwrap()
        .id;

    let on_king = edges_of_node(&path, king).unwrap();
    assert_eq!(on_king.len(), 2);
    let out = on_king.iter().find(|e| e.edge.id == funds).unwrap();
    assert_eq!(out.direction, EdgeDirection::Outgoing);
    assert_eq!(out.other_id, hand);
    assert_eq!(out.other_title, "The Red Hand");
    let inc = on_king.iter().find(|e| e.edge.id == employs).unwrap();
    assert_eq!(inc.direction, EdgeDirection::Incoming);
    assert_eq!(inc.other_id, spy);
    assert_eq!(inc.other_title, "Mira the Spy");

    let on_hand = edges_of_node(&path, hand).unwrap();
    assert_eq!(on_hand.len(), 1);
    assert_eq!(on_hand[0].direction, EdgeDirection::Incoming);
    assert_eq!(on_hand[0].other_id, king);
}

#[test]
fn a_world_from_schema_version_three_gets_edges_after_it_is_opened() {
    support::use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = support::frozen_world(dir.path(), "Ticket Three", 3);
    let king = support::add_node(&path, "King Aldric");
    let hand = support::add_node(&path, "The Red Hand");

    let edge = create_edge(&path, king, hand, "secretly funds", false)
        .expect("a version 3 World should migrate and accept Edges");

    assert_eq!(
        open_world(&path).unwrap().schema_version,
        CURRENT_SCHEMA_VERSION
    );
    assert_eq!(get_edge(&path, edge.id).unwrap(), edge);
}

#[test]
fn a_node_edge_serialises_with_the_edge_fields_at_the_top_level_then_direction_and_the_other_end() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let edge = create_edge(&path, king, hand, "commands", false).unwrap();

    let listed = edges_of_node(&path, hand).unwrap();
    let json = serde_json::to_value(&listed[0]).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "id": edge.id,
            "source": king,
            "target": hand,
            "predicate": "commands",
            "time_state": "current",
            "certainty": "canon",
            "containment": false,
            "secret": false,
            "level": "public",
            "direction": "incoming",
            "other_id": king,
            "other_title": "King Aldric"
        })
    );
}
