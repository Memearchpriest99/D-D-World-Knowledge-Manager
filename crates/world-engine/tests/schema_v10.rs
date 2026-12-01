//! Schema version 10 (Phase 3 ticket 10, ADR 0023): the assistant conversation table, the upgrade into
//! version 10, and a frozen fixture matching a new World.
mod support;

use support::{add_node, frozen_world, has_table, meta, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{create_world, list_conversations, open_world, CURRENT_SCHEMA_VERSION};

#[test]
fn a_new_world_is_written_at_schema_ten_with_a_conversation_table() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, 10);
    assert_eq!(CURRENT_SCHEMA_VERSION, 10);
    assert!(has_table(&path, "conversations"));
}

#[test]
fn a_version_nine_world_is_upgraded_with_no_conversations() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 9);
    add_node(&path, "The Old Inn");

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    assert!(list_conversations(&path).unwrap().is_empty());
}

#[test]
fn a_frozen_version_ten_world_has_the_same_tables_and_columns_as_a_new_world() {
    let dir = tempdir().unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 10);

    assert_eq!(
        support::columns(&frozen),
        support::columns(&new_path),
        "the frozen fixture drifted from what the engine creates"
    );
}

#[test]
fn a_version_ten_world_opens_unchanged() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 10);
    let id = add_node(&path, "The Old Inn");

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, 10);
    assert_eq!(
        world_engine::get_node(&path, id).unwrap().title,
        "The Old Inn"
    );
}
