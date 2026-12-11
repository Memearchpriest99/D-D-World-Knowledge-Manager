//! Renaming a custom Label (ADR 0003, ADR 0020): trimming, uniqueness, built-in protection, undo and redo.
use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    assign_label_to_tier, create_label, create_node, create_world, get_node, history_labels,
    list_labels, list_tiers, redo, rename_label, set_node_labels, undo, world_revision,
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

#[test]
fn renaming_a_custom_label_keeps_its_id_and_changes_the_name_on_every_node() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let a = create_node(&w.path, "Harasia").unwrap().id;
    let b = create_node(&w.path, "Sapphire").unwrap().id;
    set_node_labels(&w.path, a, &[ruin]).unwrap();
    set_node_labels(&w.path, b, &[ruin]).unwrap();

    let renamed = rename_label(&w.path, ruin, "Haunt").expect("a custom label can be renamed");

    assert_eq!(renamed.id, ruin);
    assert_eq!(renamed.name, "Haunt");
    assert!(!renamed.builtin);
    assert_eq!(get_node(&w.path, a).unwrap().labels[0].name, "Haunt");
    assert_eq!(get_node(&w.path, b).unwrap().labels[0].name, "Haunt");
}

#[test]
fn the_new_name_is_trimmed() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;

    let renamed = rename_label(&w.path, ruin, "  Haunt  ").unwrap();

    assert_eq!(renamed.name, "Haunt");
}

#[test]
fn a_case_only_change_to_the_labels_own_name_is_allowed() {
    let w = new_world();
    let town = create_label(&w.path, "Town").unwrap().id;

    let renamed = rename_label(&w.path, town, "TOWN").expect("a case-only rename is allowed");

    assert_eq!(renamed.name, "TOWN");
    assert_eq!(label_id(&w.path, "TOWN"), town);
}

#[test]
fn a_name_another_label_already_has_is_refused_ignoring_case_and_nothing_changes() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    create_label(&w.path, "Thieves Guild").unwrap();
    let before = label_names(&w.path);

    let err = rename_label(&w.path, ruin, "thieves guild").unwrap_err();

    assert!(
        matches!(err, EngineError::DuplicateLabel(ref n) if n == "thieves guild"),
        "got {err:?}"
    );
    assert_eq!(label_names(&w.path), before);
}

#[test]
fn a_blank_or_whitespace_only_name_is_refused_and_nothing_changes() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;

    for blank in ["", "   "] {
        let err = rename_label(&w.path, ruin, blank).unwrap_err();
        assert!(matches!(err, EngineError::InvalidLabelName), "got {err:?}");
    }
    assert_eq!(label_id(&w.path, "Ruin"), ruin);
}

#[test]
fn a_built_in_label_cannot_be_renamed() {
    let w = new_world();
    let city = label_id(&w.path, "City");

    let err = rename_label(&w.path, city, "Metropolis").unwrap_err();

    assert!(
        matches!(err, EngineError::BuiltInLabel(ref n) if n == "City"),
        "got {err:?}"
    );
    assert!(err.to_string().contains("City"), "message: {err}");
    assert!(err.to_string().contains("built-in"), "message: {err}");
    assert_eq!(label_id(&w.path, "City"), city);
}

#[test]
fn renaming_a_custom_label_to_a_built_in_name_in_other_case_is_a_duplicate() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let before = label_names(&w.path);

    let err = rename_label(&w.path, ruin, "city").unwrap_err();

    assert!(
        matches!(err, EngineError::DuplicateLabel(ref n) if n == "city"),
        "got {err:?}"
    );
    assert_eq!(label_names(&w.path), before);
    assert_eq!(label_id(&w.path, "Ruin"), ruin);
}

#[test]
fn renaming_an_unknown_label_says_it_was_not_found() {
    let w = new_world();

    let err = rename_label(&w.path, 987_654, "Anything").unwrap_err();

    assert!(
        matches!(err, EngineError::LabelNotFound(987_654)),
        "got {err:?}"
    );
}

#[test]
fn a_rename_keeps_tier_assignment_and_node_assignments() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let city_tier = list_tiers(&w.path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == "City")
        .unwrap()
        .id;
    assign_label_to_tier(&w.path, ruin, city_tier).unwrap();
    let node = create_node(&w.path, "Harasia").unwrap().id;
    set_node_labels(&w.path, node, &[ruin]).unwrap();

    rename_label(&w.path, ruin, "Haunt").unwrap();

    let tier = list_tiers(&w.path)
        .unwrap()
        .into_iter()
        .find(|t| t.id == city_tier)
        .unwrap();
    assert!(tier
        .labels
        .iter()
        .any(|l| l.id == ruin && l.name == "Haunt"));
    let on_node: Vec<i64> = get_node(&w.path, node)
        .unwrap()
        .labels
        .iter()
        .map(|l| l.id)
        .collect();
    assert_eq!(on_node, vec![ruin]);
}

#[test]
fn a_rename_bumps_the_revision_and_undo_and_redo_restore_and_reapply_the_name() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let before = world_revision(&w.path).unwrap();

    rename_label(&w.path, ruin, "Haunt").unwrap();
    assert_eq!(world_revision(&w.path).unwrap(), before + 1);
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label.as_deref(),
        Some("Rename Label Ruin to Haunt")
    );

    undo(&w.path).unwrap();
    assert_eq!(label_id(&w.path, "Ruin"), ruin);

    redo(&w.path).unwrap();
    assert_eq!(label_id(&w.path, "Haunt"), ruin);
    assert!(!label_names(&w.path).contains(&"Ruin".to_string()));
}

#[test]
fn renaming_a_label_to_its_exact_current_name_writes_nothing() {
    let w = new_world();
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let revision = world_revision(&w.path).unwrap();
    let undo_label = history_labels(&w.path).unwrap().undo_label;

    let same = rename_label(&w.path, ruin, "Ruin").expect("a rename to the same name is accepted");
    let trimmed = rename_label(&w.path, ruin, "  Ruin  ")
        .expect("whitespace around the same name is ignored");

    assert_eq!((same.id, same.name.as_str()), (ruin, "Ruin"));
    assert_eq!(trimmed.name, "Ruin");
    assert_eq!(
        world_revision(&w.path).unwrap(),
        revision,
        "no write, so no new revision"
    );
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label,
        undo_label,
        "no new undo step"
    );
}

#[test]
fn a_same_name_rename_of_a_built_in_or_unknown_label_is_still_refused() {
    let w = new_world();
    let city = label_id(&w.path, "City");

    assert!(matches!(
        rename_label(&w.path, city, "City").unwrap_err(),
        EngineError::BuiltInLabel(_)
    ));
    assert!(matches!(
        rename_label(&w.path, 9999, "Anything").unwrap_err(),
        EngineError::LabelNotFound(9999)
    ));
}

#[test]
fn a_duplicate_name_says_label_already_exists_whether_it_is_built_in_or_custom() {
    let w = new_world();
    create_label(&w.path, "Ruin").unwrap();
    let other = create_label(&w.path, "Haunt").unwrap().id;

    let messages = [
        create_label(&w.path, "City").unwrap_err(),
        create_label(&w.path, "unsorted").unwrap_err(),
        create_label(&w.path, " RUIN ").unwrap_err(),
        rename_label(&w.path, other, "session log").unwrap_err(),
        rename_label(&w.path, other, "ruin").unwrap_err(),
    ]
    .map(|e| e.to_string());

    for message in messages {
        assert_eq!(message, "Label already exists.");
    }
}
