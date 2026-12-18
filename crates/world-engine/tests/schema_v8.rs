//! Schema version 8 (ticket 26): the dismissed-proposal table, the upgrades into version 8, and a frozen fixture matching a new World.
mod support;

use support::{
    add_edge, add_label, add_node, frozen_world, has_table, label_id, label_node, meta,
    use_temp_checkpoints,
};
use tempfile::tempdir;
use world_engine::{
    create_world, get_edge, get_node, list_checkpoints, list_labels, open_world,
    CURRENT_SCHEMA_VERSION,
};

#[test]
fn a_new_world_is_written_at_the_current_schema_with_a_dismissal_table() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(has_table(&path, "dismissed_proposals"));
}

#[test]
fn a_version_six_world_is_upgraded_through_version_seven_to_the_current_schema() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 6);

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    for table in ["tiers", "tier_labels", "hop_buttons", "dismissed_proposals"] {
        assert!(
            has_table(&path, table),
            "the {table} table exists after the upgrade"
        );
    }
}

#[test]
fn a_version_seven_world_is_checkpointed_before_it_becomes_the_current_schema() {
    let folder = use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 7);

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    let list = list_checkpoints(&path).unwrap();
    assert_eq!(list.len(), 1, "one Checkpoint is taken before the upgrade");
    let copy = folder
        .join(meta(&path, "world_id"))
        .join(format!("{}.world", list[0].id));
    assert_eq!(
        meta(&copy, "schema_version"),
        "7",
        "the Checkpoint holds the file as it was before the upgrade"
    );
}

#[test]
fn a_version_seven_world_keeps_its_nodes_edges_and_labels_through_the_upgrade() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 7);
    let aldric = add_node(&path, "King Aldric");
    let harasia = add_node(&path, "Harasia");
    let city = label_id(&path, "City");
    let faction = add_label(&path, "Guild");
    label_node(&path, aldric, faction);
    label_node(&path, harasia, city);
    let edge = add_edge(&path, aldric, harasia, "rules", false);

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    let king = get_node(&path, aldric).unwrap();
    assert_eq!(king.title, "King Aldric");
    let king_labels: Vec<&str> = king.labels.iter().map(|l| l.name.as_str()).collect();
    assert!(
        king_labels.contains(&"Guild"),
        "the Node keeps its custom Label, got {king_labels:?}"
    );
    let land = get_node(&path, harasia).unwrap();
    assert_eq!(land.title, "Harasia");
    let land_labels: Vec<&str> = land.labels.iter().map(|l| l.name.as_str()).collect();
    assert!(
        land_labels.contains(&"City"),
        "the Node keeps its built-in Label, got {land_labels:?}"
    );
    let kept = get_edge(&path, edge).unwrap();
    assert_eq!((kept.source, kept.target), (aldric, harasia));
    assert_eq!(kept.predicate, "rules");
    assert!(!kept.containment);
    let names: Vec<String> = list_labels(&path)
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert!(names.contains(&"Guild".to_string()), "labels: {names:?}");
    assert!(names.contains(&"City".to_string()), "labels: {names:?}");
}

#[test]
fn a_version_eight_world_opens_at_the_current_schema_with_its_nodes_intact() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 8);
    let id = add_node(&path, "The Old Inn");

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(has_table(&path, "dismissed_proposals"));
    assert_eq!(
        world_engine::get_node(&path, id).unwrap().title,
        "The Old Inn"
    );
}

#[test]
fn a_frozen_version_eight_world_upgrades_to_the_same_tables_and_columns_as_a_new_world() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 8);
    open_world(&frozen).unwrap();

    assert_eq!(
        support::columns(&frozen),
        support::columns(&new_path),
        "the upgraded fixture differs from what the engine creates"
    );
}
