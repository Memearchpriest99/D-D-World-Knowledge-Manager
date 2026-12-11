//! Deleting a custom Label (ADR 0003, ADR 0020): built-in and in-use refusals, Tier membership, undo and redo.
use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    assign_label_to_tier, create_label, create_node, create_world, delete_label, get_node,
    history_labels, list_labels, list_tiers, redo, set_node_labels, undo, world_revision,
    EngineError,
};

struct World {
    _dir: TempDir,
    path: PathBuf,
}

fn new_world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    World { _dir: dir, path }
}

fn label_id(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no label named {name}"))
        .id
}

fn label_names(path: &Path) -> Vec<String> {
    list_labels(path)
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect()
}

fn tier_label_names(path: &Path, tier_name: &str) -> Vec<String> {
    list_tiers(path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == tier_name)
        .unwrap_or_else(|| panic!("no Tier called {tier_name}"))
        .labels
        .into_iter()
        .map(|l| l.name)
        .collect()
}

#[test]
fn an_unused_custom_label_is_deleted_and_leaves_the_list_and_its_tier() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let city = list_tiers(&w.path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == "City")
        .unwrap()
        .id;
    assign_label_to_tier(&w.path, ruin, city).unwrap();
    assert!(tier_label_names(&w.path, "City").contains(&"Ruin".to_string()));

    delete_label(&w.path, ruin).expect("an unused custom label can be deleted");

    assert!(!label_names(&w.path).contains(&"Ruin".to_string()));
    assert!(!tier_label_names(&w.path, "City").contains(&"Ruin".to_string()));
}

#[test]
fn a_label_on_nodes_is_refused_with_its_name_count_and_every_node_id_and_nothing_changes() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let a = create_node(&w.path, "Harasia").unwrap().id;
    let b = create_node(&w.path, "Sapphire").unwrap().id;
    let c = create_node(&w.path, "Brackwater").unwrap().id;
    set_node_labels(&w.path, a, &[ruin]).unwrap();
    set_node_labels(&w.path, c, &[ruin]).unwrap();
    set_node_labels(&w.path, b, &[ruin]).unwrap();
    let before = world_revision(&w.path).unwrap();

    let err = delete_label(&w.path, ruin).unwrap_err();

    match err {
        EngineError::LabelInUse {
            name,
            count,
            node_ids,
        } => {
            assert_eq!(name, "Ruin");
            assert_eq!(count, 3);
            let mut expected = vec![a, b, c];
            expected.sort();
            assert_eq!(node_ids, expected);
        }
        other => panic!("expected LabelInUse, got {other:?}"),
    }
    assert_eq!(world_revision(&w.path).unwrap(), before);
    assert!(label_names(&w.path).contains(&"Ruin".to_string()));
    assert_eq!(get_node(&w.path, a).unwrap().labels[0].name, "Ruin");
    assert_eq!(get_node(&w.path, b).unwrap().labels[0].name, "Ruin");
    assert_eq!(get_node(&w.path, c).unwrap().labels[0].name, "Ruin");
}

#[test]
fn once_every_blocking_node_is_relabelled_the_delete_succeeds_and_the_label_is_gone() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let person = label_id(&w.path, "Person");
    let a = create_node(&w.path, "Harasia").unwrap().id;
    let b = create_node(&w.path, "Sapphire").unwrap().id;
    set_node_labels(&w.path, a, &[ruin]).unwrap();
    set_node_labels(&w.path, b, &[ruin]).unwrap();
    assert!(matches!(
        delete_label(&w.path, ruin).unwrap_err(),
        EngineError::LabelInUse { count: 2, .. }
    ));

    set_node_labels(&w.path, a, &[person]).unwrap();
    set_node_labels(&w.path, b, &[person]).unwrap();
    delete_label(&w.path, ruin).expect("no Node uses the Label any more, so it can be deleted");

    assert!(!label_names(&w.path).contains(&"Ruin".to_string()));
    assert_eq!(get_node(&w.path, a).unwrap().labels[0].name, "Person");
    assert_eq!(get_node(&w.path, b).unwrap().labels[0].name, "Person");
}

#[test]
fn the_in_use_refusal_lists_every_node_even_when_there_are_many() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let mut expected = Vec::new();
    for i in 0..40 {
        let id = create_node(&w.path, &format!("Place {i}")).unwrap().id;
        set_node_labels(&w.path, id, &[ruin]).unwrap();
        expected.push(id);
    }

    match delete_label(&w.path, ruin).unwrap_err() {
        EngineError::LabelInUse {
            count, node_ids, ..
        } => {
            assert_eq!(count, 40);
            expected.sort();
            assert_eq!(node_ids, expected);
        }
        other => panic!("expected LabelInUse, got {other:?}"),
    }
}

#[test]
fn a_built_in_label_is_refused_with_a_dedicated_error_and_nothing_changes() {
    let w = new_world();
    let world_label = label_id(&w.path, "World");
    let before = world_revision(&w.path).unwrap();

    let err = delete_label(&w.path, world_label).unwrap_err();

    assert!(
        matches!(err, EngineError::BuiltInLabel(ref n) if n == "World"),
        "got {err:?}"
    );
    assert_eq!(world_revision(&w.path).unwrap(), before);
    assert!(label_names(&w.path).contains(&"World".to_string()));
}

#[test]
fn a_built_in_label_on_a_node_is_still_refused_as_built_in_not_in_use() {
    let w = new_world();
    let session_log = label_id(&w.path, "Session Log");
    let node = create_node(&w.path, "Session 1").unwrap().id;
    set_node_labels(&w.path, node, &[session_log]).unwrap();

    let err = delete_label(&w.path, session_log).unwrap_err();

    assert!(
        matches!(err, EngineError::BuiltInLabel(ref n) if n == "Session Log"),
        "got {err:?}"
    );
}

#[test]
fn deleting_an_unknown_label_says_it_was_not_found() {
    let w = new_world();

    let err = delete_label(&w.path, 9_999).unwrap_err();

    assert!(
        matches!(err, EngineError::LabelNotFound(9_999)),
        "got {err:?}"
    );
}

#[test]
fn deleting_a_label_bumps_the_revision_and_names_the_step_for_undo() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let before = world_revision(&w.path).unwrap();

    delete_label(&w.path, ruin).unwrap();

    assert_eq!(world_revision(&w.path).unwrap(), before + 1);
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label.as_deref(),
        Some("Delete Label Ruin")
    );
}

#[test]
fn undo_restores_the_label_and_its_tier_membership_and_redo_deletes_again() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let city = list_tiers(&w.path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == "City")
        .unwrap()
        .id;
    assign_label_to_tier(&w.path, ruin, city).unwrap();

    delete_label(&w.path, ruin).unwrap();
    assert!(!label_names(&w.path).contains(&"Ruin".to_string()));

    undo(&w.path).unwrap();
    assert_eq!(label_id(&w.path, "Ruin"), ruin);
    assert!(tier_label_names(&w.path, "City").contains(&"Ruin".to_string()));

    redo(&w.path).unwrap();
    assert!(!label_names(&w.path).contains(&"Ruin".to_string()));
    assert!(!tier_label_names(&w.path, "City").contains(&"Ruin".to_string()));
}
