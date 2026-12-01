//! Schema version 8 (ticket 26): the dismissed-proposal table, the upgrades into version 8, and a frozen fixture matching a new World.
mod support;

use support::{add_node, frozen_world, has_table, meta, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{create_world, list_checkpoints, open_world, CURRENT_SCHEMA_VERSION};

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
