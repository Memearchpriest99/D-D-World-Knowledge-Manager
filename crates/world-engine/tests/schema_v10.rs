//! Schema version 10 (Phase 3 ticket 04): the derived vector table, the upgrade into version 10, and a frozen
//! fixture matching a new World.
mod support;

use support::{add_node, frozen_world, has_table, meta, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{create_world, open_world, stale_embeddings, CURRENT_SCHEMA_VERSION};

#[test]
fn a_new_world_is_written_at_the_current_schema_with_a_vector_table() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(has_table(&path, "node_vectors"));
}

#[test]
fn a_version_nine_world_is_upgraded_and_every_node_needs_its_vectors() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 9);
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
fn a_version_ten_world_opens_at_the_current_schema_with_its_nodes_intact() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 10);
    let id = add_node(&path, "The Old Inn");

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        world_engine::get_node(&path, id).unwrap().title,
        "The Old Inn"
    );
}
