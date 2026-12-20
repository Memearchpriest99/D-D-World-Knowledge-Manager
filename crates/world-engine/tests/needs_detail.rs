//! Needs detail (ADR 0030): the built-in `Needs detail` Label marks a Node as provisional. Its upgrade from a custom
//! Label of that name, its protection, the list of Nodes that carry it, undo of adding and removing it, and the
//! provisional mark on a World Rule in the pinned text.
mod support;

use support::{frozen_world, meta, open, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{
    create_label, create_node, create_world, delete_label, list_labels, list_needs_detail,
    open_world, pinned_context, rename_label, set_node_labels, undo, EngineError, Label,
    CURRENT_SCHEMA_VERSION, NEEDS_DETAIL_LABEL, WORLD_RULES_LABEL,
};

fn label_id(path: &std::path::Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no {name} Label"))
        .id
}

fn label_named(path: &std::path::Path, name: &str) -> Option<Label> {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
}

fn titles(nodes: &[world_engine::Node]) -> Vec<String> {
    nodes.iter().map(|n| n.title.clone()).collect()
}

#[test]
fn a_new_world_has_the_built_in_needs_detail_label() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    let label = label_named(&path, NEEDS_DETAIL_LABEL).expect("Needs detail Label");
    assert!(label.builtin, "Needs detail is a built-in Label");
}

#[test]
fn the_built_in_needs_detail_label_cannot_be_renamed_deleted_or_duplicated() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Eldermarch").unwrap();
    let id = label_id(&path, NEEDS_DETAIL_LABEL);

    assert!(matches!(
        rename_label(&path, id, "Open question"),
        Err(EngineError::BuiltInLabel(_))
    ));
    assert!(matches!(
        delete_label(&path, id),
        Err(EngineError::BuiltInLabel(_))
    ));
    assert!(matches!(
        create_label(&path, "needs DETAIL"),
        Err(EngineError::DuplicateLabel(_))
    ));
}

#[test]
fn a_version_thirteen_world_with_a_custom_needs_detail_label_adopts_it_and_keeps_its_nodes() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 13);
    open(&path)
        .execute_batch(
            "INSERT INTO labels (name, builtin) VALUES ('needs detail', 0);
             INSERT INTO nodes (title) VALUES ('The god of storms');
             INSERT INTO node_labels (node_id, label_id)
               SELECT nodes.id, labels.id FROM nodes, labels WHERE labels.name = 'needs detail';",
        )
        .unwrap();
    // Read the id before the first engine call: listing Labels opens the World and upgrades it.
    let custom_id: i64 = open(&path)
        .query_row(
            "SELECT id FROM labels WHERE name = 'needs detail'",
            [],
            |r| r.get(0),
        )
        .unwrap();

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    let label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.id == custom_id)
        .expect("the adopted Label keeps its id");
    assert_eq!(label.name, NEEDS_DETAIL_LABEL);
    assert!(label.builtin, "the custom Label is now the built-in one");
    assert_eq!(
        titles(&list_needs_detail(&path).unwrap()),
        vec!["The god of storms"],
        "its Nodes are kept"
    );
    assert_eq!(
        list_labels(&path)
            .unwrap()
            .iter()
            .filter(|l| l.name.eq_ignore_ascii_case(NEEDS_DETAIL_LABEL))
            .count(),
        1,
        "there is still one Needs detail Label"
    );
}

#[test]
fn a_version_thirteen_world_without_the_label_gets_the_built_in_one_on_upgrade() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 13);

    open_world(&path).unwrap();

    let label = label_named(&path, NEEDS_DETAIL_LABEL).expect("Needs detail after upgrade");
    assert!(label.builtin);
    assert!(
        label_named(&path, WORLD_RULES_LABEL).is_some(),
        "the World Rules Label is still there"
    );
}

#[test]
fn the_list_holds_exactly_the_nodes_that_carry_the_label() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("list.world");
    create_world(&path, "Eldermarch").unwrap();
    let needs = label_id(&path, NEEDS_DETAIL_LABEL);
    let unsorted = label_id(&path, "Unsorted");
    let first = create_node(&path, "The god of storms").unwrap().id;
    let second = create_node(&path, "The hidden relic").unwrap().id;
    create_node(&path, "Harasia").unwrap();
    set_node_labels(&path, first, &[needs]).unwrap();
    set_node_labels(&path, second, &[unsorted, needs]).unwrap();

    let listed = list_needs_detail(&path).unwrap();

    let ids: Vec<i64> = listed.iter().map(|n| n.id).collect();
    assert_eq!(ids, vec![first, second], "oldest first, no ordinary Node");
    assert!(listed
        .iter()
        .all(|n| n.labels.iter().any(|l| l.name == NEEDS_DETAIL_LABEL)));
}

#[test]
fn an_empty_world_has_an_empty_list() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("empty.world");
    create_world(&path, "Eldermarch").unwrap();

    assert!(list_needs_detail(&path).unwrap().is_empty());
}

#[test]
fn removing_the_label_closes_the_item_and_undo_restores_it() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("undo.world");
    create_world(&path, "Eldermarch").unwrap();
    let needs = label_id(&path, NEEDS_DETAIL_LABEL);
    let unsorted = label_id(&path, "Unsorted");
    let node = create_node(&path, "The god of storms").unwrap().id;
    set_node_labels(&path, node, &[unsorted, needs]).unwrap();
    assert_eq!(list_needs_detail(&path).unwrap().len(), 1);

    set_node_labels(&path, node, &[unsorted]).unwrap();
    assert!(
        list_needs_detail(&path).unwrap().is_empty(),
        "removing the Label drops the Node from the list"
    );

    undo(&path).unwrap();
    assert_eq!(
        titles(&list_needs_detail(&path).unwrap()),
        vec!["The god of storms"],
        "undo puts the Label back and the Node is listed again"
    );

    undo(&path).unwrap();
    assert!(
        list_needs_detail(&path).unwrap().is_empty(),
        "a second undo takes the Label off again"
    );
}

#[test]
fn a_needs_detail_world_rule_is_marked_provisional_in_the_pinned_text() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("rules.world");
    create_world(&path, "Eldermarch").unwrap();
    let rules = label_id(&path, WORLD_RULES_LABEL);
    let needs = label_id(&path, NEEDS_DETAIL_LABEL);
    let settled = create_node(&path, "No spellcasting").unwrap().id;
    let open_rule = create_node(&path, "Clerics bind relics").unwrap().id;
    set_node_labels(&path, settled, &[rules]).unwrap();
    set_node_labels(&path, open_rule, &[rules, needs]).unwrap();

    let pinned = pinned_context(&path, false, 10_000).unwrap();

    let lines: Vec<&str> = pinned.text.lines().collect();
    assert!(lines
        .iter()
        .any(|l| l.contains("No spellcasting") && !l.contains("(provisional)")));
    assert!(lines
        .iter()
        .any(|l| l.contains("Clerics bind relics") && l.contains("(provisional)")));
}
