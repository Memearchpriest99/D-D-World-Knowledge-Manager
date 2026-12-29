//! The built-in default Label `Unsorted` (ticket 03, ADR 0003): every Node has at least one Label.
mod support;

use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_child_node, create_historical_event, create_node, create_world, get_node, list_labels,
    list_nodes, list_nodes_with_label, list_tiers, set_node_labels, set_node_text, EngineError,
    Node, TextField, HISTORICAL_EVENT_LABEL,
};

const DEFAULT_LABEL: &str = "Unsorted";

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn label_id(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no label named {name}"))
        .id
}

fn names_of(node: &Node) -> Vec<String> {
    node.labels.iter().map(|l| l.name.clone()).collect()
}

#[test]
fn a_plain_created_node_gets_only_the_default_label_and_is_still_a_stub() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let created = create_node(&path, "Brackwater").unwrap();
    let reloaded = get_node(&path, created.id).unwrap();

    assert_eq!(names_of(&created), vec![DEFAULT_LABEL]);
    assert_eq!(names_of(&reloaded), vec![DEFAULT_LABEL]);
    assert!(created.stub, "a title-only Node is still a Stub");
}

#[test]
fn a_child_node_gets_the_default_label_when_none_is_given() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let parent = create_node(&path, "Eldermarch").unwrap().id;

    let child = create_child_node(&path, parent, "Brackwater", "located in", true).unwrap();

    assert_eq!(names_of(&child.node), vec![DEFAULT_LABEL]);
    assert_eq!(
        names_of(&get_node(&path, child.node.id).unwrap()),
        vec![DEFAULT_LABEL]
    );
}

#[test]
fn a_node_made_from_an_accepted_session_proposal_keeps_a_non_empty_label_set() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let session = create_node(&path, "Session 1").unwrap().id;
    let session_log = label_id(&path, "Session Log");
    set_node_labels(&path, session, &[session_log]).unwrap();

    let made = create_historical_event(&path, session, None, false).unwrap();

    let event = get_node(&path, made.node.id).unwrap();
    assert!(!event.labels.is_empty(), "a Node must never have no Label");
    assert!(
        names_of(&event).contains(&HISTORICAL_EVENT_LABEL.to_string()),
        "got {:?}",
        names_of(&event)
    );
}

#[test]
fn a_stub_created_for_an_at_mention_gets_the_default_label_and_stays_a_stub() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let mill = create_node(&path, "The Old Mill").unwrap().id;
    set_node_text(
        &path,
        king,
        TextField::Hook,
        &format!("Owns @[The Old Mill](node:{mill})"),
        None,
    )
    .unwrap();

    let stub = get_node(&path, mill).unwrap();

    assert_eq!(names_of(&stub), vec![DEFAULT_LABEL]);
    assert!(stub.stub, "a mention-created Node is still a Stub");
}

#[test]
fn the_default_label_is_built_in_and_in_no_tier() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let default = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == DEFAULT_LABEL)
        .expect("the default Label exists in a new World");

    assert!(default.builtin, "the default Label is built in");
    for tier in list_tiers(&path).unwrap() {
        assert!(
            tier.labels.iter().all(|l| l.name != DEFAULT_LABEL),
            "the default Label is in no Tier, but {} holds it",
            tier.name
        );
    }
}

#[test]
fn setting_no_labels_on_a_node_is_refused_and_its_labels_are_unchanged() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Brackwater").unwrap().id;
    let person = label_id(&path, "Person");
    set_node_labels(&path, id, &[person]).unwrap();

    let refused = set_node_labels(&path, id, &[]).unwrap_err();

    assert!(
        matches!(refused, EngineError::NodeNeedsLabel),
        "got {refused:?}"
    );
    assert_eq!(names_of(&get_node(&path, id).unwrap()), vec!["Person"]);
}

#[test]
fn replacing_one_label_with_others_in_one_call_still_works() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Brackwater").unwrap().id;
    let city = label_id(&path, "City");

    let swapped = set_node_labels(&path, id, &[city]).unwrap();

    assert_eq!(names_of(&swapped), vec!["City"]);
}

#[test]
fn filtering_by_the_default_label_finds_the_nodes_nobody_has_sorted_yet() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let bare = create_node(&path, "Nobody Sorted Me").unwrap().id;
    let sorted = create_node(&path, "Mara Vell").unwrap().id;
    let person = label_id(&path, "Person");
    set_node_labels(&path, sorted, &[person]).unwrap();
    let default = label_id(&path, DEFAULT_LABEL);

    let unsorted: Vec<i64> = list_nodes_with_label(&path, default)
        .unwrap()
        .iter()
        .map(|n| n.id)
        .collect();
    let everything: Vec<i64> = list_nodes(&path).unwrap().iter().map(|n| n.id).collect();

    assert_eq!(unsorted, vec![bare]);
    assert_eq!(everything.len(), 2);
}
