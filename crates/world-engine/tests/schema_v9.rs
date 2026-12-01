//! Schema version 9 (Phase 3 ticket 04): the derived vector table, the upgrade into version 9, and a frozen
//! fixture matching a new World.
mod support;

use support::{add_node, frozen_world, has_table, meta, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{create_world, open_world, stale_embeddings, CURRENT_SCHEMA_VERSION};

#[test]
fn a_new_world_is_written_at_schema_nine_with_a_vector_table() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, 9);
    assert_eq!(CURRENT_SCHEMA_VERSION, 9);
    assert!(has_table(&path, "node_vectors"));
}

#[test]
fn a_version_eight_world_is_upgraded_and_every_node_needs_its_vectors() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 8);
    add_node(&path, "The Old Inn");
    add_node(&path, "Harasia");

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    assert!(has_table(&path, "node_vectors"));
    assert_eq!(
        stale_embeddings(&path, "any-model").unwrap().len(),
        4,
        "an upgraded World has no vectors yet, so both of each Node's are stale"
    );
}

#[test]
fn a_frozen_version_nine_world_has_the_same_tables_and_columns_as_a_new_world() {
    let dir = tempdir().unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 9);

    assert_eq!(
        support::columns(&frozen),
        support::columns(&new_path),
        "the frozen fixture drifted from what the engine creates"
    );
}

#[test]
fn a_version_nine_world_opens_unchanged() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 9);
    let id = add_node(&path, "The Old Inn");

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, 9);
    assert_eq!(
        world_engine::get_node(&path, id).unwrap().title,
        "The Old Inn"
    );
}
